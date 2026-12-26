//! The copy of a remote workspace's files as the user meets it (E207, E210): made with the workspace's connection, and
//! what its rounds report shown in the workspace's window, or handed to the app where the copy changed.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use ide_core::main_soon;
use ide_mirror::{Hold, Identity, Mirror, Report};
use ide_remote::{Connection, Target};
use ide_ui_common::alert::{Alert, Role};
use objc2::MainThreadOnly;
use splat_i18n::{t, tf};

use crate::host::{events_host, remotes_host, windows_host};
use crate::workspace::Remote;

/// How many names an alert lists.
const NAMES_SHOWN: usize = 12;

/// The copy in `base` of the files of `target`'s folder there, through `connection`; its reports reach the workspace
/// whose questions come with `token`.
pub(crate) fn mirror(base: &Path, target: &Target, connection: &Arc<Connection>, token: &str) -> Mirror {
    let agent = connection.clone();
    let transport = Arc::new(ide_mirror::ssh::Ssh::with_agent(connection.forward(), move || {
        agent.agent_shell()
    }));
    let token = token.to_string();
    Mirror::new(base.to_path_buf(), target.folder.clone(), transport, move |report| {
        let token = token.clone();
        main_soon(move || reported(&token, report));
    })
}

/// Shows what a round of the copy of the workspace with `token` reported.
fn reported(token: &str, report: Report) {
    let Some(remote) = remotes_host().by_token(token) else {
        return;
    };
    let account = remote.target().account();
    match report {
        Report::Synced { files, rescan } => events_host().copy_changed(&remote, &files, rescan),
        Report::Held(Hold::Empty) => tell(
            &remote,
            &tf("Die Kopie von {} hält an", &[&account]),
            t("Der Ordner dort meldet keine Dateien; die Kopie bleibt, wie sie ist."),
        ),
        Report::Held(Hold::Beyond(count)) => tell(
            &remote,
            &tf("Die Kopie von {} hält an", &[&account]),
            &tf(
                "Der Ordner dort hat {} Dateien; die Kopie nimmt nur die ersten 100 000 auf.",
                &[&count.to_string()],
            ),
        ),
        Report::Held(Hold::Locked) => tell(
            &remote,
            &tf("Die Kopie von {} hält an", &[&account]),
            t(
                "Die Datei .git/index.lock dort sperrt das Repository. Läuft auf dem Server kein Git mehr, lösche sie dort; bis dahin kann die Kopie veraltet sein.",
            ),
        ),
        Report::Held(Hold::Deletions(count)) => ask_deletions(&remote, &account, count),
        Report::Collisions(names) => tell(
            &remote,
            t("Dateinamen, die dieser Mac nicht unterscheidet"),
            &tf(
                "Diese Dateien unterscheiden sich nur in Groß- und Kleinschreibung oder in der Unicode-Form und fehlen deshalb in der Kopie: {}",
                &[&shortened(&names)],
            ),
        ),
        Report::IdentityChanged { was, now } => ask_identity(&remote, &account, &was, now),
        Report::RunsThere(_) => events_host().runs_there_changed(&remote),
        Report::Failed(reason) => ide_core::diag::report("a remote workspace's copy", reason),
    }
}

/// The first of `names`, and how many more there are.
fn shortened(names: &[String]) -> String {
    let mut shown = names.iter().take(NAMES_SHOWN).cloned().collect::<Vec<_>>().join(", ");
    if names.len() > NAMES_SHOWN {
        shown.push_str(&format!(", … (+{})", names.len() - NAMES_SHOWN));
    }
    shown
}

/// Tells `message` with `detail` in the window of `remote`'s workspace.
fn tell(remote: &Rc<Remote>, message: &str, detail: &str) {
    let Some(window) = windows_host().window_of(&remote.base) else {
        return;
    };
    Alert::new(window.mtm(), message)
        .informative(detail)
        .button(t("OK"), Role::Plain)
        .sheet(&window, |_| {});
}

/// Asks whether the `count` files gone there go from the copy too (E210).
fn ask_deletions(remote: &Rc<Remote>, account: &str, count: usize) {
    let Some(window) = windows_host().window_of(&remote.base) else {
        return;
    };
    let mirror = remote.mirror();
    Alert::new(window.mtm(), &tf("Die Kopie von {} hält an", &[account]))
        .warning()
        .informative(&tf(
            "Dort fehlen {} Dateien; die Kopie löscht sie erst, wenn du es bestätigst.",
            &[&count.to_string()],
        ))
        .button(t("Löschen"), Role::Plain)
        .button(t("Abbrechen"), Role::CancelOnEscape)
        .sheet(&window, move |response| {
            if ide_ui_common::alert::first(response) {
                mirror.allow_deletions();
            }
        });
}

/// Asks whether the workspace of `remote` may run programs on its server, Git first (E209); a yes holds for the
/// server and folder the connection reaches now.
pub(crate) fn ask_run_there(remote: &Rc<Remote>) {
    let Some(window) = windows_host().window_of(&remote.base) else {
        return;
    };
    let (mirror, weak) = (remote.mirror(), Rc::downgrade(remote));
    Alert::new(window.mtm(), t("Auf dem Server ausführen?"))
        .informative(t(
            "Git, Tests, Prettier, Container und der Debugger laufen dann auf dem Server, mit der Konfiguration, den Hooks und den Skripten des Projekts dort. Erlaube das nur für einen Server und Ordner, denen du vertraust; ein anderer fragt erneut.",
        ))
        .button(t("Auf dem Server ausführen"), Role::Plain)
        .button(t("Abbrechen"), Role::CancelOnEscape)
        .sheet(&window, move |response| {
            if ide_ui_common::alert::first(response) {
                mirror.allow_running();
                if let Some(remote) = weak.upgrade() {
                    events_host().running_allowed(&remote);
                }
            }
        });
}

/// Asks whether the copy follows the server or folder the connection reaches now (E209).
fn ask_identity(remote: &Rc<Remote>, account: &str, was: &Identity, now: Identity) {
    let Some(window) = windows_host().window_of(&remote.base) else {
        return;
    };
    let mirror = remote.mirror();
    Alert::new(
        window.mtm(),
        &tf("{} ist ein anderer Rechner oder Ordner als zuvor", &[account]),
    )
    .warning()
    .informative(&tf(
        "Vorher {}, jetzt {}. Die Kopie wird verworfen und neu angelegt.",
        &[&was.to_string(), &now.to_string()],
    ))
    .button(t("Neu kopieren"), Role::Plain)
    .button(t("Abbrechen"), Role::CancelOnEscape)
    .sheet(&window, move |response| {
        if ide_ui_common::alert::first(response) {
            mirror.accept_identity(&now);
        } else {
            mirror.decline_identity();
        }
    });
}

#[cfg(test)]
mod tests {
    use ide_mirror::{Hold, Identity, Report};

    use super::{ask_run_there, reported, shortened};
    use crate::testing::{Bench, calls};

    #[test]
    fn a_long_list_of_names_is_cut_with_its_count() {
        let names: Vec<String> = (0..15).map(|n| format!("f{n}")).collect();
        let shown = shortened(&names);
        assert!(shown.starts_with("f0, f1"));
        assert!(shown.ends_with(", … (+3)"), "{shown}");
        assert_eq!(shortened(&names[..2]), "f0, f1");
    }

    /// A copy that changed reaches the app, as does whether programs may run there; what the user is asked waits for
    /// the workspace's window, which this one has none of, and a report for a workspace that is gone goes nowhere.
    #[test]
    fn a_rounds_report_reaches_the_app_or_the_workspaces_window() {
        let bench = Bench::new("copy-reports", "box", "app");
        let token = bench.token();
        let file = bench.remote.base.join("a.txt");
        reported(
            &token,
            Report::Synced {
                files: vec![file.clone()],
                rescan: true,
            },
        );
        reported(&token, Report::RunsThere(true));
        let identity = |host: &str| Identity {
            host: host.to_string(),
            folder: "/srv/app".to_string(),
        };
        for report in [
            Report::Held(Hold::Empty),
            Report::Held(Hold::Beyond(200_000)),
            Report::Held(Hold::Deletions(3)),
            Report::Held(Hold::Locked),
            Report::Collisions(vec!["A.txt".to_string(), "a.txt".to_string()]),
            Report::IdentityChanged {
                was: identity("me@old:22"),
                now: identity("me@new:22"),
            },
            Report::Failed("the listing there ended with 1".to_string()),
        ] {
            reported(&token, report);
        }
        reported("gone", Report::RunsThere(false));
        ask_run_there(&bench.remote);
        assert_eq!(
            calls(),
            [
                format!("copy changed {:?} true", [file]),
                "runs there changed box".to_string()
            ]
        );
    }
}
