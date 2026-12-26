//! A server that runs an older build than this app's bundle, as after an update (R120): it restarts at once while
//! nothing runs in it; otherwise the user chooses between now and once the work is done, which the app then waits for.
//! One of 1.0.48 is asked through the handover, and until it restarted the app reaches nothing in it.

use std::time::Duration;

use ide_core::explain::Explained;
use ide_server::handover::{self, Ask};
use ide_server::{AskError, CallError, ConnectError};
use ide_ui_common::alert::{self, Alert, Role};
use ide_wire::{Call, ClientKind, Reply, Status, refusal};
use splat_i18n::{t, tf};

use crate::state::reach::Reach;
use crate::window::AppContext;
use crate::window::Back;

/// How often the app asks whether the work the user waits for is done.
const POLL: Duration = Duration::from_secs(30);

/// Whether a server running another build restarts without asking: a debug build replaces it always, as rebuilds
/// leave it running; a release build only while nothing runs in it.
pub(super) fn restarts_at_once(status: &Status) -> bool {
    cfg!(debug_assertions) || status.is_idle()
}

/// Has the server behind `client` restart without asking the user, a release build only if nothing runs in it as it
/// takes the call; whether it did, or what it says runs in it.
pub(super) fn at_once(client: &ide_server::Client) -> Result<(), Option<Box<Status>>> {
    if cfg!(debug_assertions) {
        let _ = client.call(Call::Restart { if_idle: false }, super::ASK);
        return Ok(());
    }
    restart_if_idle(client)
}

/// What a server of 1.0.48 made of an ask.
#[derive(Debug, PartialEq)]
enum Asked {
    Agreed,
    /// Work keeps it from restarting.
    Busy(Box<Status>),
    /// It took too long.
    Silent,
    /// It runs no longer, or another one does.
    Gone,
}

fn ask_older(endpoint: &ide_wire::Endpoint, ask: &Ask) -> Asked {
    let Ok(stream) = endpoint.connect() else {
        return Asked::Gone;
    };
    match handover::ask(stream, ClientKind::Mac, ide_product::VERSION, ask) {
        Ok(None) => Asked::Agreed,
        Ok(Some(status)) => Asked::Busy(Box::new(status)),
        Err(CallError::Expired) => Asked::Silent,
        Err(CallError::Closed | CallError::Refused(_)) => Asked::Gone,
    }
}

/// The look found the server of 1.0.48 that `status` tells of: it restarts at once where [`restarts_at_once`] says so
/// and `older` lets the look replace it, else the app goes on without it and asks the user.
pub(super) fn found_older(back: Back, start: bool, older: super::Older, mut status: Status) {
    if older == super::Older::Replace && restarts_at_once(&status) {
        let ask = match cfg!(debug_assertions) {
            true => Ask::Restart,
            false => Ask::RestartIfIdle,
        };
        match ask_older(&ide_server::endpoint(), &ask) {
            Asked::Agreed => return super::replaced(back, start, status.pid),
            // Work began since, so the user is asked about what runs now.
            Asked::Busy(now) => status = *now,
            Asked::Silent | Asked::Gone => {}
        }
    }
    ide_core::main_thread::main_soon(move || {
        back.with(|cx| stays_older(cx, status));
    });
}

/// The server of 1.0.48 goes on with its work: what would reach into it waits until it restarted, so nothing that runs
/// there starts a second time, and the app says so.
fn stays_older(cx: &AppContext, status: Status) {
    let link = cx.server();
    link.looking.set(false);
    let why = Explained::of(&ConnectError::Older(Box::new(status.clone())));
    link.reach.replace(Reach::Older {
        why: why.clone(),
        status: Box::new(status.clone()),
    });
    ask(cx, &status);
    super::changed();
    crate::server_agents::unreachable(cx, Some(why));
}

/// Has the server of 1.0.48 carry out `ask`, which ends it, and connects to the one that follows a restart.
pub(super) fn end_older(cx: &AppContext, ask: Ask) {
    let pid = cx.server().status().map_or(0, |status| status.pid);
    let back = cx.back();
    cx.server().looking.set(true);
    super::off_main(move || match (ask_older(&ide_server::endpoint(), &ask), ask) {
        (Asked::Agreed, Ask::Shutdown) => ide_core::main_thread::main_soon(move || {
            back.with(|cx| ended(cx));
        }),
        (Asked::Agreed, _) => super::replaced(back, true, pid),
        _ => super::look(back, true, super::Older::Keep),
    });
}

/// The server of 1.0.48 ended as the user asked: the app goes on without one.
fn ended(cx: &AppContext) {
    let link = cx.server();
    link.looking.set(false);
    link.ended.set(true);
    link.restart.borrow_mut().over();
    link.reach.take();
    super::changed();
    super::settle(cx);
    crate::server_agents::unreachable(cx, None);
}

/// The text of the question for the server of `status`, as far as it says what runs in it.
fn informative(status: &Status) -> String {
    let mut text = t("Das Update ist installiert, der Server läuft aber noch mit der alten Version.").to_string();
    let mut add = |sentence: &str| {
        text.push(' ');
        text.push_str(sentence);
    };
    if !status.running.is_empty() {
        add(&tf(
            "Ein Neustart beendet, was gerade in ihm läuft: {}.",
            &[status.running.join(", ").as_str()],
        ));
    }
    if status.unknown {
        add(t(
            "Was alles in ihm läuft, kann er gerade nicht sagen; ein Neustart beendet es.",
        ));
    }
    text
}

/// The app connected to a server that says `status` of itself: an outdated one is asked about, a current one needs no
/// restart, and of one that says nothing the user still waits for the restart they chose.
pub(super) fn connected(cx: &AppContext, status: Option<&Status>) {
    match status {
        Some(stale) if super::is_stale(stale) => ask(cx, stale),
        Some(_) => cx.server().restart.borrow_mut().over(),
        None => wait_until_idle(cx),
    }
}

/// Asks once whether the outdated server restarts now or once its work is done, which the app goes on waiting for
/// where the user chose it before.
fn ask(cx: &AppContext, status: &Status) {
    if std::env::var_os(ide_server::HOME_VAR).is_some() {
        return;
    }
    let first = cx.server().restart.borrow_mut().ask();
    if !first {
        return wait_until_idle(cx);
    }
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let alert = Alert::new(mtm, &tf("{} Server neu starten?", &[ide_product::NAME]))
        .informative(&informative(status))
        .button(t("Wenn fertig"), Role::Plain)
        .button(t("Jetzt neu starten"), Role::Destructive);
    let back = cx.back();
    let answered = move |response| {
        back.with(|cx| {
            if !cx.server().restart.borrow().is_asked() {
                return;
            }
            if alert::first(response) {
                cx.server().restart.borrow_mut().wait();
                wait_until_idle(cx);
            } else {
                cx.server().restart.borrow_mut().over();
                super::restart(cx);
            }
        });
    };
    match crate::window::frontmost_in(cx, mtm).and_then(|front| front.window()) {
        Some(window) => alert.sheet(&window, answered),
        None => answered(alert.run_modal()),
    }
}

/// Restarts the server once nothing runs in it, as long as the user waits for that and it is outdated. Without a server the wait goes on
/// with the next one the app finds, see [`connected`].
fn wait_until_idle(cx: &AppContext) {
    let Some(look) = cx.server().restart.borrow_mut().plan_look() else {
        return;
    };
    let back = cx.back();
    ide_core::main_thread::main_after(POLL, move || {
        back.with(|cx| {
            if !cx.server().restart.borrow_mut().look_due(look) {
                return;
            }
            if cx.server().reach.borrow().is_older() {
                return older_when_idle(cx);
            }
            let Some(client) = cx.server().client() else {
                return;
            };
            let back = cx.back();
            super::off_main(move || match super::status_of(&client) {
                Some(now) if !super::is_stale(&now) => ide_core::main_thread::main_soon(move || {
                    back.with(|cx| cx.server().restart.borrow_mut().over());
                }),
                Some(_) if restart_if_idle(&client).is_ok() => {}
                _ => wait_on(back),
            });
        });
    });
}

/// [`wait_until_idle`] from another thread.
fn wait_on(back: Back) {
    ide_core::main_thread::main_soon(move || {
        back.with(|cx| wait_until_idle(cx));
    });
}

/// [`wait_until_idle`]'s next ask where the server is one of 1.0.48.
fn older_when_idle(cx: &AppContext) {
    let pid = cx.server().status().map_or(0, |status| status.pid);
    let back = cx.back();
    super::off_main(move || match ask_older(&ide_server::endpoint(), &Ask::RestartIfIdle) {
        Asked::Agreed => super::replaced(back, true, pid),
        Asked::Busy(_) | Asked::Silent => wait_on(back),
        Asked::Gone => super::look(back, true, super::Older::Keep),
    });
}

/// Has the server behind `client` restart if nothing runs in it; else what it says runs in it, where it says so.
fn restart_if_idle(client: &ide_server::Client) -> Result<(), Option<Box<Status>>> {
    match client.ask(Call::Restart { if_idle: true }, super::ASK) {
        Ok(Reply::Done) => Ok(()),
        Err(AskError::Refused(why)) if why.is(refusal::IN_USE) => Err(super::status_of(client).map(Box::new)),
        _ => Err(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(running: &[&str]) -> Status {
        Status {
            version: "1.0.48".into(),
            running: running.iter().map(ToString::to_string).collect(),
            ..Status::default()
        }
    }

    #[test]
    fn an_outdated_server_restarts_at_once_only_while_nothing_runs_in_it() {
        assert!(restarts_at_once(&status(&[])));
        assert_eq!(
            restarts_at_once(&status(&["claude"])),
            cfg!(debug_assertions),
            "a release build asks first"
        );
        let unsure = Status {
            unknown: true,
            ..status(&[])
        };
        assert_eq!(
            restarts_at_once(&unsure),
            cfg!(debug_assertions),
            "no answer from its agents is not idle (E454)"
        );
    }

    #[test]
    fn the_question_names_the_work_a_restart_ends() {
        let cannot = t("Was alles in ihm läuft, kann er gerade nicht sagen; ein Neustart beendet es.");
        let known = informative(&status(&["Review", "zsh"]));
        assert!(known.contains("Review, zsh") && !known.contains(cannot));
        let unsure = informative(&Status {
            unknown: true,
            ..status(&[])
        });
        assert!(unsure.contains(cannot), "{unsure}");
    }

    #[test]
    fn a_question_already_due_is_not_asked_again() {
        let cx = AppContext::default();
        cx.server().restart.borrow_mut().ask();
        ask(&cx, &status(&["claude"]));
        assert!(cx.server().restart.borrow().is_asked());
    }

    #[test]
    fn asking_marks_the_restart_due_even_where_no_alert_can_show() {
        let cx = AppContext::default();
        ask(&cx, &status(&[]));
        assert_eq!(
            cx.server().restart.borrow().is_asked(),
            std::env::var_os(ide_server::HOME_VAR).is_none(),
            "a self-test's own server is never asked about"
        );
        ask(&cx, &status(&[]));
    }

    #[test]
    fn the_restart_the_user_waits_for_outlasts_the_end_of_the_connection() {
        let cx = AppContext::default();
        cx.unbind();
        cx.server().restart.borrow_mut().wait();
        connected(&cx, None);
        assert!(
            cx.server().restart.borrow().waits(),
            "the server said nothing of itself"
        );
        assert!(
            cx.server().restart.borrow_mut().plan_look().is_none(),
            "a look is planned"
        );
        connected(&cx, Some(&status(&[])));
        assert!(!cx.server().restart.borrow().waits(), "a current server needs none");
    }

    /// A factory whose work is `running`.
    struct Busy(Vec<String>);

    impl ide_server::factory::Factory for Busy {
        fn call(&self, _call: ide_leitstand::wire::Call, answer: ide_server::factory::Answer) {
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

    /// The program on a remote host prints the status as JSON, which `ide-remote` reads without knowing `ide-wire`.
    #[test]
    fn what_a_remote_server_prints_of_itself_is_read() {
        for unknown in [false, true] {
            let status = Status {
                unknown,
                ..status(&["claude"])
            };
            let printed = serde_json::to_string(&status).unwrap();
            let read: ide_remote::server::Running = serde_json::from_str(&printed).unwrap();
            assert_eq!((read.running, read.unknown), (status.running, unknown));
        }
    }

    #[test]
    fn an_idle_server_is_restarted() {
        let (_dir, client, end) = served("update-idle", Vec::new());
        assert_eq!(restart_if_idle(&client), Ok(()));
        assert_eq!(
            end.recv_timeout(Duration::from_secs(10)),
            Ok(ide_server::Ending::Restart)
        );
    }

    /// Where a server of 1.0.48 in which `running` runs answers its connections one after the other, and the thread
    /// that says what each heard.
    fn older(dir: &ide_core::testing::Scratch, running: &[&str], connections: usize) -> (ide_wire::Endpoint, Heard) {
        let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        let listening = endpoint.listen().unwrap();
        let running: Vec<String> = running.iter().map(ToString::to_string).collect();
        let serving = std::thread::spawn(move || {
            (0..connections)
                .map(|_| {
                    let (stream, _) = listening.listener.accept().unwrap();
                    ide_wire::handover::testing::serve(stream, running.clone())
                        .unwrap()
                        .iter()
                        .collect()
                })
                .collect()
        });
        (endpoint, serving)
    }

    type Heard = std::thread::JoinHandle<Vec<Vec<String>>>;

    #[test]
    fn a_server_of_1_0_48_restarts_only_once_nothing_runs_in_it_and_at_once_where_the_user_says_so() {
        let dir = ide_core::testing::Scratch::new("update-older-busy");
        let (endpoint, serving) = older(&dir, &["claude"], 2);
        let Asked::Busy(kept) = ask_older(&endpoint, &Ask::RestartIfIdle) else {
            panic!("work keeps it");
        };
        assert_eq!(kept.running, ["claude"]);
        assert_eq!(ask_older(&endpoint, &Ask::Restart), Asked::Agreed);
        assert_eq!(serving.join().unwrap(), [["hello", "status"], ["hello", "restart"]]);
        let dir = ide_core::testing::Scratch::new("update-older-idle");
        let (endpoint, serving) = older(&dir, &[], 1);
        assert_eq!(ask_older(&endpoint, &Ask::RestartIfIdle), Asked::Agreed);
        drop(serving.join().unwrap());
        assert_eq!(ask_older(&endpoint, &Ask::RestartIfIdle), Asked::Gone);
    }

    #[test]
    fn while_a_server_of_1_0_48_goes_on_nothing_is_started_and_the_app_says_why() {
        let cx = AppContext::default();
        cx.unbind();
        cx.server().restart.borrow_mut().wait();
        stays_older(&cx, status(&["claude"]));
        assert!(cx.server().outdated().is_some());
        assert_eq!(
            cx.server().status().map(|status| status.version).as_deref(),
            Some("1.0.48")
        );
        let ran = std::rc::Rc::new(std::cell::Cell::new(false));
        let waits = std::rc::Rc::clone(&ran);
        super::super::when_settled(&cx, move |_| waits.set(true));
        assert!(!ran.get(), "what may run in it waits for its restart");
    }

    #[test]
    fn a_server_of_1_0_48_the_user_ended_leaves_the_app_without_one() {
        let cx = AppContext::default();
        cx.unbind();
        stays_older(&cx, status(&["claude"]));
        let ran = std::rc::Rc::new(std::cell::Cell::new(false));
        let waits = std::rc::Rc::clone(&ran);
        super::super::when_settled(&cx, move |_| waits.set(true));
        ended(&cx);
        assert!(ran.get(), "what waited for its restart goes on without it");
        super::super::retry_after_pause(&cx);
        assert!(!cx.server().looking.get() && super::super::can_start(&cx));
    }

    #[test]
    fn a_server_with_running_work_is_left_running() {
        let (_dir, client, end) = served("update-busy", vec!["order".into()]);
        let kept = restart_if_idle(&client).expect_err("work runs").expect("it says what");
        assert_eq!(kept.running, ["order"]);
        assert!(end.try_recv().is_err(), "the hub did not end");
    }
}
