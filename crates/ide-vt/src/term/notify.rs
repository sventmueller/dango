//! Desktop notifications as kitty's OSC 99 specifies them (F225; the text this follows is
//! <https://sw.kovidgoyal.net/kitty/desktop-notifications/>, kitty 0.36): metadata of `key=value` pairs, payloads in
//! chunks under one identifier until `d=1`, plain or base64, title, body and buttons, closing, the query for what the
//! terminal supports and the one for which notifications are still shown. Showing them, and reporting clicks and
//! closes back, is the owner's.

use super::{Event, Outbox};
use crate::scan::{Notification, Occasion, Urgency};

/// The most notifications assembled at once; the oldest goes first.
const MOST_PENDING: usize = 16;
/// The most characters a title, a body or the buttons keep, against a program that never ends one.
const MOST_TEXT: usize = 4096;
/// What the terminal answers to `p=?`: the actions, close events, occasions, payloads, sounds, urgencies and expiry
/// it implements.
const SUPPORTED: &str =
    "a=focus,report:c=1:o=always,unfocused,invisible:p=title,body,close,?,alive,buttons:s=system,silent:u=0,1,2:w=1";

/// Notifications whose chunks are still coming, by identifier; none for an anonymous one.
#[derive(Debug, Default)]
pub(super) struct Notifications {
    assembling: Vec<(Option<String>, Assembly)>,
}

#[derive(Debug, Default)]
struct Assembly {
    notification: Notification,
    title: Text,
    body: Text,
    buttons: Text,
}

/// A payload as its chunks arrive: base64 decodes once it is whole groups of four characters and becomes text once
/// it ended, so a chunk may end in the middle of a group or of a character.
#[derive(Debug, Default)]
struct Text {
    text: String,
    encoded: String,
    decoded: Vec<u8>,
}

impl Text {
    fn push(&mut self, payload: &str, base64: bool) {
        if base64 {
            self.encoded.push_str(payload);
            if self.encoded.len().is_multiple_of(4) {
                self.decode();
            }
        } else {
            self.settle();
            self.append(payload);
        }
    }

    /// Decodes the base64 that came, up to the bytes `MOST_TEXT` characters may take.
    fn decode(&mut self) {
        let encoded = std::mem::take(&mut self.encoded);
        if let Some(bytes) = ide_vt_shapes::base64(encoded.as_bytes()) {
            let room = (MOST_TEXT * char::MAX.len_utf8()).saturating_sub(self.decoded.len());
            self.decoded.extend(bytes.into_iter().take(room));
        }
    }

    /// Makes text of what was decoded, as nothing continues it.
    fn settle(&mut self) {
        self.decode();
        let decoded = std::mem::take(&mut self.decoded);
        self.append(&String::from_utf8_lossy(&decoded));
    }

    /// Appends `text` without control characters, which the protocol does not allow, up to `MOST_TEXT` characters.
    fn append(&mut self, text: &str) {
        let room = MOST_TEXT.saturating_sub(self.text.chars().count());
        self.text.extend(text.chars().filter(|c| !c.is_control()).take(room));
    }

    fn finish(&mut self) -> String {
        self.settle();
        std::mem::take(&mut self.text)
    }
}

/// The metadata of one OSC 99 sequence.
struct Meta<'a> {
    id: Option<String>,
    done: bool,
    base64: bool,
    payload: &'a str,
    pairs: Vec<(&'a str, &'a str)>,
}

fn meta(metadata: &str) -> Meta<'_> {
    let pairs: Vec<(&str, &str)> = metadata.split(':').filter_map(|pair| pair.split_once('=')).collect();
    let value = |key: &str| pairs.iter().rev().find(|(k, _)| *k == key).map(|(_, v)| *v);
    Meta {
        id: value("i").map(sanitized).filter(|id| !id.is_empty()),
        done: value("d") != Some("0"),
        base64: value("e") == Some("1"),
        payload: value("p").unwrap_or("title"),
        pairs,
    }
}

/// `id` with only the characters the protocol allows in an identifier, as answers carry it back to the program.
fn sanitized(id: &str) -> String {
    id.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '.'))
        .take(256)
        .collect()
}

impl Notifications {
    /// OSC 99 with its `metadata` and `payload`, the payload's semicolons already joined back.
    pub(super) fn receive(&mut self, metadata: &str, payload: &str, out: &mut Outbox) {
        let meta = meta(metadata);
        let shown_id = meta.id.clone().unwrap_or_else(|| "0".into());
        match meta.payload {
            "?" => out.reply(format!("\x1b]99;i={shown_id}:p=?;{SUPPORTED}\x1b\\")),
            "alive" => out.push(Event::NotificationsAlive(shown_id)),
            "close" => {
                if let Some(id) = meta.id {
                    self.assembling
                        .retain(|(known, _)| known.as_deref() != Some(id.as_str()));
                    out.push(Event::NotificationClose(id));
                }
            }
            kind => {
                let assembly = self.assembly(meta.id.clone());
                apply(&mut assembly.notification, &meta.pairs);
                match kind {
                    "title" => assembly.title.push(payload, meta.base64),
                    "body" => assembly.body.push(payload, meta.base64),
                    "buttons" => assembly.buttons.push(payload, meta.base64),
                    _ => {}
                }
                if meta.done {
                    self.finish(meta.id, out);
                }
            }
        }
    }

    /// Hands the notification under `id` to the owner, unless it has neither title nor body.
    fn finish(&mut self, id: Option<String>, out: &mut Outbox) {
        let Some(at) = self.assembling.iter().position(|(known, _)| *known == id) else {
            return;
        };
        let (_, mut assembly) = self.assembling.remove(at);
        let title = assembly.title.finish();
        let body = assembly.body.finish();
        if title.is_empty() && body.is_empty() {
            return;
        }
        let mut notification = assembly.notification;
        notification.title = (!title.is_empty()).then_some(title);
        notification.body = body;
        notification.buttons = assembly
            .buttons
            .finish()
            .split('\u{2028}')
            .filter(|button| !button.trim().is_empty())
            .map(|button| button.trim().to_string())
            .collect();
        notification.id = id;
        out.push(Event::Notification(notification));
    }

    /// The notification being assembled under `id`; a new one with kitty's defaults where none is.
    fn assembly(&mut self, id: Option<String>) -> &mut Assembly {
        let at = match self.assembling.iter().position(|(known, _)| *known == id) {
            Some(at) => at,
            None => {
                if self.assembling.len() >= MOST_PENDING {
                    self.assembling.remove(0);
                }
                let notification = Notification {
                    focus: true,
                    occasion: Occasion::Always,
                    ..Notification::default()
                };
                self.assembling.push((
                    id,
                    Assembly {
                        notification,
                        ..Assembly::default()
                    },
                ));
                self.assembling.len() - 1
            }
        };
        &mut self.assembling[at].1
    }

    /// Forgets what was being assembled, as a full reset does.
    pub(super) fn clear(&mut self) {
        self.assembling.clear();
    }
}

/// Sets what the metadata says of how the notification behaves; unknown keys and values are ignored.
fn apply(notification: &mut Notification, pairs: &[(&str, &str)]) {
    for &(key, value) in pairs {
        match key {
            "a" => {
                for action in value.split(',') {
                    match action {
                        "focus" => notification.focus = true,
                        "-focus" => notification.focus = false,
                        "report" => notification.report = true,
                        "-report" => notification.report = false,
                        _ => {}
                    }
                }
            }
            "c" => notification.report_close = value == "1",
            "o" => {
                notification.occasion = match value {
                    "unfocused" => Occasion::Unfocused,
                    "invisible" => Occasion::Invisible,
                    _ => Occasion::Always,
                };
            }
            "u" => {
                notification.urgency = match value {
                    "0" => Urgency::Low,
                    "2" => Urgency::Critical,
                    _ => Urgency::Normal,
                };
            }
            "w" => notification.expire_ms = value.parse::<u32>().ok().filter(|ms| *ms > 0),
            "s" => {
                let name = ide_vt_shapes::base64(value.as_bytes()).unwrap_or_default();
                notification.silent = name == b"silent";
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Size, Terminal};

    fn terminal() -> Terminal {
        Terminal::new(Size { columns: 40, lines: 5 }, 0)
    }

    fn events(terminal: &mut Terminal, output: &str) -> Vec<Event> {
        terminal.advance(output.as_bytes());
        terminal.take_events()
    }

    fn shown(events: &[Event]) -> Vec<Notification> {
        events
            .iter()
            .filter_map(|event| match event {
                Event::Notification(notification) => Some(notification.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_single_line_shows_as_a_title_with_kittys_defaults() {
        let mut terminal = terminal();
        let shown = shown(&events(&mut terminal, "\x1b]99;;Hello world\x1b\\"));
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].title.as_deref(), Some("Hello world"));
        assert_eq!(shown[0].occasion, Occasion::Always);
        assert!(shown[0].focus && !shown[0].report && shown[0].id.is_none());
    }

    #[test]
    fn chunks_under_one_id_join_until_done_and_base64_may_split_a_group() {
        let mut terminal = terminal();
        let first = events(
            &mut terminal,
            "\x1b]99;i=1:d=0;Hello\x1b\\\x1b]99;i=1:d=0:p=body:e=1;VGhpcyBpc\x1b\\",
        );
        assert!(shown(&first).is_empty());
        // "This is cool; really" in base64, cut after the ninth character, inside a group of four.
        let rest = events(
            &mut terminal,
            "\x1b]99;i=1:d=0:p=body:e=1;yBjb29sOyBy\x1b\\\x1b]99;i=1:p=body:e=1;ZWFsbHk=\x1b\\",
        );
        let shown = shown(&rest);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].title.as_deref(), Some("Hello"));
        assert_eq!(shown[0].body, "This is cool; really");
        assert_eq!(shown[0].id.as_deref(), Some("1"));
    }

    #[test]
    fn the_metadata_sets_actions_occasion_urgency_sound_expiry_and_buttons() {
        let mut terminal = terminal();
        let output = "\x1b]99;i=b:d=0:a=report,-focus:c=1:o=unfocused:u=2:w=5000:s=c2lsZW50;Build\x1b\\\
                      \x1b]99;i=b:p=buttons;Retry\u{2028}Open log\x1b\\";
        let shown = shown(&events(&mut terminal, output));
        let notification = &shown[0];
        assert!(notification.report && !notification.focus && notification.report_close);
        assert_eq!(notification.occasion, Occasion::Unfocused);
        assert_eq!(notification.urgency, Urgency::Critical);
        assert_eq!(notification.expire_ms, Some(5000));
        assert!(notification.silent);
        assert_eq!(notification.buttons, vec!["Retry".to_string(), "Open log".to_string()]);
    }

    #[test]
    fn the_query_is_answered_with_a_cleaned_id_and_close_and_alive_go_to_the_owner() {
        let mut terminal = terminal();
        let replies = events(&mut terminal, "\x1b]99;i=q$1%:p=?;\x1b\\");
        assert_eq!(
            replies,
            vec![Event::Reply(format!("\x1b]99;i=q1:p=?;{SUPPORTED}\x1b\\").into_bytes())]
        );
        assert_eq!(
            events(&mut terminal, "\x1b]99;i=x:p=close;\x1b\\"),
            vec![Event::NotificationClose("x".into())]
        );
        assert!(
            events(&mut terminal, "\x1b]99;p=close;\x1b\\").is_empty(),
            "closing without an id does nothing"
        );
        assert_eq!(
            events(&mut terminal, "\x1b]99;i=m:p=alive;\x1b\\"),
            vec![Event::NotificationsAlive("m".into())]
        );
    }

    #[test]
    fn a_notification_without_text_or_with_controls_is_dropped_or_cleaned() {
        let mut terminal = terminal();
        assert!(shown(&events(&mut terminal, "\x1b]99;p=icon;abc\x1b\\")).is_empty());
        let cleaned = shown(&events(&mut terminal, "\x1b]99;e=1;YQliDGM=\x1b\\"));
        assert_eq!(cleaned[0].title.as_deref(), Some("abc"));
    }

    #[test]
    fn a_character_split_between_two_encoded_chunks_stays_whole() {
        let mut terminal = terminal();
        // "abé" in base64, cut after the first of the two bytes of "é".
        let output = "\x1b]99;i=1:d=0:e=1;YWLD\x1b\\\x1b]99;i=1:e=1;qQ==\x1b\\";
        let shown = shown(&events(&mut terminal, output));
        assert_eq!(shown[0].title.as_deref(), Some("abé"));
    }
}
