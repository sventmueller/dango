//! What the panel shows while something runs or a merge waits: the progress row, the banner, and which buttons can be
//! pressed meanwhile.

use std::time::Instant;

use ide_git::{Operation, Progress};
use objc2_app_kit::{NSAccessibility, NSControlStateValueOn};
use splat_i18n::{t, tf};

use super::model::{State, Task};
use super::panel::{GitPanel, with_panel};
use super::ui::Ui;
use ide_ui_common::util::{main_soon, ns};

/// Hands git's progress to the panel `id`, as often as [`model::Throttle`] lets it.
pub(crate) fn sink(id: u64) -> impl FnMut(&Progress) {
    let mut throttle = model::Throttle::default();
    move |progress: &Progress| {
        if !throttle.due(&progress.phase, Instant::now()) {
            return;
        }
        let progress = progress.clone();
        main_soon(move || {
            with_panel(id, |panel| {
                if panel.read().busy.is_some()
                    && let Some(ui) = panel.ui()
                {
                    ui.show_progress(&progress);
                }
            });
        });
    }
}

impl GitPanel {
    /// Disables what may not start while something runs and shows the progress row for it.
    pub(crate) fn update_busy(&self) {
        if let Some(ui) = self.ui() {
            ui.show_busy(&self.read());
        }
        #[cfg(feature = "messages")]
        self.writer().update_controls(self);
    }
}

impl Ui {
    /// How far the branch is ahead of its upstream and behind it, while it is either.
    pub(crate) fn show_distance(&self, ahead_behind: Option<(u32, u32)>) {
        let distance = &self.distance;
        match ahead_behind.zip(model::distance(ahead_behind)) {
            Some(((ahead, behind), shown)) => {
                distance.setStringValue(&ns(&shown));
                let spoken = tf(
                    "{} Commits voraus, {} zurück",
                    &[&ahead.to_string(), &behind.to_string()],
                );
                ide_ui_common::util::set_label(distance, Some(&spoken));
                distance.setToolTip(Some(&ns(&spoken)));
                distance.setHidden(false);
            }
            None => distance.setHidden(true),
        }
    }

    /// Disables what may not start while something runs and shows the progress row for it.
    pub(crate) fn show_busy(&self, state: &State) {
        let busy = state.busy.as_ref().map(|b| (b.task, b.cancel.is_some()));
        let enabled = model::enabled(state);
        self.fetch.setEnabled(enabled.fetch);
        self.commit.setEnabled(enabled.commit);
        self.banner.resume.setEnabled(enabled.resume);
        self.banner.abort.setEnabled(enabled.abort);
        self.pull.setEnabled(enabled.remote);
        self.push.setEnabled(enabled.remote);
        self.branch.setEnabled(enabled.branch);
        self.progress_row.setHidden(busy.is_none());
        let Some((task, cancellable)) = busy else {
            // SAFETY: A nil sender is what AppKit's own callers pass.
            unsafe { self.progress.stopAnimation(None) };
            return;
        };
        self.cancel.setHidden(!cancellable);
        self.progress.setIndeterminate(true);
        // SAFETY: A nil sender is what AppKit's own callers pass.
        unsafe { self.progress.startAnimation(None) };
        let text = match task {
            Task::Commit => t("Commit läuft …"),
            #[cfg(feature = "secrets")]
            Task::Scan => t("Suche nach Secrets …"),
            Task::Fetch => t("Fetch läuft …"),
            Task::Pull => t("Pull läuft …"),
            Task::Push => t("Push läuft …"),
            Task::Switch => t("Branch wird gewechselt …"),
            Task::Continue => t("Wird fortgesetzt …"),
            Task::Abort => t("Wird abgebrochen …"),
            Task::Stash => t("Stash läuft …"),
            Task::Worktree => t("Worktree wird angelegt …"),
            #[cfg(feature = "worktrees")]
            Task::TakeOver => t("Worktree wird übernommen …"),
            #[cfg(feature = "messages")]
            Task::Message => state.busy.as_ref().map_or("", |busy| busy.note.as_str()),
        };
        self.progress_label.setStringValue(&ns(text));
        ide_ui_common::util::set_label(&self.progress_label, Some(text));
    }

    /// Shows how far git got with what runs.
    fn show_progress(&self, progress: &Progress) {
        match progress.percent {
            Some(percent) => {
                self.progress.setIndeterminate(false);
                self.progress.setDoubleValue(f64::from(percent));
            }
            None => self.progress.setIndeterminate(true),
        }
        let text = model::progress_text(&progress.phase, progress.percent);
        self.progress_label.setStringValue(&ns(&text));
    }

    /// Shows the banner while a merge, rebase or stash apply waits, saying how many conflicts are left.
    pub(crate) fn show_banner(&self, state: &State) {
        let banner = &self.banner;
        let (operation, stash, open) = (state.operation, state.stash_apply.as_ref(), state.model.conflicts.len());
        let left = match open {
            1 => t("1 Konflikt ist noch offen.").to_string(),
            n => tf("{} Konflikte sind noch offen.", &[&n.to_string()]),
        };
        if let Some(stash) = stash {
            let mut detail = match open {
                0 => t("Alle Konflikte gelöst. Fertig schließt das Anwenden ab.").to_string(),
                _ => left,
            };
            if stash.pop {
                detail.push(' ');
                detail.push_str(t("Der Stash bleibt erhalten, weil sein Anwenden Konflikte hatte."));
            }
            banner.title.setStringValue(&ns(t("Stash-Konflikt")));
            banner.resume.setTitle(&ns(t("Fertig")));
            banner.abort.setTitle(&ns(t("Abbrechen …")));
            banner.detail.setStringValue(&ns(&detail));
            banner
                .detail
                .setPreferredMaxLayoutWidth(self.text_width(super::ui::BANNER_INSET));
            banner.view.setHidden(false);
            self.show_busy(state);
            return;
        }
        let Some(operation) = operation else {
            banner.view.setHidden(true);
            return;
        };
        banner.title.setStringValue(&ns(running(operation)));
        banner.resume.setTitle(&ns(t("Fortsetzen")));
        banner.abort.setTitle(&ns(t("Vorgang abbrechen …")));
        let detail = match open {
            0 => t("Alle Konflikte gelöst. Fortsetzen schließt den Vorgang ab.").to_string(),
            _ => left,
        };
        banner.detail.setStringValue(&ns(&detail));
        banner
            .detail
            .setPreferredMaxLayoutWidth(self.text_width(super::ui::BANNER_INSET));
        banner.view.setHidden(false);
        self.show_busy(state);
    }

    /// The placeholder shows while the message is empty and says what an empty message does when amending.
    pub(crate) fn show_placeholder(&self) {
        let amend = self.amend.state() == NSControlStateValueOn;
        let text = if amend {
            t("Nachricht (leer: bisherige behalten)")
        } else {
            t("Nachricht (⌘↩ zum Committen)")
        };
        self.placeholder.setStringValue(&ns(text));
        self.placeholder.setHidden(!self.message.text().is_empty());
        self.message.setAccessibilityPlaceholderValue(Some(&ns(text)));
    }
}

// Whole sentences per operation: languages inflect an operation's name differently in each sentence and differently
// from the button that starts it.

/// What the banner says while `operation` waits.
fn running(operation: Operation) -> &'static str {
    match operation {
        Operation::Merge => t("Zusammenführung läuft"),
        Operation::Rebase => t("Rebase läuft"),
        Operation::CherryPick => t("Cherry-Pick läuft"),
        Operation::Revert => t("Revert läuft"),
    }
}

/// The question before `operation` is abandoned.
pub(crate) fn abort_question(operation: Operation) -> &'static str {
    match operation {
        Operation::Merge => t("Zusammenführung abbrechen?"),
        Operation::Rebase => t("Rebase abbrechen?"),
        Operation::CherryPick => t("Cherry-Pick abbrechen?"),
        Operation::Revert => t("Revert abbrechen?"),
    }
}

mod model;
pub(crate) use model::{BranchMenu, branch_menu};
