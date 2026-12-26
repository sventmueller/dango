//! One card per timeline entry, built only when its row comes into view.

pub mod hooks;
pub mod noted;
mod notice;
mod pictures;

pub use notice::text as notice_text;
pub use notice::window_name;
pub mod request;
mod subagent;
pub use subagent::status_text;
mod tool;
pub use tool::{output_lines, output_shape, output_shown};
mod turn;
pub use turn::streaming_text;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use ide_thread::{
    Decision, Entry, EntryId, EntryKind, ErrorKind, InfoLevel, LimitStatus, Notice, RequestState, Thread, TodoStatus,
    ToolOutput, ToolStatus, ToolView,
};
use ide_ui_common::paint;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSButton, NSColor, NSFont, NSScrollView, NSStackView, NSTextField, NSTextView, NSView};
use splat_i18n::{t, tf};

use super::format;
use super::markdown::{self, Tone};
use super::row::Mark;
use super::style;
use super::text::CardText;
use super::ui;

/// The parts of a card that open and close.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Thought = 1,
    /// A tool call's input.
    Input = 2,
    /// A tool call's output.
    Output = 3,
    Subagent = 4,
    /// A plan to approve.
    Plan = 5,
    /// A notice's details.
    Detail = 6,
}

impl Part {
    pub fn from_tag(tag: u8) -> Option<Part> {
        [
            Part::Thought,
            Part::Input,
            Part::Output,
            Part::Subagent,
            Part::Plan,
            Part::Detail,
        ]
        .into_iter()
        .find(|p| *p as u8 == tag)
    }
}

/// The tag of a control that acts on entry `id`, with a number for what it does.
pub fn pack(id: EntryId, what: u8) -> isize {
    isize::try_from(id.get() << 8 | u64::from(what)).unwrap_or(-1)
}

/// The entry number and the extra number of a control's tag.
pub fn unpack(tag: isize) -> Option<(u64, u8)> {
    let tag = u64::try_from(tag).ok()?;
    Some((tag >> 8, (tag & 0xff) as u8))
}

/// What the user typed into cards that wait for an answer; kept when a card is built again.
#[derive(Default)]
pub struct Inputs {
    /// The parts of the card being built that take a new text in place, while one is built.
    pub noted: Option<noted::Parts>,
    /// The comments on a plan, kept after it is answered so its document still shows them.
    pub plan_notes: HashMap<u64, Vec<super::plan::PlanNote>>,
    /// The editable input of a permission request, in its scroll view.
    pub editors: HashMap<u64, Retained<NSScrollView>>,
    /// Free text: a question's own answer, a plan's comment.
    pub fields: HashMap<(u64, u8), Retained<NSTextField>>,
    /// The options checked in a question with several answers.
    pub checks: HashMap<(u64, u8), Vec<Retained<NSButton>>>,
    /// The option chosen for each question of a request that asks several.
    pub chosen: HashMap<(u64, u8), String>,
    /// The text of a waiting plan's card, where the user marks the passage to comment on.
    pub plan_text: HashMap<u64, Retained<NSTextView>>,
    /// Pictures the decoding service turned into pixels, by their bytes, so a card built again shows them at once.
    pub pictures: ui::Pictures,
    /// The text an answer streamed into, handed over as it finished to the card built for it then.
    pub streamed: Option<(EntryId, Retained<CardText>)>,
}

impl Inputs {
    pub fn editor_text(&self, id: u64) -> Option<String> {
        let scroll = self.editors.get(&id)?;
        let view = scroll.documentView()?.downcast::<NSTextView>().ok()?;
        Some(view.string().to_string())
    }

    pub fn field_text(&self, id: u64, what: u8) -> Option<String> {
        self.fields
            .get(&(id, what))
            .map(|f| f.stringValue().to_string())
            .filter(|s| !s.trim().is_empty())
    }

    /// Forgets what belongs to entries that no longer wait.
    pub fn forget(&mut self, id: u64) {
        self.forget_editor(id);
        self.fields.retain(|(entry, _), _| *entry != id);
        self.checks.retain(|(entry, _), _| *entry != id);
        self.chosen.retain(|(entry, _), _| *entry != id);
        self.plan_text.remove(&id);
    }

    /// Forgets what belongs to any entry; the pictures stay, as they are kept by their bytes.
    pub fn forget_all(&mut self) {
        let editors: Vec<u64> = self.editors.keys().copied().collect();
        for id in editors {
            self.forget_editor(id);
        }
        *self = Inputs {
            pictures: std::mem::take(&mut self.pictures),
            ..Inputs::default()
        };
    }

    /// Forgets the input editors of the permission requests that `changes` answered or withdrew in `thread`, however
    /// they were answered.
    pub fn forget_answered(&mut self, thread: &Thread, changes: &[ide_thread::Change]) {
        if self.editors.is_empty() {
            return;
        }
        for change in changes {
            if let ide_thread::Change::Updated { id, .. } = change
                && thread.entry(*id).is_some_and(
                    |entry| matches!(&entry.kind, EntryKind::PermissionRequest(r) if r.state != RequestState::Pending),
                )
            {
                self.forget_editor(id.get());
            }
        }
    }

    /// Forgets the input editor of entry `id` with its undo steps, which the tab's undo manager would keep.
    fn forget_editor(&mut self, id: u64) {
        if let Some(scroll) = self.editors.remove(&id)
            && let Some(manager) = scroll.undoManager()
        {
            ide_ui_common::util::forget_undo(&manager, &scroll);
        }
    }
}

/// A label whose running time the tab advances every second.
pub struct Live {
    pub label: Retained<NSTextField>,
    pub since: SystemTime,
}

/// What a card is built with.
#[derive(Clone, Copy)]
pub struct Ctx<'a> {
    pub mtm: MainThreadMarker,
    pub width: f64,
    pub thread: &'a Thread,
    pub expanded: &'a HashSet<(u64, Part)>,
    pub target: &'a AnyObject,
    pub cwd: &'a Path,
    pub inputs: &'a RefCell<Inputs>,
    /// The kit's state, with the figures the answers asked for and the picture shown large.
    pub kit: &'a Rc<ide_ui_agent_kit::State>,
    pub live: &'a RefCell<Vec<Live>>,
    /// Whether the session can move a running tool call to the background.
    pub backgrounds: bool,
    /// Whether the agent signs in by `claude` in a terminal, which an error asking for a sign-in offers.
    pub signs_in_by_terminal: bool,
    /// Inside a subagent's card, where cards are smaller.
    pub nested: bool,
    /// Among the requests pinned above the composer, where the user answers them; elsewhere a card only says that one
    /// waits.
    pub pinned: bool,
    pub now: SystemTime,
}

impl Ctx<'_> {
    pub fn is_open(&self, id: EntryId, part: Part) -> bool {
        self.expanded.contains(&(id.get(), part))
    }

    /// The same context for a card `inset` points narrower.
    pub fn narrower(&self, inset: f64) -> Ctx<'_> {
        Ctx {
            width: (self.width - inset).max(60.0),
            ..*self
        }
    }

    /// A label counting up from `since`.
    pub fn running_label(&self, since: SystemTime) -> Retained<NSTextField> {
        let label = ui::label(
            self.mtm,
            &format::elapsed(self.now.duration_since(since).unwrap_or_default()),
            &style::chat_small(),
            &paint::text_muted(),
        );
        ui::hug(&label);
        self.live.borrow_mut().push(Live {
            label: label.clone(),
            since,
        });
        label
    }
}

/// Whether `kind` waits for an answer the user gives in its pinned card; a plan is read and answered in the timeline.
fn answered_pinned(kind: &EntryKind) -> bool {
    kind.waits_for_answer() && !matches!(kind, EntryKind::PlanApproval(_))
}

pub fn build(ctx: &Ctx<'_>, entry: &Entry) -> Retained<NSView> {
    let view = match &entry.kind {
        kind if !ctx.pinned && answered_pinned(kind) => request::waits_below(ctx, &summary(ctx.thread, entry)),
        EntryKind::PlanApproval(_) if ctx.pinned => request::pinned_plan(ctx, entry.id),
        EntryKind::UserMessage(message) => turn::user(ctx, entry, message),
        EntryKind::AgentMessage(message) => turn::answer(ctx, entry.id, &message.markdown, message.streaming),
        EntryKind::Thought(thought) => turn::thought(ctx, entry.id, thought),
        EntryKind::ToolCall(call) => pictures::under(ctx, tool::card(ctx, entry.id, call), call),
        EntryKind::Todos(todos) => turn::todos(ctx, todos),
        EntryKind::PermissionRequest(request) => request::permission(ctx, entry.id, request),
        EntryKind::Question(question) => request::question(ctx, entry.id, question),
        EntryKind::PlanApproval(plan) => request::plan(ctx, entry.id, plan),
        EntryKind::Notice(notice) => notice::card(ctx, entry.id, notice),
        EntryKind::Unknown(unknown) => notice::card(ctx, entry.id, &Notice::Unknown(unknown.clone())),
    };
    ui::group(&view, &summary(ctx.thread, entry));
    view
}

/// Markdown in a text view as wide as the context.
pub fn markdown_text(ctx: &Ctx<'_>, markdown: &str, tone: Tone) -> Retained<CardText> {
    let text = markdown::render_with_figures(
        ctx.mtm,
        &ctx.kit.figures(),
        markdown,
        style::chat(style::BODY),
        tone,
        ctx.width,
    );
    CardText::new(ctx.mtm, &text, ctx.width, true)
}

/// Monospaced text in a text view `width` points wide, left to right in any interface.
pub fn mono_text(ctx: &Ctx<'_>, text: &str, width: f64, color: &NSColor) -> Retained<CardText> {
    let shown = markdown::code(text, &style::mono(style::chat(style::CODE)), color);
    let view = CardText::new(ctx.mtm, &shown, width, true);
    view.left_to_right();
    view
}

/// A chevron that opens or closes `part` of entry `id`.
pub fn disclosure(ctx: &Ctx<'_>, id: EntryId, part: Part) -> Retained<NSButton> {
    let open = ctx.is_open(id, part);
    let (name, description) = if open {
        ("chevron.down", t("Einklappen"))
    } else {
        ("chevron.forward", t("Aufklappen"))
    };
    let button = ui::symbol_button(
        ctx.mtm,
        name,
        description,
        style::chat(9.0),
        ctx.target,
        sel!(ideAgentToggle:),
        pack(id, part as u8),
    );
    ui::hug(&button);
    button
}

/// The head line of a card: a bold name, a quieter detail, then whatever goes on the trailing side.
pub fn head(ctx: &Ctx<'_>, name: &str, detail: &str, trailing: &[&NSView]) -> Retained<NSStackView> {
    let size = style::chat(if ctx.nested { style::BODY - 1.0 } else { style::BODY });
    let name = ui::label(ctx.mtm, name, &style::bold(size), &paint::text());
    ui::hug(&name);
    let detail = ui::label(
        ctx.mtm,
        &head_detail(detail),
        &NSFont::systemFontOfSize(size),
        &paint::text_muted(),
    );
    let spacer = ui::spacer(ctx.mtm);
    let mut views: Vec<&NSView> = vec![&name, &detail, &spacer];
    views.extend(trailing.iter().copied());
    ui::row(ctx.mtm, 6.0, &views)
}

/// The most characters of a head's detail; the label cuts it shorter where the card is narrower.
const HEAD_DETAIL: usize = 200;

/// The detail of a card's head on one line, such as a shell command without a description, which the card shows in
/// full below.
fn head_detail(detail: &str) -> String {
    format::first_line(detail, HEAD_DETAIL)
}

/// The colour of the dot of `entry` in the timeline; `None` for entries without one.
fn dot(entry: &Entry) -> Option<Retained<NSColor>> {
    Some(match &entry.kind {
        EntryKind::UserMessage(_) => return None,
        EntryKind::AgentMessage(_) => paint::text(),
        EntryKind::Thought(_) | EntryKind::Todos(_) => paint::text_faint(),
        EntryKind::ToolCall(call) => match call.status {
            ToolStatus::Completed => paint::green(),
            ToolStatus::Failed => paint::red(),
            ToolStatus::InProgress => paint::orange(),
            ToolStatus::Pending | ToolStatus::Unknown(_) => paint::text_faint(),
        },
        EntryKind::PermissionRequest(r) => match r.state {
            RequestState::Pending => paint::orange(),
            RequestState::Decided(Decision::Denied { .. }) => paint::red(),
            _ => paint::text_faint(),
        },
        EntryKind::Question(q) if q.state == RequestState::Pending => paint::accent(),
        EntryKind::PlanApproval(p) if p.state == RequestState::Pending => paint::accent(),
        EntryKind::Question(_) | EntryKind::PlanApproval(_) => paint::text_faint(),
        EntryKind::Notice(Notice::Error { .. }) => paint::red(),
        EntryKind::Notice(Notice::Retrying { .. } | Notice::RateLimit(_)) => paint::orange(),
        EntryKind::Notice(_) | EntryKind::Unknown(_) => paint::text_faint(),
    })
}

/// How the row at `index` of `entries` is marked: its dot, and whether the line joins it to its neighbours. A user
/// message stands apart and breaks the line.
pub fn mark(entries: &[std::sync::Arc<Entry>], index: usize) -> Mark {
    let is_user = |i: usize| {
        entries
            .get(i)
            .is_some_and(|e| matches!(e.kind, EntryKind::UserMessage(_)))
    };
    let Some(entry) = entries.get(index) else {
        return Mark::default();
    };
    if is_user(index) {
        return Mark::default();
    }
    Mark {
        dot: dot(entry),
        line_above: index > 0 && !is_user(index - 1),
        line_below: index + 1 < entries.len() && !is_user(index + 1),
    }
}

/// A guess at a card's height before it is built, so the timeline's length is right without building every card.
pub fn estimate(entry: &Entry, width: f64) -> f64 {
    let scale = style::chat(1.0);
    let pictures = match &entry.kind {
        EntryKind::ToolCall(call) => pictures::height(call, width),
        _ => 0.0,
    };
    scale_estimate(entry, width / scale) * scale + pictures
}

/// `estimate` at the default text size.
fn scale_estimate(entry: &Entry, width: f64) -> f64 {
    let per_line = (width / 7.0).max(20.0);
    let lines = |text: &str| -> f64 {
        text.lines()
            .map(|l| (l.chars().count() as f64 / per_line).ceil().max(1.0))
            .sum::<f64>()
            .max(1.0)
    };
    match &entry.kind {
        kind if answered_pinned(kind) => 28.0,
        EntryKind::UserMessage(m) => 44.0 + lines(&m.text) * 17.0,
        EntryKind::AgentMessage(m) => 8.0 + lines(&m.markdown) * 19.0,
        EntryKind::Thought(_) => 26.0,
        EntryKind::ToolCall(call) => match call.view {
            ToolView::Agent { .. } => 86.0,
            ToolView::Read { .. } | ToolView::Search { .. } => 30.0,
            _ => 96.0,
        },
        EntryKind::Todos(todos) => 30.0 + todos.len() as f64 * 20.0,
        EntryKind::PermissionRequest(r) if r.state == RequestState::Pending => 150.0,
        EntryKind::Question(q) if q.state == RequestState::Pending => 120.0,
        EntryKind::PlanApproval(p) if p.state == RequestState::Pending => 100.0 + lines(&p.plan) * 19.0,
        _ => 28.0,
    }
}

/// What VoiceOver reads for a card.
pub fn summary(thread: &Thread, entry: &Entry) -> String {
    match &entry.kind {
        EntryKind::UserMessage(m) => tf("Deine Nachricht: {}", &[&format::first_line(&m.text, 200)]),
        EntryKind::AgentMessage(m) => tf("Antwort: {}", &[&format::first_line(&m.markdown, 200)]),
        EntryKind::Thought(_) => t("Denken").to_string(),
        EntryKind::ToolCall(call) => {
            let state = match call.status {
                ToolStatus::Pending => t("wartet"),
                ToolStatus::InProgress => t("läuft"),
                ToolStatus::Completed => t("fertig"),
                ToolStatus::Failed => t("fehlgeschlagen"),
                ToolStatus::Unknown(_) => t("unbekannt"),
            };
            let detail = if let Some(sub) = thread.subagent(&call.call_id) {
                sub.description.clone()
            } else {
                call.title.clone()
            };
            tf("Werkzeug {}: {}, {}", &[&call.name, &detail, state])
        }
        EntryKind::Todos(todos) => {
            let done = todos.iter().filter(|t| t.status == TodoStatus::Completed).count();
            tf(
                "To-dos: {} von {} erledigt",
                &[&done.to_string(), &todos.len().to_string()],
            )
        }
        EntryKind::PermissionRequest(r) => tf("Freigabe für {}", &[&r.tool_name]),
        EntryKind::Question(q) => tf(
            "Rückfrage: {}",
            &[&q.items.first().map(|i| i.question.clone()).unwrap_or_default()],
        ),
        EntryKind::PlanApproval(p) if p.state == RequestState::Pending => t("Plan zur Freigabe").to_string(),
        EntryKind::PlanApproval(p) => request::plan_outcome(p).2.to_string(),
        EntryKind::Notice(n) => notice::text(n),
        EntryKind::Unknown(unknown) => notice::text(&Notice::Unknown(unknown.clone())),
    }
}

pub fn notice_color(notice: &Notice) -> Retained<NSColor> {
    match notice {
        Notice::Error { .. } => paint::red(),
        Notice::Retrying { .. } | Notice::RewindRejected { .. } => paint::orange(),
        Notice::RateLimit(limit) if limit.status == LimitStatus::Rejected => paint::red(),
        Notice::RateLimit(_) => paint::orange(),
        Notice::Info {
            level: InfoLevel::Warning,
            ..
        } => paint::orange(),
        _ => paint::text_muted(),
    }
}

/// Whether the error notice asks the user to sign in.
pub fn is_auth(notice: &Notice) -> bool {
    matches!(
        notice,
        Notice::Error {
            kind: ErrorKind::Auth,
            ..
        }
    )
}

pub fn output_text(output: &ToolOutput) -> String {
    output_str(output).into_owned()
}

/// `output_text` without a copy where the output is one text already.
pub fn output_str(output: &ToolOutput) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    match output {
        ToolOutput::Text(text) => Cow::Borrowed(text),
        ToolOutput::Terminal { stdout, stderr, .. } => match (stdout.trim_end(), stderr.trim_end()) {
            (out, "") => Cow::Borrowed(out),
            ("", err) => Cow::Borrowed(err),
            (out, err) => Cow::Owned(format!("{out}\n{err}")),
        },
        ToolOutput::Diff { hunks, .. } => Cow::Owned(
            hunks
                .iter()
                .flat_map(|h| h.lines.iter())
                .cloned()
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        ToolOutput::Unknown(_) => Cow::Borrowed(t("Dieser Eintrag braucht eine neuere Version der App.")),
    }
}

pub fn since(ctx: &Ctx<'_>, since: SystemTime) -> Duration {
    ctx.now.duration_since(since).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heads_detail_keeps_to_its_first_line() {
        assert_eq!(head_detail("Run the tests"), "Run the tests");
        assert_eq!(head_detail("python3 - <<'EOF'\np='a'\nEOF"), "python3 - <<'EOF'…");
        assert_eq!(head_detail("\n  cargo test\n"), "cargo test");
    }

    #[test]
    fn a_tag_carries_the_entry_and_what_to_do() {
        let tag = pack(thread_entry(42), Part::Output as u8);
        assert_eq!(unpack(tag), Some((42, Part::Output as u8)));
        assert_eq!(Part::from_tag(Part::Output as u8), Some(Part::Output));
    }

    fn thread_entry(n: u64) -> EntryId {
        let mut thread = Thread::new(ide_thread::ThreadId::from("t"), "claude", "/w");
        let mut id = None;
        for i in 0..n {
            let changes = thread.apply(ide_thread::Update::Put {
                lane: ide_thread::Lane::Main,
                key: Some(format!("k{i}")),
                at: SystemTime::now(),
                entry: EntryKind::Thought(ide_thread::Thought::default()),
            });
            if let Some(ide_thread::Change::Inserted { id: new, .. }) = changes.first() {
                id = Some(*new);
            }
        }
        id.unwrap()
    }
}
