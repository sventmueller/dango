//! What the composer does with what the user types beyond its compose field: slash commands and `@terminal` and
//! `@browser` among the completions, the editor's selection offered as context, and sending or queueing the message.

use std::ops::Range;

use ide_thread::{Attachment, Status, UserMessage};
use splat_i18n::t;

use super::context;
use super::field::{Hooks, chip_name};
use super::mention::{self, Mention};
use super::suggest::Item;
use super::tab::AgentTab;
use ide_ui_common::util::main_soon;

mod outbox;
pub(crate) use outbox::OutboxFile;
pub use outbox::{LastWrites, keep_for_next_start};

/// The message `typed` with `attached`: the line ranges of its file mentions as attachments, and what lies outside
/// the project at `cwd` as outside text.
fn resolve(typed: &str, attached: Vec<Attachment>, cwd: &std::path::Path) -> (String, Vec<Attachment>) {
    let (text, resolved) = mention::resolve_files(typed, cwd);
    let attachments = resolved
        .into_iter()
        .chain(attached)
        .map(|a| super::outside::classify(a, cwd))
        .collect();
    (text, attachments)
}

/// Whether resolving `typed` with `attached` looks at files, which only file mentions and attachments naming a file do.
fn reads_files(typed: &str, attached: &[Attachment]) -> bool {
    mention::parse(typed)
        .iter()
        .any(|(_, m)| matches!(m, Mention::File { .. }))
        || attached
            .iter()
            .any(|a| matches!(a, Attachment::File { .. } | Attachment::Selection { .. }))
}

/// Whether a message sent now goes into the turn that runs, where the agent `joins` messages to it
/// ([`ide_session::PathKind::joins_turn`]) and none `waits` before it; else it goes into the queue.
pub(crate) fn reaches_turn(status: Status, sending: bool, joins: bool, waits: bool) -> bool {
    joins && status == Status::Running && !sending && !waits
}

/// The slash command typed at `caret`: the first word of the text when it starts with `/` and the caret is in it,
/// with its range and what follows the slash.
fn slash_typing(text: &str, caret: usize) -> Option<(std::ops::Range<usize>, String)> {
    let rest = text.strip_prefix('/')?;
    let end = rest.find(char::is_whitespace).map_or(text.len(), |n| n + 1);
    if caret == 0 || caret > end {
        return None;
    }
    Some((0..end, text[1..end].to_string()))
}

/// The commands whose name holds `query`, those that start with it first.
fn matching_commands(commands: Vec<(String, String)>, query: &str) -> Vec<(String, String)> {
    let query = query.to_lowercase();
    let (mut first, rest): (Vec<_>, Vec<_>) = commands
        .into_iter()
        .map(|(name, detail)| (name.trim_start_matches('/').to_string(), detail))
        .filter(|(name, _)| name.to_lowercase().contains(&query))
        .partition(|(name, _)| name.to_lowercase().starts_with(&query));
    first.extend(rest);
    first
}

impl AgentTab {
    /// Return in the composer: takes a completion, ends a dictation to send its text, runs a command the app handles,
    /// such as an overlay's, else sends what was typed or queues it while a turn runs.
    pub fn submit(&self) {
        if self.composer.field.complete() || self.send_dictation() {
            return;
        }
        self.submit_typed();
    }

    /// Ends a dictation into the composer, which sends once its text is in; whether one ran.
    pub(super) fn send_dictation(&self) -> bool {
        crate::host::host().send_dictation(&self.composer.field.text_view)
    }

    /// Sends what the composer holds.
    pub(super) fn submit_typed(&self) {
        let typed = self.composer.text().trim_end().to_string();
        if super::commands::run_typed(self, &typed) {
            return self.refresh_send(&self.composer.text());
        }
        if self.composer.field.holds_send() {
            return;
        }
        let attached = self.composer.field.take_attachments();
        if typed.trim().is_empty() && attached.is_empty() {
            return;
        }
        if !reads_files(&typed, &attached) {
            self.composer.clear();
            self.refresh_chips();
            let (text, attachments) = resolve(&typed, attached, &self.cwd);
            return self.send_typed(text, attachments);
        }
        let (key, cwd) = (self.key, self.cwd.clone());
        let kept = attached.clone();
        let queued = ide_core::lane::DISK.ask(
            move || resolve(&typed, attached, &cwd),
            move |resolved| {
                main_soon(move || {
                    if let (Some(tab), Some((text, attachments))) = (super::get(key), resolved) {
                        tab.send_typed(text, attachments);
                    }
                });
            },
        );
        if queued.is_err() {
            ide_core::diag::report("sending a message with files", "the read lane took no work");
            objc2_app_kit::NSBeep();
            self.composer.field.set_attachments(kept);
            return;
        }
        self.composer.clear();
        self.refresh_chips();
    }

    /// Sends `text` with `attachments`, the output of the terminal and the page of the browser it mentions along.
    fn send_typed(&self, text: String, mut attachments: Vec<Attachment>) {
        let controller = self.controller();
        if let Some(controller) = &controller
            && mention::mentions(&text, &Mention::Terminal)
        {
            attachments.extend(context::terminal(controller));
        }
        let message = UserMessage {
            text,
            attachments,
            message_id: None,
            actor: None,
        };
        let browser = controller.filter(|_| mention::mentions(&message.text, &Mention::Browser));
        match browser.zip(self.agents()) {
            Some((controller, agents)) => {
                let (key, tabs) = (self.key, std::rc::Rc::downgrade(&agents));
                context::browser(&agents, &controller, move |page| {
                    if let Some(tab) = tabs.upgrade().and_then(|tabs| tabs.tab(key)) {
                        let mut message = message;
                        message.attachments.extend(page);
                        tab.dispatch(message);
                    }
                });
            }
            None => self.dispatch(message),
        }
    }

    /// Sends `message` now, into the running turn where the agent takes it there, or queues it while a turn runs or
    /// the session is not there yet.
    pub(crate) fn dispatch(&self, message: UserMessage) {
        let route = crate::flow::route(&self.state.borrow());
        match route {
            crate::flow::Route::Deliver => self.deliver(message),
            crate::flow::Route::Send => self.send_message(message),
            crate::flow::Route::Queue => {
                if !self.makes_room(&message) {
                    return;
                }
                if self.launcher.waits_for_start(self) {
                    self.launcher.wait_for_start(self, message);
                } else {
                    self.state.borrow_mut().enqueue(message);
                }
                self.refresh_queue();
                self.parking.resume(self);
            }
        }
    }

    /// Offers the selection of the editor as context, as the composer gets the focus.
    pub(super) fn offer_selection(&self) {
        let offer = self.controller().and_then(|c| context::editor_selection(&c));
        let attached = self.composer.field.attachments();
        let changed = self.state.borrow_mut().offer_selection(offer, &attached);
        if changed {
            self.refresh_chips();
        }
    }

    /// Takes the offered selection as an attachment.
    pub fn use_selection(&self) {
        let offer = self.state.borrow_mut().take_offer();
        match offer {
            Some(offer) => self.composer.field.attach_classified(offer),
            None => self.refresh_chips(),
        }
    }

    /// The attachments above the text and the offered selection, and the pills and the send button that follow them.
    pub(super) fn refresh_chips(&self) {
        self.composer.field.refresh_chips();
        self.refresh_composer();
    }
}

impl Hooks for AgentTab {
    fn text_changed(&self) {
        self.refresh_send(&self.composer.text());
        self.composer.outbox.draft_changed(self);
    }

    fn attachments_changed(&self) {
        self.refresh_composer();
        self.composer.outbox.draft_changed(self);
    }

    fn submit(&self) {
        AgentTab::submit(self);
    }

    /// The card shows the focus, and the editor's selection is offered as context while the composer has it.
    fn focused(&self, focused: bool) {
        self.composer.show_focus(focused);
        if focused {
            self.offer_selection();
        }
    }

    /// Esc with nothing typed stops the turn.
    fn escape(&self) {
        if self.composer.text().is_empty() && super::stop::stop_key_pressed(self.mtm) {
            self.stop_turn(super::Stop::Key);
        }
    }

    fn completions(&self, text: &str, caret: usize) -> Option<(Range<usize>, Vec<Item>)> {
        let (range, query) = slash_typing(text, caret)?;
        let items = matching_commands(self.menus.known_commands(self), &query)
            .into_iter()
            .map(|(name, detail)| Item {
                label: format!("/{name}"),
                insert: format!("/{name}"),
                detail,
                symbol: "slash.circle",
            })
            .collect();
        Some((range, items))
    }

    fn mention_items(&self, query: &str) -> Vec<Item> {
        [
            (mention::TERMINAL, "terminal", t("Ausgabe des Terminals")),
            (mention::BROWSER, "globe", t("Seite des Browser-Tabs")),
        ]
        .into_iter()
        .filter(|(word, ..)| word.starts_with(query))
        .map(|(word, symbol, detail)| Item {
            label: format!("@{word}"),
            detail: detail.to_string(),
            insert: format!("@{word}"),
            symbol,
        })
        .collect()
    }

    fn offer(&self) -> Option<String> {
        self.state.borrow().offer().map(|o| chip_name(&self.cwd, o).0)
    }

    fn use_offer(&self) {
        self.use_selection();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn slash_typing_takes_only_the_first_word() {
        assert_eq!(super::slash_typing("/com", 4), Some((0..4, "com".to_string())));
        assert_eq!(super::slash_typing("/", 1), Some((0..1, String::new())));
        assert_eq!(
            super::slash_typing("/review src", 3),
            Some((0..7, "review".to_string()))
        );
        assert_eq!(super::slash_typing("/review src", 9), None);
        assert_eq!(super::slash_typing("see /src", 8), None);
        assert_eq!(super::slash_typing("/x", 0), None);
    }

    #[test]
    fn matching_commands_puts_prefixes_first() {
        let commands = vec![
            ("init".to_string(), String::new()),
            ("/compact".to_string(), "c".to_string()),
            ("recompile".to_string(), String::new()),
        ];
        let names: Vec<String> = super::matching_commands(commands, "Comp")
            .into_iter()
            .map(|c| c.0)
            .collect();
        assert_eq!(names, ["compact", "recompile"]);
    }

    use super::*;

    #[test]
    fn a_message_goes_into_a_running_turn_where_the_agent_takes_it() {
        assert!(reaches_turn(Status::Running, false, true, false));
        assert!(
            !reaches_turn(Status::Running, false, true, true),
            "it does not overtake one that waits"
        );
        assert!(
            !reaches_turn(Status::Running, false, false, false),
            "an ACP agent or the own agent queues it"
        );
        assert!(
            !reaches_turn(Status::Running, true, true, false),
            "the message before is still being sent"
        );
        assert!(
            !reaches_turn(Status::RequiresAction, false, true, false),
            "it waits for an answer first"
        );
        assert!(
            !reaches_turn(Status::Idle, false, true, false),
            "an idle session gets it as a new turn"
        );
    }
}
