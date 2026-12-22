//! What the terminals' programs asked of their notifications by kitty's OSC 99 (Tapa's F225), kept until each closes:
//! whom to tell of a click, a button or the closing, and the kinds of buttons registered with macOS.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use ide_terminal::event::Notification;
use ide_ui_common::notify::Category;

/// What starts the identifier of a terminal's notification, followed by its view's id; a new one replaces the last.
pub(super) const PREFIX: &str = "terminal-";

/// The most notifications whose answers are kept.
const MOST_SHOWN: usize = 256;

/// What a program asked of a notification of OSC 99 it showed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Asked {
    pub(super) view: u64,
    /// The program's identifier, `0` where it gave none, as answers carry it.
    pub(super) id: String,
    pub(super) focus: bool,
    pub(super) report: bool,
    pub(super) report_close: bool,
    /// It went to macOS; else only the red dot on its tab shows it, which goes once the user looks.
    pub(super) posted: bool,
}

#[derive(Default)]
pub(crate) struct Asks {
    shown: RefCell<HashMap<String, Asked>>,
    /// Numbers notifications of OSC 99 without an identifier apart.
    anonymous: Cell<u64>,
    /// The categories registered so far, as registering replaces all of them.
    categories: RefCell<Vec<Category>>,
    #[cfg(feature = "selftest")]
    answers: RefCell<Vec<(u64, String)>>,
}

/// Whether the program asked more of `notification` than to show it, which only OSC 99 can.
pub(super) fn asks_back(notification: &Notification) -> bool {
    notification.id.is_some()
        || notification.report
        || notification.report_close
        || notification.expire_ms.is_some()
        || !notification.buttons.is_empty()
}

impl Asks {
    /// The identifier `notification` of view `view` is posted under: one per view for OSC 9 and OSC 777, so a new one
    /// replaces the last, and for OSC 99 the program's identifier or a number of its own.
    pub(super) fn identifier(&self, view: u64, notification: &Notification) -> String {
        match &notification.id {
            Some(id) => format!("{PREFIX}{view}:{id}"),
            None if asks_back(notification) => {
                let number = self.anonymous.replace(self.anonymous.get() + 1);
                format!("{PREFIX}{view}:#{number}")
            }
            None => format!("{PREFIX}{view}"),
        }
    }

    pub(super) fn keep(&self, identifier: String, asked: Asked) {
        let mut shown = self.shown.borrow_mut();
        if shown.len() >= MOST_SHOWN {
            shown.clear();
        }
        shown.insert(identifier, asked);
    }

    pub(super) fn get(&self, identifier: &str) -> Option<Asked> {
        self.shown.borrow().get(identifier).cloned()
    }

    pub(super) fn take(&self, identifier: &str) -> Option<Asked> {
        self.shown.borrow_mut().remove(identifier)
    }

    /// The identifiers of view `view`'s notifications that only its tab's red dot shows.
    pub(super) fn dotted(&self, view: u64) -> Vec<String> {
        self.shown
            .borrow()
            .iter()
            .filter(|(_, asked)| asked.view == view && !asked.posted)
            .map(|(identifier, _)| identifier.clone())
            .collect()
    }

    /// The category for `buttons` and the report of a dismissal, none where neither is asked; with the categories to
    /// register where it is new.
    pub(super) fn category(&self, buttons: &[String], report_close: bool) -> (Option<String>, Option<Vec<Category>>) {
        if buttons.is_empty() && !report_close {
            return (None, None);
        }
        let id = format!("osc99:{}:{}", u8::from(report_close), buttons.join("\u{2028}"));
        let mut categories = self.categories.borrow_mut();
        if categories.iter().any(|known| known.id == id) {
            return (Some(id), None);
        }
        categories.push(Category {
            id: id.clone(),
            buttons: buttons.to_vec(),
            reports_dismissal: report_close,
        });
        (Some(id), Some(categories.clone()))
    }

    #[cfg(feature = "selftest")]
    pub(super) fn note_answer(&self, view: u64, reply: &str) {
        self.answers.borrow_mut().push((view, reply.to_string()));
    }

    #[cfg(feature = "selftest")]
    pub(super) fn answers_of(&self, view: u64) -> Vec<String> {
        self.answers
            .borrow()
            .iter()
            .filter(|(of, _)| *of == view)
            .map(|(_, reply)| reply.clone())
            .collect()
    }
}

/// The view a notification's identifier names: `terminal-<view>`, or `terminal-<view>:<id>` for OSC 99.
pub(super) fn view_of(identifier: &str) -> Option<u64> {
    let rest = identifier.strip_prefix(PREFIX)?;
    rest.split_once(':').map_or(rest, |(view, _)| view).parse().ok()
}

/// The program's identifier in the notification identifier `identifier` of view `view`, none for one it gave none.
pub(super) fn program_id(view: u64, identifier: &str) -> Option<&str> {
    identifier
        .strip_prefix(PREFIX)?
        .strip_prefix(&view.to_string())?
        .strip_prefix(':')
        .filter(|id| !id.starts_with('#'))
}

/// The answer that the notification `id` closed.
pub(super) fn closed_reply(id: &str) -> String {
    format!("\x1b]99;i={id}:p=close;\x1b\\")
}

/// The answer that the user clicked the notification `id`, or with `button` one of its buttons, counted from 1.
pub(super) fn activated_reply(id: &str, button: Option<usize>) -> String {
    let button = button.map(|number| number.to_string()).unwrap_or_default();
    format!("\x1b]99;i={id};{button}\x1b\\")
}

/// The answer to the query `query` of which notifications still show.
pub(super) fn alive_reply(query: &str, ids: &[String]) -> String {
    format!("\x1b]99;i={query}:p=alive;{}\x1b\\", ids.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kitty(id: Option<&str>, report_close: bool) -> Notification {
        Notification {
            body: "done".into(),
            id: id.map(str::to_string),
            report_close,
            ..Notification::default()
        }
    }

    #[test]
    fn osc_9_replaces_the_last_and_osc_99_keeps_its_identifier_or_gets_a_number() {
        let asks = Asks::default();
        assert_eq!(asks.identifier(4, &kitty(None, false)), "terminal-4");
        assert_eq!(asks.identifier(4, &kitty(Some("build"), false)), "terminal-4:build");
        assert_eq!(asks.identifier(4, &kitty(None, true)), "terminal-4:#0");
        assert_eq!(asks.identifier(4, &kitty(None, true)), "terminal-4:#1");
    }

    #[test]
    fn the_identifier_names_the_terminal_and_the_programs_own() {
        assert_eq!(view_of("terminal-42"), Some(42));
        assert_eq!(view_of("terminal-42:build-1"), Some(42));
        assert_eq!(view_of("terminal-42:#3"), Some(42));
        assert_eq!(view_of("agent-42"), None);
        assert_eq!(program_id(42, "terminal-42:build-1"), Some("build-1"));
        assert_eq!(program_id(42, "terminal-42:#3"), None);
        assert_eq!(program_id(42, "terminal-421:x"), None);
        assert_eq!(program_id(42, "terminal-42"), None);
    }

    #[test]
    fn the_answers_are_kittys() {
        assert_eq!(closed_reply("t1"), "\x1b]99;i=t1:p=close;\x1b\\");
        assert_eq!(activated_reply("t1", None), "\x1b]99;i=t1;\x1b\\");
        assert_eq!(activated_reply("t1", Some(2)), "\x1b]99;i=t1;2\x1b\\");
        assert_eq!(
            alive_reply("q", &["a".into(), "b".into()]),
            "\x1b]99;i=q:p=alive;a,b\x1b\\"
        );
    }

    #[test]
    fn a_category_is_registered_once_and_only_where_it_is_needed() {
        let asks = Asks::default();
        assert_eq!(asks.category(&[], false), (None, None));
        let buttons = ["Ja".to_string(), "Nein".to_string()];
        let (id, register) = asks.category(&buttons, true);
        assert_eq!(id.as_deref(), Some("osc99:1:Ja\u{2028}Nein"));
        assert_eq!(register.map(|all| all.len()), Some(1));
        assert_eq!(asks.category(&buttons, true).1, None);
        assert_eq!(asks.category(&[], true).1.map(|all| all.len()), Some(2));
    }

    #[test]
    fn only_the_notifications_the_dot_alone_shows_go_once_the_user_looks() {
        let asks = Asks::default();
        let asked = |view, posted| Asked {
            view,
            id: "0".into(),
            focus: true,
            report: false,
            report_close: true,
            posted,
        };
        asks.keep("terminal-1:#0".into(), asked(1, false));
        asks.keep("terminal-1:#1".into(), asked(1, true));
        asks.keep("terminal-2:#2".into(), asked(2, false));
        assert_eq!(asks.dotted(1), vec!["terminal-1:#0".to_string()]);
        assert_eq!(asks.take("terminal-1:#0").map(|a| a.view), Some(1));
        assert!(asks.dotted(1).is_empty());
    }
}
