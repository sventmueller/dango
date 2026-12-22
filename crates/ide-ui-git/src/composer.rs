//! The commit message and committing it: the message is kept, with its own undo, while the panel's views are let go,
//! and a commit may be followed by a push, or by a pull and then a push.

use std::cell::{Cell, RefCell};

use ide_git::CommitOptions;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSControlStateValueOff, NSControlStateValueOn};
use objc2_foundation::NSUndoManager;
use splat_i18n::t;

use super::model::Task;
use super::panel::{GitPanel, with_panel};
use super::text::Problem;
use super::ui::Ui;
use super::work;
use ide_ui_common::util::ns;
use model::Refusal;

pub(crate) struct Composer {
    /// The commit message's own undo, apart from the window's, so its steps stay with the message.
    undo: Retained<NSUndoManager>,
    /// The commit message and whether it amends, kept while the views are let go.
    kept: RefCell<(String, bool)>,
    /// What follows the commit that runs: a push, or a pull and then a push.
    after: Cell<Option<Task>>,
}

impl Composer {
    pub(crate) fn new(mtm: MainThreadMarker) -> Composer {
        Composer {
            undo: NSUndoManager::new(mtm),
            kept: RefCell::new((String::new(), false)),
            after: Cell::new(None),
        }
    }

    /// The undo of the message's text view.
    pub(crate) fn undo(&self) -> Retained<NSUndoManager> {
        self.undo.clone()
    }

    /// Puts the message kept while the views were let go into the views built anew.
    pub(crate) fn restore(&self, ui: &Ui) {
        let (message, amend) = self.kept.take();
        ui.message.setString(&ns(&message));
        ui.amend.setState(if amend {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
    }

    /// Keeps the message of the views that go.
    pub(crate) fn keep(&self, ui: &Ui) {
        let amend = ui.amend.state() == NSControlStateValueOn;
        *self.kept.borrow_mut() = (ui.message.string().to_string(), amend);
        // Its steps would act on the text view that goes.
        self.undo.removeAllActions();
    }

    /// Empties the commit message and its amend switch, as after a commit.
    pub(crate) fn clear(&self, ui: Option<&Ui>) {
        match ui {
            Some(ui) => {
                ui.message.setString(&ns(""));
                ui.amend.setState(NSControlStateValueOff);
                ui.show_placeholder();
            }
            None => *self.kept.borrow_mut() = (String::new(), false),
        }
    }

    /// Takes the refusal of a commit off the panel once its reason is gone.
    pub(crate) fn recheck(&self, panel: &GitPanel) {
        let (shown, staged) = {
            let state = panel.read();
            let shown = [Refusal::NoMessage, Refusal::NothingStaged]
                .into_iter()
                .find(|refusal| (state.problem.as_ref()).is_some_and(|problem| problem.message == refused(*refusal)));
            (shown, !state.model.staged.is_empty())
        };
        let (Some(shown), Some(ui)) = (shown, panel.ui()) else {
            return;
        };
        let amend = ui.amend.state() == NSControlStateValueOn;
        if model::refusal(&ui.message.text(), amend, staged) != Some(shown) {
            panel.set_problem(None);
        }
    }

    /// Commits what is staged, then pushes for `Task::Push`, or pulls and pushes for `Task::Pull`.
    pub(crate) fn commit(&self, panel: &GitPanel, after: Option<Task>) {
        let Some(ui) = panel.ui() else { return };
        let message = ui.message.text();
        let amend = ui.amend.state() == NSControlStateValueOn;
        let staged = !panel.read().model.staged.is_empty();
        if let Some(refusal) = model::refusal(&message, amend, staged) {
            panel.set_problem(Some(Problem::plain(refused(refusal))));
            return;
        }
        self.after.set(after);
        #[cfg(feature = "secrets")]
        if !super::secrets::before_commit(panel, message, amend) {
            self.forget_after();
        }
        #[cfg(not(feature = "secrets"))]
        self.commit_now(panel, message, amend);
    }

    /// Nothing follows the commit, which does not happen.
    #[cfg(feature = "secrets")]
    pub(crate) fn forget_after(&self) {
        self.after.set(None);
    }

    pub(crate) fn commit_now(&self, panel: &GitPanel, message: String, amend: bool) {
        let Some(repo) = panel.repo() else { return };
        if !panel.begin(Task::Commit, None) {
            self.after.set(None);
            return;
        }
        let id = panel.id();
        work::long(
            move || repo.commit(&message, CommitOptions { amend, signoff: false }),
            move |result| with_panel(id, |panel| panel.composer().committed(panel, result)),
        );
    }

    fn committed(&self, panel: &GitPanel, result: Option<ide_git::Result<ide_git::CommitId>>) {
        panel.end();
        let after = self.after.take();
        match result {
            Some(Ok(_)) => {
                self.clear(panel.ui().as_deref());
                if let Some(task) = after {
                    panel.remote().after_commit(panel, task);
                    return;
                }
            }
            Some(Err(error)) => panel.report(&error),
            None => panel.set_problem(Some(Problem::plain(t("Git ist unerwartet abgebrochen.")))),
        }
        panel.start_refresh();
    }
}

mod model;
/// What the panel says to a commit refused for `refusal`.
fn refused(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::NoMessage => t("Die Commit-Nachricht fehlt."),
        Refusal::NothingStaged => t("Nichts vorgemerkt. Merke zuerst Änderungen vor (+)."),
    }
}
