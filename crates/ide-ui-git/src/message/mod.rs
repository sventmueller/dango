//! The commit message a model writes (E88) under the rules for generative AI (E101): the request is built once and
//! checked by gitleaks, and only that checked text goes out, after the user allowed the provider once; the message
//! appears as it streams, stays editable, is one step to undo, and says that AI wrote it until the user changes it.
//! What went out can be read again; nothing goes out when the check finds something, fails or cannot run.

pub mod source;

pub use ide_writer::secrets::INSTALL_GITLEAKS;

/// The small model `claude` knows by this alias.
pub const CLAUDE_MODEL: &str = "haiku";

use ide_core::explain::Explained;
use ide_git::{CheckedRequest, RequestScan};
use ide_writer::{Answer, Failure, Source};
use objc2::runtime::Sel;
use objc2::sel;
use objc2_app_kit::NSAccessibility;
use objc2_foundation::NSRange;
use splat_i18n::{t, tf};

use self::source::{PURPOSE, Providers};
use super::draft::{self, Ending};
use super::model::{Phase, Task};
use super::panel::GitPanel;
use super::parts::Writer;
use super::text::Problem;
use super::{sheets, work};
use ide_ui_common::util::{OnDrop, main_soon, ns};

/// Why the button cannot ask a model now, if it cannot.
fn unavailable(panel: &GitPanel) -> Option<String> {
    let state = panel.read();
    if state.phase != Phase::Ready {
        return Some(t("Git ist noch nicht bereit.").to_string());
    }
    if state.model.staged.is_empty() && state.model.changes.is_empty() {
        return Some(t("Es gibt keine Änderungen, aus denen eine Nachricht entstehen könnte.").to_string());
    }
    drop(state);
    PURPOSE.unavailable(&Providers).map(String::from)
}

/// Says `note` in the progress row while the model writes.
fn show_step(panel: &GitPanel, note: String) {
    if let Some(busy) = panel.state().busy.as_mut() {
        busy.note = note;
    }
    panel.update_busy();
}

impl Writer {
    /// Asks the model for the commit message, after asking the user once for a provider outside the Mac.
    pub(crate) fn generate(&self, panel: &GitPanel) {
        if let Some(why) = unavailable(panel) {
            panel.set_problem(Some(Problem::plain(why)));
            return;
        }
        let source = match PURPOSE.source(&Providers) {
            Ok(source) => source,
            Err(why) => return panel.set_problem(Some(Problem::plain(why))),
        };
        match source.consent_id() {
            Some(consent) if !PURPOSE.consented(&consent) => {
                let Some(window) = panel.controller().and_then(|c| c.window()) else {
                    return;
                };
                let handle = panel.handle();
                let name = source.name();
                sheets::consent(&window, &name, move || {
                    if ide_ui_common::unsaved::kept("saving the consent for commit messages", PURPOSE.consent(&consent))
                    {
                        handle.with(|panel| panel.writer().start(panel, source));
                    }
                });
            }
            _ => self.start(panel, source),
        }
    }

    fn start(&self, panel: &GitPanel, source: Source) {
        let (Some(repo), Some(app)) = (panel.repo(), panel.app()) else {
            return;
        };
        if !panel.begin(Task::Message, Some(ide_git::Cancel::new())) {
            return;
        }
        let run = app.shared.message_runs.next();
        let files = {
            let state = panel.read();
            if state.model.staged.is_empty() {
                state.model.changes.len()
            } else {
                state.model.staged.len()
            }
        };
        let Some(ui) = panel.ui() else {
            return panel.end();
        };
        self.draft.borrow_mut().begin(run, ui.message_text());
        lock(panel, true);
        show_step(
            panel,
            match files {
                1 => t("Prüft 1 geänderte Datei auf Secrets …").to_string(),
                n => tf("Prüft {} geänderte Dateien auf Secrets …", &[&n.to_string()]),
            },
        );
        let handle = panel.handle();
        work::long(
            move || {
                let request = repo.message_request()?;
                repo.scan_request(request)
            },
            move |scan| handle.with(|panel| panel.writer().checked(panel, run, source, scan)),
        );
    }

    fn checked(&self, panel: &GitPanel, run: u64, source: Source, scan: Option<ide_git::Result<RequestScan>>) {
        let Some(cancel) = self.draft.borrow().cancel_of(run) else {
            return;
        };
        if cancel.is_cancelled() {
            return self.done(panel, run, Err(Failure::Cancelled));
        }
        let checked = draft::checked(scan).and_then(|checked| match PURPOSE.withdrawn(&source) {
            Some(why) => Err(Explained(why)),
            None => Ok(checked),
        });
        match checked {
            Ok(checked) => self.send(panel, run, source, checked, cancel),
            Err(Explained(why)) => {
                self.draft.borrow_mut().block(why.clone());
                self.done(panel, run, Err(Failure::Failed(why)));
            }
        }
    }

    fn send(&self, panel: &GitPanel, run: u64, source: Source, checked: CheckedRequest, cancel: ide_agent::Cancel) {
        self.draft.borrow_mut().send(checked.text().to_string(), source.name());
        show_step(
            panel,
            match checked.files() {
                1 => t("Fasst 1 geänderte Datei zusammen …").to_string(),
                n => tf("Fasst {} geänderte Dateien zusammen …", &[&n.to_string()]),
            },
        );
        self.show_text(panel, "");
        let handle = panel.handle();
        let spawned = ide_ui_common::util::spawn("commit-message", move || {
            let mut forward = |piece: &str| {
                let (handle, piece) = (handle.clone(), piece.to_string());
                main_soon(move || handle.with(|panel| panel.writer().piece(panel, run, &piece)));
            };
            let result = source.send(&PURPOSE, &Providers, checked.text(), &cancel, &mut forward);
            main_soon(move || handle.with(|panel| panel.writer().done(panel, run, result)));
        });
        if let Err(error) = spawned {
            self.done(panel, run, Err(Failure::Failed(error.to_string())));
        }
    }

    fn piece(&self, panel: &GitPanel, run: u64, piece: &str) {
        let text = self.draft.borrow_mut().piece(run, piece);
        if let Some(text) = text {
            self.show_text(panel, &text);
        }
    }

    fn done(&self, panel: &GitPanel, run: u64, result: Result<Answer, Failure>) {
        let ending = self.draft.borrow_mut().finish(run, result);
        let Some(ending) = ending else { return };
        lock(panel, false);
        panel.end();
        if panel.ui().is_none() {
            panel.composer().keep_text(match &ending {
                Ending::Written { text, .. } => text,
                Ending::Back { before, .. } => before,
            });
        }
        match ending {
            Ending::Written { before, text } => {
                self.put_text(panel, &before, &text);
                self.draft.borrow_mut().note_written(text);
            }
            Ending::Back { before, problem } => {
                self.show_text(panel, &before);
                if let Some(problem) = problem {
                    panel.set_problem(Some(Problem::plain(problem)));
                }
            }
        }
        if let Some(ui) = panel.ui() {
            ui.show_placeholder();
        }
        self.update_controls(panel);
    }

    /// The views were built anew: the message stays locked while the model writes it.
    pub(crate) fn views_built(&self, panel: &GitPanel) {
        if self.draft.borrow().is_running() {
            lock(panel, true);
        }
    }

    /// Whether the command `action` of the commit message can run now; `None` for another command. `ready` says that
    /// nothing else runs.
    pub(crate) fn can(&self, panel: &GitPanel, action: Sel, ready: bool) -> Option<bool> {
        if action == sel!(ideGitMessage:) {
            Some(ready && unavailable(panel).is_none())
        } else if action == sel!(ideGitShowSent:) {
            Some(self.draft.borrow().sent().is_some())
        } else {
            None
        }
    }

    pub(crate) fn cancel(&self) {
        self.draft.borrow().cancel();
    }

    #[cfg(feature = "selftest")]
    pub(crate) fn is_running(&self) -> bool {
        self.draft.borrow().is_running()
    }

    /// The checked request that went out last, and to whom.
    pub(crate) fn sent(&self) -> Option<(String, String)> {
        self.draft.borrow().sent().cloned()
    }

    /// The text changed: a change of the user's ends the note that AI wrote it.
    pub(crate) fn edited(&self, panel: &GitPanel) {
        let ended = self.draft.borrow_mut().edited();
        if ended {
            self.update_controls(panel);
        }
    }

    /// Takes the last change of the message back, a message the model wrote as a whole.
    pub(crate) fn undo(&self, panel: &GitPanel) {
        let undo = panel.composer().undo();
        if undo.canUndo() {
            undo.undo();
            // Undone from the link, the text view reports no change of its text, which ⌘Z in the field does.
            if let Some(ui) = panel.ui() {
                ui.show_placeholder();
            }
            self.edited(panel);
        }
    }

    /// Shows the text that went out, exactly as gitleaks checked it.
    pub(crate) fn show_sent(&self, panel: &GitPanel) {
        let Some((text, to)) = self.sent() else { return };
        let Some(window) = panel.controller().and_then(|c| c.window()) else {
            return;
        };
        sheets::output(
            &window,
            &tf("Dieser Text ging an {}, so wie gitleaks ihn geprüft hat.", &[&to]),
            &text,
        );
    }

    /// The button, its tooltip and the note under the message, as the draft is.
    pub(crate) fn update_controls(&self, panel: &GitPanel) {
        let Some(ui) = panel.ui() else { return };
        let (running, written, sent, blocked) = {
            let draft = self.draft.borrow();
            (
                draft.is_running(),
                draft.is_written(),
                draft.sent().is_some(),
                draft.blocked().cloned(),
            )
        };
        let busy = panel.read().busy.is_some();
        let unavailable = unavailable(panel);
        ui.ai.setEnabled(!busy && !running && unavailable.is_none());
        let tip = unavailable
            .or(blocked)
            .unwrap_or_else(|| t("Commit-Nachricht erzeugen").to_string());
        ui.ai.setToolTip(Some(&ns(&tip)));
        ide_ui_common::util::set_label(&ui.ai, Some(t("Commit-Nachricht erzeugen")));
        ui.ai.setAccessibilityHelp(Some(&ns(&tip)));
        ui.ai_box.written.setHidden(!written);
        ui.ai_box.sent.setHidden(!sent);
        ui.ai_box.view.setHidden(!written && !sent);
    }

    /// Puts `text` into the message without an undo step, as the model's answer streams in.
    fn show_text(&self, panel: &GitPanel, text: &str) {
        let applying = self.applying();
        let undo = panel.composer().undo();
        undo.disableUndoRegistration();
        let registering = OnDrop::new(|| undo.enableUndoRegistration());
        let ui = panel.ui();
        if let Some(ui) = &ui {
            ui.message.setString(&ns(text));
        }
        drop(registering);
        drop(applying);
        if let Some(ui) = &ui {
            ui.show_placeholder();
        }
    }

    /// Replaces `before` with `text` as one step that undo takes back.
    fn put_text(&self, panel: &GitPanel, before: &str, text: &str) {
        self.show_text(panel, before);
        let _applying = self.applying();
        let Some(ui) = panel.ui() else { return };
        let view = &ui.message;
        let range = NSRange::new(0, view.string().length());
        let replacement = ns(text);
        view.breakUndoCoalescing();
        if view.shouldChangeTextInRange_replacementString(range, Some(&replacement)) {
            view.replaceCharactersInRange_withString(range, &replacement);
            view.didChangeText();
        }
        view.breakUndoCoalescing();
        panel.composer().undo().setActionName(&ns(t("Commit-Nachricht von AI")));
    }

    /// Marks the message's changes as the panel's own, not the user's, until the guard drops.
    fn applying(&self) -> OnDrop<impl FnOnce() + '_> {
        self.draft.borrow_mut().applying = true;
        OnDrop::new(|| self.draft.borrow_mut().applying = false)
    }
}

/// Keeps the user from typing into the message while it waits for a model, as what the field held before comes back
/// after a failure.
fn lock(panel: &GitPanel, on: bool) {
    let Some(ui) = panel.ui() else { return };
    let view = &ui.message;
    let ours: &objc2_app_kit::NSResponder = view;
    if on
        && let Some(window) = view.window()
        && window.firstResponder().is_some_and(|r| std::ptr::eq(&*r, ours))
    {
        window.makeFirstResponder(None);
    }
    view.setEditable(!on);
    view.setSelectable(!on);
}
