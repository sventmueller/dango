//! What the composer does with what the user types: `@` mentions with completion, the editor's selection offered
//! as context, the chips of attachments, and sending or queueing the message.

mod suggesting;

use ide_thread::{Attachment, Status, UserMessage};
use objc2::runtime::Sel;
use objc2::sel;
use objc2_app_kit::{NSButton, NSColor, NSTextInputClient};
use objc2_foundation::NSRange;
use splat_i18n::{t, tf};

use super::mention::{self, Mention};
use super::suggest::Item;
use super::tab::AgentTab;
use super::{context, format, style, ui};
use ide_ui_common::util::{main_soon, ns};

/// An attachment's name and symbol, whether it is outside text, and its picture.
type Chip = ((String, &'static str), bool, Option<std::sync::Arc<[u8]>>);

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

/// Whether a message sent now goes into the turn that runs: Claude Code reads it as soon as its running tool calls
/// finish, within the turn, as its own prompt does; ACP agents take one prompt at a time and wait in the queue.
fn reaches_turn(status: Status, sending: bool, claude: bool) -> bool {
    claude && status == Status::Running && !sending
}

/// The byte offset in `text` of the UTF-16 offset `units`.
fn byte_offset(text: &str, units: usize) -> usize {
    let mut counted = 0;
    for (at, c) in text.char_indices() {
        if counted >= units {
            return at;
        }
        counted += c.len_utf16();
    }
    text.len()
}

/// The UTF-16 range of the bytes `range` of `text`.
fn utf16_range(text: &str, range: std::ops::Range<usize>) -> NSRange {
    let start = text[..range.start].encode_utf16().count();
    let length = text[range].encode_utf16().count();
    NSRange::new(start, length)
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
    /// Return in the composer: takes a completion, runs a command the app handles, such as an overlay's, else sends
    /// what was typed or queues it while a turn runs.
    pub fn submit(&self) {
        let typed_in_full = self
            .suggestions
            .chosen()
            .is_some_and(|(item, range)| self.composer.text().get(range) == Some(item.insert.as_str()));
        if typed_in_full {
            self.suggestions.hide();
        } else if self.suggestions.accept(self) {
            return;
        }
        let typed = self.composer.text().trim_end().to_string();
        if super::commands::run_typed(self, &typed) {
            return;
        }
        if self.state.borrow_mut().holds_send() {
            return;
        }
        let attached = self.state.borrow_mut().take_attachments();
        if typed.trim().is_empty() && attached.is_empty() {
            return;
        }
        self.composer.clear();
        self.refresh_chips();
        if !reads_files(&typed, &attached) {
            let (text, attachments) = resolve(&typed, attached, &self.cwd);
            return self.send_typed(text, attachments);
        }
        let (key, cwd) = (self.key, self.cwd.clone());
        let kept = (typed.clone(), attached.clone());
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
            let (text, attachments) = resolve(&kept.0, kept.1, &self.cwd);
            self.send_typed(text, attachments);
        }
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
        };
        match controller.filter(|_| mention::mentions(&message.text, &Mention::Browser)) {
            Some(controller) => {
                let key = self.key;
                context::browser(&controller, move |page| {
                    if let Some(tab) = super::get(key) {
                        let mut message = message;
                        message.attachments.extend(page);
                        tab.dispatch(message);
                    }
                });
            }
            None => self.dispatch(message),
        }
    }

    /// Sends `message` now, into the running turn where Claude Code takes it there, or queues it while a turn runs or
    /// the session is not there yet.
    pub(crate) fn dispatch(&self, message: UserMessage) {
        if self.is_driven() {
            self.deliver(message);
            return;
        }
        let (busy, into_turn) = {
            let state = self.state.borrow();
            let claude = state.source().session().is_some() && state.source().is_live();
            (
                state.running() || !state.source().is_live(),
                reaches_turn(state.status(), state.is_sending(), claude),
            )
        };
        if into_turn {
            self.deliver(message);
            return;
        }
        if busy {
            if self.launcher.waits_for_start(self) {
                self.launcher.wait_for_start(self, message);
            } else {
                self.state.borrow_mut().enqueue(message);
            }
            self.refresh_queue();
            self.parking.resume(self);
            return;
        }
        self.send_message(message);
    }

    /// Follows a keystroke in the composer; the pills follow the session's state, not the text.
    pub(crate) fn composer_changed(&self) {
        self.composer.fit();
        let text = self.composer.text();
        self.refresh_send(&text);
        self.suggestions.update(self, &text);
    }

    /// Commands of the composer's text view: arrows and Tab steer an open completion list, Esc closes it or, with
    /// nothing typed, stops the turn.
    pub(crate) fn composer_command(&self, command: Sel) -> bool {
        let open = self.suggestions.is_shown();
        if open && command == sel!(moveUp:) {
            self.suggestions.step(-1);
            return true;
        }
        if open && command == sel!(moveDown:) {
            self.suggestions.step(1);
            return true;
        }
        if open && command == sel!(insertTab:) {
            return self.suggestions.accept(self);
        }
        // A text view turns Esc into `complete:` unless the key bindings say `cancelOperation:`.
        if command == sel!(cancelOperation:) || command == sel!(complete:) {
            if self.composer.mic.is_some() && crate::host::host().cancel_dictation(&self.composer.text) {
                return true;
            }
            if open {
                self.suggestions.hide();
            } else if self.composer.text().is_empty() && super::stop::stop_key_pressed(self.mtm) {
                self.stop_turn(super::Stop::Key);
            }
            return true;
        }
        false
    }

    /// Offers the selection of the editor as context, as the composer gets the focus.
    pub(super) fn offer_selection(&self) {
        let offer = self.controller().and_then(|c| context::editor_selection(&c));
        let changed = self.state.borrow_mut().offer_selection(offer);
        if changed {
            self.refresh_chips();
        }
    }

    /// Takes the offered selection as an attachment.
    pub fn use_selection(&self) {
        let offer = self.state.borrow_mut().take_offer();
        if let Some(offer) = offer {
            let attachment = super::outside::classify(offer, &self.cwd);
            self.state.borrow_mut().attach([attachment]);
        }
        self.refresh_chips();
    }

    /// The attachments above the text, each with a button that drops it, and the offered selection.
    pub(super) fn refresh_chips(&self) {
        let chips = &self.composer.chips;
        for view in chips.arrangedSubviews().iter() {
            chips.removeArrangedSubview(&view);
            view.removeFromSuperview();
        }
        let (names, arriving, offer) = {
            let state = self.state.borrow();
            let names: Vec<Chip> = state
                .attachments()
                .iter()
                .map(|a| {
                    let picture = match a {
                        Attachment::Image { data, .. } => Some(data.clone()),
                        _ => None,
                    };
                    (
                        chip_name(&self.cwd, a),
                        matches!(a, Attachment::External { .. }),
                        picture,
                    )
                })
                .collect();
            (
                names,
                state.arrivals(),
                state.offer().map(|o| chip_name(&self.cwd, o).0),
            )
        };
        let pictures = self.timeline().inputs().borrow().pictures.clone();
        for (n, ((name, symbol), outside, picture)) in names.iter().enumerate() {
            let tag = isize::try_from(n).unwrap_or(-1);
            let removal = tf("{} entfernen", &[name]);
            if let Some(picture) = picture {
                let remove = ui::symbol_button(
                    self.mtm,
                    "xmark.circle.fill",
                    &removal,
                    style::chat(13.0),
                    &self.target,
                    sel!(ideAgentRemoveAttachment:),
                    tag,
                );
                chips.addArrangedSubview(&ui::picture_tile(self.mtm, picture, name, Some(&remove), &pictures));
                continue;
            }
            let remove = ui::symbol_button(
                self.mtm,
                "xmark",
                &removal,
                style::chat(8.0),
                &self.target,
                sel!(ideAgentRemoveAttachment:),
                tag,
            );
            chips.addArrangedSubview(&chip(self.mtm, symbol, name, &remove, (false, *outside)));
        }
        for _ in 0..arriving {
            let name = ui::label(
                self.mtm,
                t("Bild"),
                &style::chat_small(),
                &NSColor::secondaryLabelColor(),
            );
            chips.addArrangedSubview(&ui::row(self.mtm, 3.0, &[&ui::spinner(self.mtm), &name]));
        }
        if let Some(offer) = &offer {
            let take = ui::symbol_button(
                self.mtm,
                "plus.circle",
                t("Auswahl anhängen"),
                style::chat(10.0),
                &self.target,
                sel!(ideAgentUseSelection:),
                0,
            );
            let label = tf("Auswahl: {}", &[offer]);
            chips.addArrangedSubview(&chip(self.mtm, "text.cursor", &label, &take, (true, false)));
        }
        chips.addArrangedSubview(&ui::spacer(self.mtm));
        chips.setHidden(names.is_empty() && arriving == 0 && offer.is_none());
        self.refresh_composer();
    }
}

fn chip_name(cwd: &std::path::Path, attachment: &Attachment) -> (String, &'static str) {
    match attachment {
        Attachment::Image { name, .. } => (name.clone().unwrap_or_else(|| t("Bild").to_string()), "photo"),
        Attachment::File { path, lines } => {
            let mut name = format::short_path(&path.to_string_lossy(), cwd);
            if let Some((a, b)) = lines {
                name.push_str(&format!(":{a}–{b}"));
            }
            (name, "doc.text")
        }
        Attachment::Selection { path, lines, .. } => (
            format!(
                "{}:{}–{}",
                format::short_path(&path.to_string_lossy(), cwd),
                lines.0,
                lines.1
            ),
            "text.cursor",
        ),
        Attachment::External { label, .. } => (label.clone(), "globe"),
    }
}

/// A chip: offered rather than attached, or with the mark of outside text.
fn chip(
    mtm: objc2::MainThreadMarker,
    symbol: &str,
    name: &str,
    button: &NSButton,
    (offered, outside): (bool, bool),
) -> objc2::rc::Retained<objc2_app_kit::NSBox> {
    let tone = if offered {
        NSColor::secondaryLabelColor()
    } else {
        NSColor::labelColor()
    };
    let icon = ui::icon(mtm, symbol, name, style::chat(10.0), &NSColor::secondaryLabelColor());
    let label = ui::label(mtm, name, &style::chat_small(), &tone);
    let line = if outside {
        ui::row(mtm, 3.0, &[&icon, &label, &super::outside::marker(mtm), button])
    } else {
        ui::row(mtm, 3.0, &[&icon, &label, button])
    };
    let border = if offered {
        NSColor::controlAccentColor().colorWithAlphaComponent(0.6)
    } else if outside {
        NSColor::systemOrangeColor().colorWithAlphaComponent(0.6)
    } else {
        NSColor::separatorColor()
    };
    ui::framed(mtm, &line, &border, None, 5.0, ui::insets(2.0, 5.0, 2.0, 4.0))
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
    fn only_claude_takes_a_message_into_a_running_turn() {
        assert!(reaches_turn(Status::Running, false, true));
        assert!(
            !reaches_turn(Status::Running, false, false),
            "an ACP agent or the own agent queues it"
        );
        assert!(
            !reaches_turn(Status::Running, true, true),
            "the message before is still being sent"
        );
        assert!(
            !reaches_turn(Status::RequiresAction, false, true),
            "it waits for an answer first"
        );
        assert!(
            !reaches_turn(Status::Idle, false, true),
            "an idle session gets it as a new turn"
        );
    }

    #[test]
    fn offsets_count_utf16_units_as_text_views_do() {
        let text = "ä @src";
        assert_eq!(byte_offset(text, 2), 3);
        assert_eq!(utf16_range(text, 3..7), NSRange::new(2, 4));
    }
}
