//! Cards of entries that still change take their new state in place where only their text changed: the text of an
//! open thought, the lines of a tool's output and the link to the rest of them. An answer's card stays as it is where
//! only what it does not show changed, such as the id the CLI ties to it after it finished. Any other change builds the
//! card again.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use ide_thread::{Entry, EntryId, EntryKind, Thought, ToolCall, ToolStatus, ToolView};
use objc2::Message;
use objc2::rc::{Retained, Weak};
use objc2_app_kit::{NSButton, NSView};

use super::Timeline;
use crate::cards::{self, Part};
use crate::text::CardText;
use ide_ui_common::util::ns;

/// The parts of the card being built that take a new text in place.
#[derive(Default)]
pub(crate) struct Parts {
    text: Option<Retained<CardText>>,
    /// The lines of a tool's output `text` shows.
    shown: Option<String>,
    more: Option<Retained<NSButton>>,
}

/// What `build` builds with the timeline's `inputs`, with the parts it noted there.
pub(super) fn collect<R>(inputs: &RefCell<cards::Inputs>, build: impl FnOnce() -> R) -> (R, Parts) {
    let before = inputs.borrow_mut().noted.replace(Parts::default());
    let built = build();
    let mut inputs = inputs.borrow_mut();
    let parts = inputs.noted.take().unwrap_or_default();
    inputs.noted = before;
    (built, parts)
}

/// Notes `text` as the text of the card being built in `ctx` that follows its entry: an open thought's, or the
/// lines `shown` of a tool's output.
pub(crate) fn note_text(ctx: &cards::Ctx<'_>, text: &CardText, shown: Option<String>) {
    if let Some(parts) = ctx.inputs.borrow_mut().noted.as_mut() {
        parts.text = Some(text.retain());
        parts.shown = shown;
    }
}

/// Notes `link` as the one of the card being built in `ctx` that says how many more lines of output there are.
pub(crate) fn note_more(ctx: &cards::Ctx<'_>, link: &NSButton) {
    if let Some(parts) = ctx.inputs.borrow_mut().noted.as_mut() {
        parts.more = Some(link.retain());
    }
}

/// A card built for a thought or a tool call, with the entry it shows and its parts.
struct Built {
    entry: Arc<Entry>,
    cell: Weak<NSView>,
    text: Option<Weak<CardText>>,
    shown: Option<String>,
    more: Option<Weak<NSButton>>,
}

/// The cards built for thoughts, tool calls and answers, by entry; those the table and the kept cards let go of drop
/// out.
#[derive(Default)]
pub(super) struct Cards(RefCell<HashMap<EntryId, Built>>);

impl Cards {
    /// `cell` holds the card just built for `entry`, with `parts`.
    pub(super) fn built(&self, entry: &Arc<Entry>, cell: &NSView, parts: Parts) {
        if !matches!(
            entry.kind,
            EntryKind::Thought(_) | EntryKind::ToolCall(_) | EntryKind::AgentMessage(_)
        ) {
            return;
        }
        let mut cards = self.0.borrow_mut();
        cards.retain(|_, built| built.cell.load().is_some());
        cards.insert(
            entry.id,
            Built {
                entry: entry.clone(),
                cell: Weak::from(cell),
                text: parts.text.as_deref().map(Weak::from),
                shown: parts.shown,
                more: parts.more.as_deref().map(Weak::from),
            },
        );
    }
}

impl Cards {
    /// Lets go of the cards whose cells are gone, and with them the versions of the entries they were built from,
    /// which the thread may have replaced since (E327).
    pub(super) fn prune(&self) {
        self.0.borrow_mut().retain(|_, built| built.cell.load().is_some());
    }

    /// Lets go of every card, as the timeline lets go of its cells.
    pub(super) fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    /// The entries the cards were built from, for the app's account; one the timeline's rows hold too counts once.
    pub(super) fn held(&self, parts: &mut Vec<ide_core::memory::held::Part>) {
        use ide_core::memory::held::{Kind, Part as Held, json_bytes};
        for built in self.0.borrow().values() {
            parts.push(Held::of_arc(Kind::Timelines, &built.entry, json_bytes));
        }
    }

    /// How many cards hold a version of their entry other than `current`'s, which the thread replaced.
    #[cfg(feature = "selftest")]
    pub(super) fn stale(&self, current: impl Fn(EntryId) -> Option<Arc<Entry>>) -> usize {
        (self.0.borrow().iter())
            .filter(|(id, built)| current(**id).is_some_and(|entry| !Arc::ptr_eq(&entry, &built.entry)))
            .count()
    }
}

/// How a card takes a change of its entry.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Take {
    /// Nothing it shows changed.
    Same,
    /// Only the text of its parts changed.
    Text,
    /// It has to be built again.
    Build,
}

/// How the card built for `old` takes `new`, the same entry changed; `open` tells the parts the user opened.
pub(super) fn take(old: &Entry, new: &Entry, open: impl Fn(Part) -> bool) -> Take {
    match (&old.kind, &new.kind) {
        (EntryKind::Thought(old), EntryKind::Thought(new)) => thought(old, new, open(Part::Thought)),
        (EntryKind::ToolCall(old), EntryKind::ToolCall(new))
            if !matches!(new.view, ToolView::Agent { .. }) && same_but_output(old, new) =>
        {
            tool(old, new, open(Part::Output))
        }
        (EntryKind::AgentMessage(old), EntryKind::AgentMessage(new)) if old == new => Take::Same,
        _ => Take::Build,
    }
}

fn thought(old: &Thought, new: &Thought, open: bool) -> Take {
    let has_text = |thought: &Thought| !thought.text.trim().is_empty();
    if old.streaming != new.streaming || old.duration != new.duration || has_text(old) != has_text(new) {
        return Take::Build;
    }
    match (open, old.text == new.text) {
        (false, _) | (true, true) => Take::Same,
        (true, false) if new.streaming => Take::Text,
        (true, false) => Take::Build,
    }
}

fn tool(old: &ToolCall, new: &ToolCall, open: bool) -> Take {
    if old.output == new.output {
        return Take::Same;
    }
    match new.view {
        ToolView::Command { .. } | ToolView::Mcp { .. } | ToolView::Other => {
            let shape = cards::output_shape(new);
            match (shape == cards::output_shape(old), shape) {
                (false, _) => Take::Build,
                (true, (_, true, _)) => Take::Same,
                (true, _) => Take::Text,
            }
        }
        ToolView::Read { .. } | ToolView::Search { .. } | ToolView::Fetch { .. } | ToolView::WebSearch { .. } => {
            let empty = |call: &ToolCall| cards::output_shape(call).1;
            if open || empty(old) != empty(new) {
                Take::Build
            } else {
                Take::Same
            }
        }
        ToolView::Agent { .. } | ToolView::Edit { .. } | ToolView::Write { .. } => Take::Build,
    }
}

/// Whether the cards of `old` and `new` differ in their output only; a call that runs shows its running time, not
/// the time it reported.
fn same_but_output(old: &ToolCall, new: &ToolCall) -> bool {
    old.call_id == new.call_id
        && old.name == new.name
        && old.kind == new.kind
        && old.title == new.title
        && old.status == new.status
        && old.input == new.input
        && old.view == new.view
        && old.started == new.started
        && old.ended == new.ended
        && old.parent == new.parent
        && old.background_task == new.background_task
        && old.lines_left_out() == new.lines_left_out()
        && old.changes_left_out() == new.changes_left_out()
        && (new.status == ToolStatus::InProgress || old.elapsed == new.elapsed)
}

impl Timeline {
    /// Shows the new state of the entry in `row` in the card the table has for it, where only its text changed;
    /// whether it could.
    pub(super) fn update_in_place(&self, row: usize, entry: &Arc<Entry>) -> bool {
        let Some(cell) = self
            .table
            .viewAtColumn_row_makeIfNecessary(0, isize::try_from(row).unwrap_or(0), false)
        else {
            return false;
        };
        // Out of the map while AppKit lays out the new text, in case that builds a card.
        let Some(mut built) = self.inline.0.borrow_mut().remove(&entry.id) else {
            return false;
        };
        if !built.cell.load().is_some_and(|built| std::ptr::eq(&*built, &*cell)) {
            return false;
        }
        let open = |part: Part| self.expanded.borrow().contains(&(entry.id.get(), part));
        let grown = match take(&built.entry, entry, open) {
            Take::Build => return false,
            Take::Same => 0.0,
            Take::Text => match self.show_text(&mut built, entry, open) {
                Some(grown) => grown,
                None => return false,
            },
        };
        built.entry = entry.clone();
        self.inline.0.borrow_mut().entry(entry.id).or_insert(built);
        let before = self.known_height(entry);
        let now = self.corrections.borrow().get(&row).map_or(before, |c| c.after) + grown;
        self.kept.renew(entry, now);
        if grown.abs() > 0.5 {
            self.record_height(row, entry.id, self.table_width(), before, now);
        }
        true
    }

    /// Shows the text of `entry` in the parts of `built`; how much taller the text got, `None` where they cannot show
    /// it.
    fn show_text(&self, built: &mut Built, entry: &Entry, open: impl Fn(Part) -> bool) -> Option<f64> {
        let text = built.text.as_ref()?.load()?;
        let before = text.text_height();
        match &entry.kind {
            EntryKind::Thought(thought) => {
                let (updated, figures) =
                    crate::figures::collect(&self.figures.shared, || text.update_markdown(&thought.text));
                if !updated {
                    return None;
                }
                self.figures.by_entry.borrow_mut().insert(entry.id, figures);
            }
            EntryKind::ToolCall(call) => {
                let (shown, more) = cards::output_shown(call, open(Part::Output))?;
                match (built.more.as_ref().and_then(Weak::load), more) {
                    (Some(link), Some(title)) => link.setTitle(&ns(&title)),
                    (None, None) => {}
                    _ => return None,
                }
                if built.shown.as_deref() != Some(shown.as_str()) {
                    text.set_text(&cards::output_lines(call, &shown));
                    built.shown = Some(shown);
                }
            }
            _ => return None,
        }
        Some(text.text_height() - before)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use ide_thread::{Lane, Thread, ThreadId, ToolKind, ToolOutput, Update};

    use super::*;

    fn put(thread: &mut Thread, kind: EntryKind) -> Arc<Entry> {
        thread.apply(Update::Put {
            lane: Lane::Main,
            key: Some("k".into()),
            at: UNIX_EPOCH,
            entry: kind,
        });
        thread.entries(&Lane::Main).last().cloned().unwrap()
    }

    fn command(status: ToolStatus, output: Option<&str>) -> EntryKind {
        let mut call = ToolCall::new("c", "Bash", ToolKind::Execute);
        call.view = ToolView::Command {
            command: "make".into(),
            description: None,
            background: false,
            timeout: None,
        };
        call.status = status;
        call.output = output.map(|text| ToolOutput::Terminal {
            stdout: text.into(),
            stderr: String::new(),
            interrupted: false,
        });
        EntryKind::ToolCall(call)
    }

    fn thinking(text: &str, streaming: bool) -> EntryKind {
        EntryKind::Thought(Thought {
            text: text.into(),
            duration: (!streaming).then_some(Duration::from_secs(3)),
            streaming,
        })
    }

    fn closed(_: Part) -> bool {
        false
    }

    #[test]
    fn a_thought_that_thinks_on_builds_its_card_only_as_it_starts_and_ends() {
        let mut thread = Thread::new(ThreadId::from("t"), "claude", "/w");
        let empty = put(&mut thread, thinking("", true));
        let first = put(&mut thread, thinking("Let", true));
        assert_eq!(
            take(&empty, &first, closed),
            Take::Build,
            "the first text makes it open"
        );
        let mut built = first;
        let mut builds = 0;
        for word in 0..10_000 {
            let next = put(
                &mut thread,
                thinking(&format!("{} w{word}", thought_text(&built)), true),
            );
            match take(&built, &next, closed) {
                Take::Build => builds += 1,
                Take::Same | Take::Text => {}
            }
            built = next;
        }
        assert_eq!(builds, 0, "a closed thought shows nothing that changes as it streams");
        let open = |part: Part| part == Part::Thought;
        let more = put(&mut thread, thinking(&format!("{} more", thought_text(&built)), true));
        assert_eq!(
            take(&built, &more, open),
            Take::Text,
            "an open one takes the text in place"
        );
        let done = put(&mut thread, thinking(&thought_text(&more), false));
        assert_eq!(take(&more, &done, closed), Take::Build, "the end shows its duration");
    }

    fn thought_text(entry: &Entry) -> String {
        match &entry.kind {
            EntryKind::Thought(thought) => thought.text.to_string(),
            _ => String::new(),
        }
    }

    #[test]
    fn a_running_command_takes_its_output_in_place_and_its_end_is_built() {
        let mut thread = Thread::new(ThreadId::from("t"), "codex", "/w");
        let started = put(&mut thread, command(ToolStatus::InProgress, None));
        let one = put(&mut thread, command(ToolStatus::InProgress, Some("a\n")));
        assert_eq!(take(&started, &one, closed), Take::Build, "the box gets its OUT row");
        let mut built = one;
        let mut output = String::from("a\n");
        let mut builds = 0;
        for line in 0..2_000 {
            output.push_str(&format!("line {line}\n"));
            let next = put(&mut thread, command(ToolStatus::InProgress, Some(&output)));
            if take(&built, &next, closed) == Take::Build {
                builds += 1;
            }
            built = next;
        }
        assert_eq!(builds, 1, "only once, as the link to the rest appears");
        let done = put(&mut thread, command(ToolStatus::Completed, Some(&output)));
        assert_eq!(take(&built, &done, closed), Take::Build);
    }

    #[test]
    fn an_answer_is_built_again_only_as_what_it_shows_changes() {
        let answer = |markdown: &str, streaming: bool| {
            EntryKind::AgentMessage(ide_thread::AgentMessage {
                markdown: markdown.into(),
                streaming,
            })
        };
        let mut thread = Thread::new(ThreadId::from("t"), "claude", "/w");
        let streaming = put(&mut thread, answer("Done.", true));
        let finished = put(&mut thread, answer("Done.", false));
        assert_eq!(
            take(&streaming, &finished, closed),
            Take::Build,
            "the copy button appears"
        );
        thread.apply(Update::Chain {
            key: "k".into(),
            uuid: "u1".into(),
            follows: None,
        });
        let linked = thread.entries(&Lane::Main).last().cloned().unwrap();
        assert!(!Arc::ptr_eq(&finished, &linked), "the entry changed");
        assert_eq!(
            take(&finished, &linked, closed),
            Take::Same,
            "the CLI's id is not shown"
        );
        let edited = put(&mut thread, answer("Done!", false));
        assert_eq!(take(&linked, &edited, closed), Take::Build);
    }

    #[test]
    fn a_subagents_card_and_a_changed_command_are_built_again() {
        let mut thread = Thread::new(ThreadId::from("t"), "claude", "/w");
        let old = put(&mut thread, command(ToolStatus::InProgress, Some("a")));
        let mut changed = match &old.kind {
            EntryKind::ToolCall(call) => call.clone(),
            _ => panic!(),
        };
        changed.title = "make test".into();
        let new = put(&mut thread, EntryKind::ToolCall(changed.clone()));
        assert_eq!(take(&old, &new, closed), Take::Build);
        changed.view = ToolView::Agent {
            description: "look".into(),
            agent_type: None,
            prompt: String::new(),
            background: false,
        };
        let agent = put(&mut thread, EntryKind::ToolCall(changed));
        assert_eq!(
            take(&agent, &agent, closed),
            Take::Build,
            "what its subagent did is not in the entry"
        );
    }
}
