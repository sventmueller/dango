//! The commit message and committing it: the message is kept, with its own undo, while the panel's views are let go,
//! and a commit may be followed by a push, or by a pull and then a push.

use ide_git::CommitOptions;
use objc2_app_kit::NSControlStateValueOn;
use splat_i18n::t;

use super::host::with_panel;
use super::model::Task;
use super::panel::GitPanel;
use super::parts::Composer;
use super::text::Problem;
use super::work;
use model::Refusal;

impl Composer {
    /// Takes the refusal of a commit off the panel once its reason is gone.
    pub(crate) fn recheck(&self, panel: &GitPanel) {
        let (shown, staged) = {
            let state = panel.read();
            let shown = [Refusal::NoMessage, Refusal::NothingStaged]
                .into_iter()
                .find(|refusal| state.notice.says(refused(*refusal)));
            (shown, !state.model.staged.is_empty())
        };
        let (Some(shown), Some(ui)) = (shown, panel.ui()) else {
            return;
        };
        let amend = ui.amend.state() == NSControlStateValueOn;
        if model::refusal(&ui.message_text(), amend, staged) != Some(shown) {
            panel.set_problem(None);
        }
    }

    /// Commits what is staged, then pushes for `Task::Push`, or pulls and pushes for `Task::Pull`.
    pub(crate) fn commit(&self, panel: &GitPanel, after: Option<Task>) {
        let Some(ui) = panel.ui() else { return };
        let message = ui.message_text();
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
