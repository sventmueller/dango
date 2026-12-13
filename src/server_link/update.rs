//! A server that runs an older build than this app's bundle, as after an update (R120): it restarts at once while
//! nothing runs in it; otherwise the user chooses between now and once the work is done, which the app then waits for.

use std::time::Duration;

use ide_ui_common::alert::{self, Alert, Role};
use ide_wire::{Call, Reply, Status};
use objc2::MainThreadMarker;
use splat_i18n::{t, tf};

use crate::context::AppContext;
use crate::leitstand::Back;

/// How often the app asks whether the work the user waits for is done.
const POLL: Duration = Duration::from_secs(30);

/// Whether a server running another build restarts without asking: a debug build replaces it always, as rebuilds
/// leave it running; a release build only while nothing runs in it.
pub(super) fn restarts_at_once(status: &Status) -> bool {
    cfg!(debug_assertions) || status.running.as_ref().is_some_and(Vec::is_empty)
}

/// The text of the question for a server whose running work is `running`, `None` from a server too old to say.
fn informative(running: Option<&[String]>) -> String {
    let lead = t("Das Update ist installiert, der Server läuft aber noch mit der alten Version.");
    match running {
        Some(names) => format!(
            "{lead} {}",
            tf(
                "Ein Neustart beendet, was gerade in ihm läuft: {}.",
                &[names.join(", ").as_str()]
            )
        ),
        None => format!(
            "{lead} {}",
            t("Laufende Terminals, Agenten und Aufträge enden mit ihm.")
        ),
    }
}

/// Asks once whether the outdated server restarts now or once its work is done; a server too old to name its work
/// has only now or later, which the next launch asks again.
pub(super) fn ask(cx: &AppContext, status: &Status) {
    if std::env::var_os(ide_server::HOME_VAR).is_some() || cx.server().restart_due.replace(true) {
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let running = status.running.clone();
    let alert = Alert::new(mtm, &tf("{} Server neu starten?", &[ide_product::NAME]))
        .informative(&informative(running.as_deref()))
        .button(
            if running.is_some() {
                t("Wenn fertig")
            } else {
                t("Später")
            },
            Role::Plain,
        )
        .button(t("Jetzt neu starten"), Role::Destructive);
    let back = cx.back();
    let answered = move |response| {
        back.with(|cx| {
            if !alert::first(response) {
                cx.server().restart_due.set(false);
                super::restart(cx);
            } else if running.is_some() {
                wait_until_idle(cx.back());
            }
        });
    };
    match crate::window::frontmost_in(cx, mtm).and_then(|front| front.window()) {
        Some(window) => alert.sheet(&window, answered),
        None => answered(alert.run_modal()),
    }
}

/// Restarts the server once nothing runs in it, as long as the app still waits for that.
fn wait_until_idle(back: Back) {
    ide_core::main_thread::main_after(POLL, move || {
        back.with(|cx| {
            let Some(client) = cx.server().client().filter(|_| cx.server().restart_due.get()) else {
                return;
            };
            let back = cx.back();
            super::off_main(move || {
                let idle = matches!(
                    client.call(Call::Status, super::ASK),
                    Ok(Reply::Status(status)) if status.running.as_ref().is_some_and(Vec::is_empty)
                );
                if idle {
                    let _ = client.call(Call::Restart, super::ASK);
                } else {
                    ide_core::main_thread::main_soon(move || wait_until_idle(back));
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(running: Option<Vec<String>>) -> Status {
        Status {
            instance: "i".into(),
            version: "1.0.34".into(),
            pid: 1,
            started: 0,
            clients: Vec::new(),
            build: "old".into(),
            icloud: None,
            factory_off: None,
            running,
        }
    }

    #[test]
    fn an_outdated_server_restarts_at_once_only_while_nothing_runs_in_it() {
        assert!(restarts_at_once(&status(Some(Vec::new()))));
        assert_eq!(
            restarts_at_once(&status(Some(vec!["claude".into()]))),
            cfg!(debug_assertions),
            "a release build asks first"
        );
        assert_eq!(
            restarts_at_once(&status(None)),
            cfg!(debug_assertions),
            "a server too old to say may hold work"
        );
    }

    #[test]
    fn the_question_names_the_work_a_restart_ends() {
        let names = ["Review".to_owned(), "zsh".to_owned()];
        assert!(informative(Some(&names)).contains("Review, zsh"));
        assert!(informative(None).contains(t("Laufende Terminals, Agenten und Aufträge enden mit ihm.")));
    }
}
