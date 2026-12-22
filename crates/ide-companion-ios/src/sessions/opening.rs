//! New threads asked for with a first prompt wait in the outbox like any prompt (F8), so they go again under their
//! command id after the app ended or the server restarted, and the server opens one tab for them; their rows come
//! back from the outbox, and a refused or expired one keeps its prompt as a draft until the user decides. A prompt to
//! a tab closed elsewhere shows here the same way, as its thread is no longer listed.

use std::ptr::NonNull;

use block2::RcBlock;
use ide_companion::outbox::{Hold, Note, UNCLEAR_TRIES};
use ide_companion::{Action, CAN_OPEN_WITH_IMAGES, Session};
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_ui_kit::{UIAlertAction, UIAlertActionStyle, UIAlertController, UIAlertControllerStyle};
use splat_i18n::{t, tf};

use super::SessionsController;
use crate::appearance::{agent_name, ns};
use crate::compose::Draft;
use crate::outbox::Entry;
use crate::outbox::deliver::{self, Outcome};
use crate::outbox::send::{self, now};

/// Why the new thread of `entry` was not opened, or its prompt not sent, at `now`, once that is known.
fn why_not(entry: &Entry, now: f64) -> Option<String> {
    match (&entry.note, entry.hold(now)) {
        (Some(Note::Closed(why)), _) => Some(why.clone()),
        (Some(Note::Refused(why)), _) => Some(tf("Abgelehnt: {}", &[why])),
        (_, Some(Hold::Expired)) => Some(t("Nicht gesendet: abgelaufen").to_owned()),
        (_, Some(Hold::ImageGone)) => Some(t("Nicht gesendet: Bild fehlt").to_owned()),
        (Some(Note::Unclear), None) if entry.unclear >= UNCLEAR_TRIES => Some(t("Unklar, ob angekommen").to_owned()),
        _ => None,
    }
}

/// The title of a row for a new thread of `agent` whose first prompt is `text`, which images alone leave empty.
pub(crate) fn title(text: &str, agent: &str) -> String {
    match text.lines().next().filter(|line| !line.is_empty()) {
        Some(line) => line.to_owned(),
        None => tf("Neuer Thread mit {}", &[&agent_name(agent)]),
    }
}

/// Says on `from` that a new thread was not opened, as its prompt could not be kept for reason `why`, and offers to
/// edit the prompt with `again` or discard it.
pub(crate) fn not_kept(from: &SessionsController, why: &str, again: Box<dyn Fn(&SessionsController)>) {
    let mtm = from.mtm();
    let alert = UIAlertController::alertControllerWithTitle_message_preferredStyle(
        Some(&ns(t("Thread nicht geöffnet"))),
        Some(&ns(why)),
        UIAlertControllerStyle::Alert,
        mtm,
    );
    alert.addAction(&UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("Verwerfen"))),
        UIAlertActionStyle::Destructive,
        None,
        mtm,
    ));
    let weak = Weak::from(from);
    let edit = RcBlock::new(move |_: NonNull<UIAlertAction>| {
        if let Some(from) = weak.load() {
            again(&from);
        }
    });
    let edit = UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("Bearbeiten"))),
        UIAlertActionStyle::Default,
        Some(&edit),
        mtm,
    );
    alert.addAction(&edit);
    alert.setPreferredAction(Some(&edit));
    from.presentViewController_animated_completion(&alert, true, None);
}

impl SessionsController {
    /// Shows the rows of the new threads that wait in the outbox, and from now on hears what the deliverer is told.
    pub(super) fn take_outbox(&self) {
        let mtm = self.mtm();
        let weak = Weak::from(self);
        send::then(mtm, move |_, _| {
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
        for entry in send::of_workspace(self.mtm(), &self.ivars().workspace.id) {
            self.restore_row(&entry);
        }
        self.redraw();
    }

    /// The row of the new thread of `entry`, restored where the list has neither it nor the thread it opened, or of
    /// the prompt of `entry` to a tab closed elsewhere.
    fn restore_row(&self, entry: &Entry) -> Option<String> {
        let (_, agent) = place(entry)?;
        let id = &entry.command.id;
        let listed: Vec<Session> = self.ivars().listed.borrow().clone();
        if listed.iter().any(|session| session.command.as_deref() == Some(id)) {
            return None;
        }
        let failure = why_not(entry, now());
        if failure.is_some() {
            send::seen(self.mtm(), std::slice::from_ref(id));
        }
        let title = title(entry.text(), agent);
        let shown = (title.as_str(), agent);
        Some(self.ivars().pending.borrow_mut().restore(id, shown, failure, &listed))
    }

    /// Notes on the row of the new thread of command `id` what the deliverer heard of it.
    fn heard(&self, id: &str, outcome: &Outcome) {
        let row = self.ivars().pending.borrow().of_command(id);
        match outcome {
            Outcome::Delivered => {
                if let Some(row) = row {
                    self.opened(&row);
                    crate::link::refresh_macs();
                }
            }
            Outcome::Refused(why) => {
                let entry = send::get(self.mtm(), id).filter(|entry| self.is_mine(entry));
                let Some(row) = row.or_else(|| entry.as_ref().and_then(|entry| self.restore_row(entry))) else {
                    return;
                };
                send::seen(self.mtm(), &[id.to_owned()]);
                let why = (entry.as_ref().and_then(|entry| why_not(entry, now())))
                    .unwrap_or_else(|| tf("Abgelehnt: {}", &[why]));
                self.ivars().pending.borrow_mut().fail(&row, Some(why));
                self.redraw();
                self.offer_draft(&row);
            }
            _ => {}
        }
    }

    fn is_mine(&self, entry: &Entry) -> bool {
        place(entry).is_some_and(|(workspace, _)| *workspace == self.ivars().workspace.id)
    }

    /// A tap on row `row`, which failed: says why and offers what becomes of its prompt, where the outbox still holds
    /// it; a row that only waited too long goes, as its command may still open the thread.
    pub(super) fn tapped_failed(&self, row: &str) {
        let command = self.ivars().pending.borrow().command(row);
        let entry = command.and_then(|command| send::get(self.mtm(), &command));
        if let Some(why) = entry.as_ref().and_then(|entry| why_not(entry, now())) {
            self.ivars().pending.borrow_mut().fail(row, Some(why));
            return self.offer_draft(row);
        }
        self.not_opened(row);
    }

    /// Says why the thread of row `row` was not opened and offers to edit its prompt or discard it; one whose arrival is
    /// unclear goes again under its id instead, as the server opens one tab per command.
    fn offer_draft(&self, row: &str) {
        let Some((command, why)) = self.ivars().pending.borrow().failure(row) else {
            return;
        };
        let Some(entry) = send::get(self.mtm(), &command) else {
            return;
        };
        let mtm = self.mtm();
        let alert = UIAlertController::alertControllerWithTitle_message_preferredStyle(
            Some(&ns(match entry.command.action {
                Action::NewThread { .. } => t("Thread nicht geöffnet"),
                _ => t("Nicht gesendet"),
            })),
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
        let preferred = if entry.note == Some(Note::Unclear) && entry.hold(now()).is_none() {
            self.action(
                row,
                &entry,
                (t("Erneut senden"), UIAlertActionStyle::Default),
                Choice::Again,
            )
        } else {
            let discard = self.action(
                row,
                &entry,
                (t("Verwerfen"), UIAlertActionStyle::Destructive),
                Choice::Discard,
            );
            if place(&entry).is_some_and(|(_, agent)| agent.is_empty()) {
                discard
            } else {
                alert.addAction(&discard);
                self.action(
                    row,
                    &entry,
                    (t("Bearbeiten"), UIAlertActionStyle::Default),
                    Choice::Edit,
                )
            }
        };
        alert.addAction(&preferred);
        alert.setPreferredAction(Some(&preferred));
        self.presentViewController_animated_completion(&alert, true, None);
    }

    /// The alert's button titled `title` that does `choice` with the prompt of `entry` on row `row`.
    fn action(
        &self,
        row: &str,
        entry: &Entry,
        (title, style): (&str, UIAlertActionStyle),
        choice: Choice,
    ) -> objc2::rc::Retained<UIAlertAction> {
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
        if choice == Choice::Again {
            self.ivars().pending.borrow_mut().fail(row, None);
            self.redraw();
            send::again(mtm, id);
            return deliver::again(mtm, id);
        }
        if choice == Choice::Edit
            && let Some((workspace, agent)) = place(entry)
        {
            let takes = self.server_can(workspace, CAN_OPEN_WITH_IMAGES);
            let (images, replaces) = entry.for_new_thread(takes);
            let draft = Draft {
                text: entry.text().to_owned(),
                images,
                replaces: replaces.then(|| (id.clone(), row.to_owned())),
            };
            return crate::compose::ask_prompt(self, (workspace, agent, &agent_name(agent)), self.ivars().demo, draft);
        }
        crate::diag::note(id, "new thread dropped by the user");
        send::settle(std::slice::from_ref(id));
        self.not_opened(row);
    }
}

/// The workspace and agent of the new thread of `entry`, or of the thread its prompt went to before its tab was
/// closed elsewhere; the agent is empty where it is not known.
fn place(entry: &Entry) -> Option<(&str, &str)> {
    match &entry.command.action {
        Action::NewThread { workspace, agent, .. } => Some((workspace, agent)),
        Action::Prompt { .. } if matches!(entry.note, Some(Note::Closed(_))) => {
            Some((entry.workspace.as_deref()?, entry.agent.as_deref().unwrap_or_default()))
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    Again,
    Edit,
    Discard,
}
