//! The check for secrets before a commit or a push: it goes on when nothing turned up, or the user says so.

use ide_git::SecretScan;
use splat_i18n::{t, tf};

use super::host::with_panel;
use super::model::Task;
use super::panel::GitPanel;
use super::{sheets, work};

/// What waits for the check.
enum Next {
    Commit { message: String, amend: bool },
    Push,
}

/// Commits with `message` once what is staged was checked; whether the check started.
pub(crate) fn before_commit(panel: &GitPanel, message: String, amend: bool) -> bool {
    let Some(repo) = panel.repo() else { return false };
    if !panel.begin(Task::Scan, None) {
        return false;
    }
    let id = panel.id();
    work::long(
        move || repo.scan_staged(),
        move |scan| with_panel(id, |panel| after_scan(panel, scan, Next::Commit { message, amend })),
    );
    true
}

/// Pushes once the commits it would send were checked.
pub(crate) fn before_push(panel: &GitPanel) {
    let Some(repo) = panel.repo() else { return };
    if !panel.begin(Task::Scan, None) {
        return;
    }
    let id = panel.id();
    work::long(
        move || repo.scan_unpushed(),
        move |scan| with_panel(id, |panel| after_scan(panel, scan, Next::Push)),
    );
}

/// Goes on with `next`, asking first when the check found something or failed.
fn after_scan(panel: &GitPanel, scan: Option<ide_git::Result<SecretScan>>, next: Next) {
    let action = match next {
        Next::Push => t("Trotzdem pushen"),
        Next::Commit { .. } => t("Trotzdem committen"),
    };
    let id = panel.id();
    let go_on = move |agreed: bool| {
        with_panel(id, |panel| {
            panel.end();
            if !agreed {
                return panel.composer().forget_after();
            }
            match next {
                Next::Commit { message, amend } => panel.composer().commit_now(panel, message, amend),
                Next::Push => panel.remote().push(panel),
            }
        });
    };
    let Some(window) = panel.controller().and_then(|c| c.window()) else {
        panel.end();
        return;
    };
    match scan {
        Some(Ok(SecretScan::NotInstalled | SecretScan::Clean)) => go_on(true),
        Some(Ok(SecretScan::Found(findings))) => sheets::secrets(&window, &findings, action, go_on),
        Some(Err(error)) => {
            let problem = super::text::problem(&error);
            let detail = problem.output.unwrap_or_default();
            let text = tf("Die Secrets-Prüfung ist fehlgeschlagen: {}", &[&problem.message]);
            sheets::confirm(&window, &text, &detail, action, move || go_on(true));
            panel.end();
        }
        None => go_on(false),
    }
}
