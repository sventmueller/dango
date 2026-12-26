//! New threads asked for with a first prompt wait in the outbox like any prompt (F8), so they go again under their
//! command id after the app ended or the server restarted, and the server opens one tab for them; their rows come
//! back from the outbox, and a refused or expired one keeps its prompt as a draft until the user decides. A prompt to
//! a tab closed elsewhere shows here the same way, as its thread is no longer listed.

use std::ptr::NonNull;

use block2::RcBlock;
use ide_companion::CAN_OPEN_WITH_IMAGES;
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_ui_kit::{UIAlertAction, UIAlertActionStyle, UIAlertController, UIAlertControllerStyle};
use splat_i18n::t;

use super::SessionsController;
use crate::appearance::{agent_name, ns};
use crate::compose::SessionList;
use crate::compose_model::title;
use crate::deliver;
use crate::outbox::Entry;
use crate::outbox::Outcome;
use crate::prompts::{self, now};
use crate::sessions_model::board::Heard;
use crate::sessions_model::unopened::{self, Choice, Draft};

impl SessionList for SessionsController {
    fn opening(&self, title: &str, agent: &str) -> String {
        self.opening(title, agent)
    }

    fn opening_sent(&self, id: &str, command: &str) {
        self.opening_sent(id, command);
    }

    fn opened(&self, id: &str) {
        self.opened(id);
    }

    fn not_opened(&self, id: &str) {
        self.not_opened(id);
    }

    fn show_terminal(&self, session: &str, title: &str, animated: bool) {
        self.show_terminal(session, title, animated);
    }

    fn can_trust(&self, workspace: &str) -> bool {
        self.can_trust(workspace)
    }
}

impl SessionsController {
    /// Shows the rows of the new threads that wait in the outbox, and from now on hears what the deliverer is told.
    pub(super) fn take_outbox(&self) {
        let mtm = self.mtm();
        let weak = Weak::from(self);
        prompts::then(mtm, move |_, _| {
            if let Some(this) = weak.load() {
                this.restore_opening();
            }
        });
        let weak = Weak::from(self);
        deliver::watch(mtm, move |id, outcome| {
            let Some(this) = weak.load() else { return false };
            this.heard(id, outcome);
            true
        });
    }

    fn restore_opening(&self) {
        for entry in prompts::of_workspace(self.mtm(), &self.ivars().workspace.id) {
            let title = row_title(&entry);
            let restored = self.ivars().board.borrow_mut().restore(&entry, &title, now());
            if let Some((_, true)) = restored {
                prompts::seen(self.mtm(), std::slice::from_ref(&entry.command.id));
            }
        }
        self.redraw();
    }

    /// Notes on the row of the new thread of command `id` what the deliverer heard of it.
    fn heard(&self, id: &str, outcome: &Outcome) {
        let entry = matches!(outcome, Outcome::Refused(_))
            .then(|| prompts::get(self.mtm(), id))
            .flatten()
            .map(|entry| (row_title(&entry), entry));
        let entry = entry.as_ref().map(|(title, entry)| (entry, title.as_str()));
        let heard = self.ivars().board.borrow_mut().heard(id, outcome, entry, now());
        match heard {
            Heard::Nothing => {}
            Heard::Opened(row) => {
                self.opened(&row);
                crate::signals::refresh_macs();
            }
            Heard::Unopened(row) => {
                prompts::seen(self.mtm(), &[id.to_owned()]);
                self.redraw();
                self.offer_draft(&row);
            }
        }
    }

    /// A tap on row `row`, which failed: says why and offers what becomes of its prompt, where the outbox still holds
    /// it; a row that only waited too long goes, as its command may still open the thread.
    pub(super) fn tapped_failed(&self, row: &str) {
        let command = self.ivars().board.borrow().command(row);
        let entry = command.and_then(|command| prompts::get(self.mtm(), &command));
        let decides = self.ivars().board.borrow_mut().explain(row, entry.as_ref(), now());
        self.redraw();
        if decides {
            self.offer_draft(row);
        }
    }

    /// Says why the thread of row `row` was not opened and offers to edit its prompt or discard it; one whose arrival is
    /// unclear goes again under its id instead, as the server opens one tab per command.
    fn offer_draft(&self, row: &str) {
        let Some((command, why)) = self.ivars().board.borrow().failure(row) else {
            return;
        };
        let Some(entry) = prompts::get(self.mtm(), &command) else {
            return;
        };
        let mtm = self.mtm();
        let alert = UIAlertController::alertControllerWithTitle_message_preferredStyle(
            Some(&ns(unopened::title(&entry))),
            Some(&ns(&why)),
            UIAlertControllerStyle::Alert,
            mtm,
        );
        alert.addAction(&UIAlertAction::actionWithTitle_style_handler(
            Some(&ns(t("Abbrechen"))),
            UIAlertActionStyle::Cancel,
            None,
            mtm,
        ));
        for choice in unopened::choices(&entry, now()) {
            let action = self.action(row, &entry, choice);
            alert.addAction(&action);
            alert.setPreferredAction(Some(&action));
        }
        self.presentViewController_animated_completion(&alert, true, None);
    }

    /// The alert's button that does `choice` with the prompt of `entry` on row `row`.
    fn action(&self, row: &str, entry: &Entry, choice: Choice) -> objc2::rc::Retained<UIAlertAction> {
        let (title, style) = match choice {
            Choice::Again => (t("Erneut senden"), UIAlertActionStyle::Default),
            Choice::Edit => (t("Bearbeiten"), UIAlertActionStyle::Default),
            Choice::Discard => (t("Verwerfen"), UIAlertActionStyle::Destructive),
        };
        let (weak, row, entry) = (Weak::from(self), row.to_owned(), entry.clone());
        let handler = RcBlock::new(move |_: NonNull<UIAlertAction>| {
            if let Some(this) = weak.load() {
                this.chose(&row, &entry, choice);
            }
        });
        UIAlertAction::actionWithTitle_style_handler(Some(&ns(title)), style, Some(&handler), self.mtm())
    }

    fn chose(&self, row: &str, entry: &Entry, choice: Choice) {
        let id = &entry.command.id;
        let mtm = self.mtm();
        match choice {
            Choice::Again => {
                self.ivars().board.borrow_mut().again(row);
                self.redraw();
                prompts::again(mtm, id);
                return deliver::again(mtm, id);
            }
            Choice::Edit => {
                let Some((workspace, agent)) = unopened::place(entry) else {
                    return;
                };
                let draft = Draft::of(entry, row, self.server_can(workspace, CAN_OPEN_WITH_IMAGES));
                let to = (workspace, agent, &*agent_name(agent));
                return crate::compose::ask_prompt(self, to, self.ivars().demo, draft);
            }
            Choice::Discard => {}
        }
        crate::diag::note(id, "new thread dropped by the user");
        prompts::settle(std::slice::from_ref(id));
        self.not_opened(row);
    }
}

/// The title of the row that stands for the thread of `entry`.
fn row_title(entry: &Entry) -> String {
    let agent = unopened::place(entry).map_or("", |(_, agent)| agent);
    title(entry.text(), agent)
}
