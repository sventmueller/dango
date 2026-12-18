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
                if !restart_if_idle(&client) {
                    ide_core::main_thread::main_soon(move || wait_until_idle(back));
                }
            });
        });
    });
}

/// Has the server behind `client` restart if nothing runs in it; whether it did.
fn restart_if_idle(client: &ide_server::Client) -> bool {
    match client.ask(Call::RestartIfIdle, super::ASK) {
        Err(ide_server::AskError::Unsupported(_)) => ask_then_restart(client),
        answer => matches!(answer, Ok(Reply::Done)),
    }
}

/// [`restart_if_idle`] with a server too old to look and restart in one call.
fn ask_then_restart(client: &ide_server::Client) -> bool {
    let idle = matches!(
        client.call(Call::Status, super::ASK),
        Ok(Reply::Status(status)) if status.running.as_ref().is_some_and(Vec::is_empty)
    );
    if idle {
        let _ = client.call(Call::Restart, super::ASK);
    }
    idle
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
            now_ms: None,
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

    #[test]
    fn a_question_already_due_is_not_asked_again() {
        let cx = AppContext::default();
        cx.server().restart_due.set(true);
        ask(&cx, &status(Some(vec!["claude".into()])));
        assert!(cx.server().restart_due.get());
    }

    #[test]
    fn asking_marks_the_restart_due_even_where_no_alert_can_show() {
        let cx = AppContext::default();
        ask(&cx, &status(None));
        assert_eq!(
            cx.server().restart_due.get(),
            std::env::var_os(ide_server::HOME_VAR).is_none(),
            "a self-test's own server is never asked about"
        );
        ask(&cx, &status(None));
    }

    /// A factory whose work is `running`.
    struct Busy(Vec<String>);

    impl ide_server::factory::Factory for Busy {
        fn call(&self, _client: u64, _call: String, answer: Box<dyn FnOnce(Option<String>) + Send>) {
            answer(None);
        }

        fn client_left(&self, _client: u64) {}

        fn running(&self, answer: Box<dyn FnOnce(Vec<String>) + Send>) {
            answer(self.0.clone());
        }
    }

    /// Serves a hub whose factory runs `running`; the receiver hears how the hub ended.
    fn served(
        name: &str,
        running: Vec<String>,
    ) -> (
        ide_core::testing::Scratch,
        ide_server::Client,
        std::sync::mpsc::Receiver<ide_server::Ending>,
    ) {
        let dir = ide_core::testing::Scratch::new(name);
        let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        let (ended, end) = std::sync::mpsc::channel();
        let hub = ide_server::Hub::new("9.9.9", move |ending| {
            let _ = ended.send(ending);
        });
        hub.set_factory(std::sync::Arc::new(Busy(running)));
        ide_server::serve(endpoint.listen().unwrap(), std::sync::Arc::clone(&hub)).unwrap();
        let client = ide_server::Client::connect(&endpoint, ide_wire::ClientKind::Mac, "1").unwrap();
        (dir, client, end)
    }

    #[test]
    fn an_idle_server_is_restarted() {
        let (_dir, client, end) = served("update-idle", Vec::new());
        assert!(restart_if_idle(&client));
        assert_eq!(
            end.recv_timeout(Duration::from_secs(10)),
            Ok(ide_server::Ending::Restart)
        );
    }

    #[test]
    fn a_server_with_running_work_is_left_running() {
        let (_dir, client, end) = served("update-busy", vec!["order".into()]);
        assert!(!restart_if_idle(&client));
        assert!(end.try_recv().is_err(), "the hub did not end");
    }
}
