//! What the composer does with what the user types beyond its compose field: slash commands and `@terminal` and
//! `@browser` among the completions, the editor's selection offered as context, and what follows as the text changes.

use std::ops::Range;

use splat_i18n::t;

use super::context;
use super::field::{Hooks, chip_name};
use super::mention;
use super::suggest::Item;
use super::tab::AgentTab;

mod outbox;
pub(crate) use outbox::OutboxFile;
pub use outbox::{LastWrites, keep_for_next_start};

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
        if self.views.composer().field.complete() || self.send_dictation() {
            return;
        }
        crate::sending::submit_typed(self);
    }

    /// Ends a dictation into the composer, which sends once its text is in; whether one ran.
    pub(super) fn send_dictation(&self) -> bool {
        crate::host::host().send_dictation(&self.views.composer().field.text_view)
    }

    /// Offers the selection of the editor as context, as the composer gets the focus.
    pub(super) fn offer_selection(&self) {
        let offer = self.controller().and_then(|c| context::editor_selection(&c));
        let attached = self.views.composer().field.attachments();
        let changed = self.state.borrow_mut().offer_selection(offer, &attached);
        if changed {
            self.refresh_chips();
        }
    }

    /// Takes the offered selection as an attachment.
    pub fn use_selection(&self) {
        let offer = self.state.borrow_mut().take_offer();
        match offer {
            Some(offer) => self.views.composer().field.attach_classified(offer),
            None => self.refresh_chips(),
        }
    }

    /// The attachments above the text and the offered selection, and the pills and the send button that follow them.
    pub(super) fn refresh_chips(&self) {
        self.views.composer().field.refresh_chips();
        self.refresh_composer();
    }
}

impl Hooks for AgentTab {
    fn text_changed(&self) {
        self.refresh_send(&self.views.composer().text());
        self.outbox.draft_changed(self);
    }

    fn attachments_changed(&self) {
        self.refresh_composer();
        self.outbox.draft_changed(self);
    }

    fn submit(&self) {
        AgentTab::submit(self);
    }

    /// The card shows the focus, and the editor's selection is offered as context while the composer has it.
    fn focused(&self, focused: bool) {
        self.views.composer().show_focus(focused);
        if focused {
            self.offer_selection();
        }
    }

    /// Esc with nothing typed stops the turn.
    fn escape(&self) {
        if self.views.composer().text().is_empty() && super::stop::stop_key_pressed(self.mtm) {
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
        self.state.borrow().offer().map(|o| chip_name(self.cwd(), o).0)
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
}
