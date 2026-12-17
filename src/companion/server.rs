//! The iPhone link while the app's server runs it (docs/phase-22.md, stage 5): the app reports its windows to the
//! server, carries out what the server hands on, and adopts the sessions the iPhone opened there as tabs.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ide_companion::{Adopt, Forwarded, Report, from_json, to_json};
use ide_server::Client;
use ide_ui_companion::Reporter;
use ide_wire::{Call, Event, Reply};
use objc2::MainThreadMarker;
use objc2::rc::Retained;

use crate::context::AppContext;
use crate::leitstand::Back;
use crate::window::WindowController;

/// How long the server may take to answer a report or to say whether it runs the bridge.
const ASK: Duration = Duration::from_secs(2);

/// The server connected: the windows go to it from now on, and with its bridge running this app stops writing to
/// iCloud.
pub(crate) fn connected(cx: &AppContext) {
    let Some(client) = cx.server().client() else {
        return;
    };
    let bridged = matches!(client.call(Call::CompanionBridge, ASK), Ok(Reply::Companion(json)) if json != "null");
    let name = objc2::rc::autoreleasepool(|_| ide_ui_companion::computer_name()).unwrap_or_else(|| "Mac".to_owned());
    super::grant::local(Arc::clone(&client), name);
    let back = cx.back();
    let reporter: Reporter = Rc::new(move |report: Report| {
        back.with(|cx| crate::server_tabs::follow(cx));
        let (client, back) = (Arc::clone(&client), back.clone());
        crate::server_link::off_main(move || reported(&client, &back, &report));
    });
    ide_ui_companion::serve_through(cx.companion(), Some(reporter), bridged);
}

/// The server went away: this app writes to iCloud itself again, if the link is on, once the server stayed away
/// longer than a restart takes (F13).
pub(crate) fn disconnected(cx: &AppContext) {
    ide_ui_companion::server_gone(cx.companion());
}

/// Handles `event` if it is the iPhone's, and says whether it was.
pub(crate) fn heard(cx: &AppContext, event: Option<&Event>) -> bool {
    match event {
        Some(Event::CompanionAsk { id, action, command }) => {
            let Some(client) = cx.server().client() else {
                return true;
            };
            let id = *id;
            ide_ui_companion::carry_out_forwarded(
                cx.companion(),
                action,
                command.clone(),
                move |forwarded: Forwarded| {
                    crate::server_link::off_main(move || {
                        let answer = Some(to_json(&forwarded));
                        let _ = client.call(Call::Answer { id, answer }, ASK);
                    });
                },
            );
            true
        }
        Some(Event::TabsPending) => {
            ide_ui_companion::report_now(cx.companion());
            true
        }
        Some(Event::CompanionBridge(bridged)) => {
            ide_ui_companion::bridge(cx.companion(), *bridged);
            true
        }
        _ => false,
    }
}

/// Sends `report` and adopts, on the main thread, what the server opened without a client.
fn reported(client: &Client, back: &Back, report: &Report) {
    let Ok(Reply::Companion(json)) = client.call(Call::ReportWorkspaces(to_json(report)), ASK) else {
        return;
    };
    let adopts: Vec<Adopt> = from_json(&json).unwrap_or_default();
    if adopts.is_empty() {
        return;
    }
    let back = back.clone();
    ide_core::main_thread::main_soon(move || {
        let _ = back.with(|cx| adopts.iter().for_each(|adopt| adopt_one(cx, adopt)));
    });
}

/// Opens `adopt` as a tab of the window showing its folder, or of a window of that folder opened behind the others
/// without taking the focus; in a folder the user does not trust it stays the server's (E22).
fn adopt_one(cx: &Rc<AppContext>, adopt: &Adopt) {
    match adopt {
        Adopt::Agent {
            folder,
            agent,
            session,
            title,
        } => {
            let (agent, session, title) = (agent.clone(), session.clone(), title.clone());
            with_window(cx, folder, move |controller| {
                let shown = ide_ui_agent::of_workspace(controller);
                if shown.iter().any(|tab| tab.session_id().as_deref() == Some(&*session)) {
                    return;
                }
                let resume = ide_ui_agent::Resume {
                    session,
                    thread: None,
                    title: Some(title).filter(|t| !t.is_empty()),
                    transcript: None,
                    agent: Some(agent.clone()),
                };
                let _ = ide_ui_agent::open_agent(controller, ide_ui_agent::Agent::of_thread(&agent), Some(resume));
            });
        }
        Adopt::Terminal { folder, id } => {
            let (shown_in, id) = (folder.clone(), *id);
            with_window(cx, folder, move |controller| {
                if ide_ui_terminal::all_views()
                    .iter()
                    .any(|view| view.joined().server == Some(id))
                {
                    return;
                }
                crate::terminal::reopen_tab(controller, Some(&shown_in), Some(id));
            });
        }
    }
}

fn window_of(cx: &AppContext, folder: &Path) -> Option<Retained<WindowController>> {
    (cx.windows().all().into_iter()).find(|c| !c.is_closed() && c.folder().project_root().as_deref() == Some(folder))
}

/// Where a pending tab goes.
#[derive(Debug, PartialEq, Eq)]
enum Home<W> {
    /// Into the window that shows its folder.
    Shown(W),
    /// Into a new window of its folder, behind the others.
    OpenBehind,
    /// Nowhere yet: the user does not trust the folder.
    Wait,
}

fn home<W>(shown: Option<W>, trusted: impl FnOnce() -> bool) -> Home<W> {
    match shown {
        Some(window) => Home::Shown(window),
        None if trusted() => Home::OpenBehind,
        None => Home::Wait,
    }
}

/// Runs `then` with the window of `folder`, opened behind the others if none shows it, as a session the iPhone opened
/// appears as a tab once the app runs; a folder the server does not list becomes its workspace first (E378).
fn with_window(cx: &Rc<AppContext>, folder: &Path, then: impl FnOnce(&WindowController) + 'static) {
    match home(window_of(cx, folder), || crate::project::is_trusted(folder)) {
        Home::Shown(controller) => then(&controller),
        Home::OpenBehind => {
            let Some(mtm) = MainThreadMarker::new() else { return };
            let opened = folder.to_path_buf();
            crate::server_workspaces::ensure(cx, folder, move |cx| {
                let controller = window_of(cx, &opened).unwrap_or_else(|| {
                    let controller = WindowController::open_hidden(cx, mtm, Some(opened.clone()));
                    controller.restore_layout();
                    if let Some(window) = controller.window() {
                        window.orderBack(None);
                    }
                    controller
                });
                then(&controller);
            });
        }
        Home::Wait => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pending_tab_without_a_window_of_its_folder_opens_one_where_the_user_trusts_it() {
        assert_eq!(home(Some("shown"), || false), Home::Shown("shown"));
        assert_eq!(home(None::<&str>, || true), Home::OpenBehind);
        assert_eq!(
            home(None::<&str>, || false),
            Home::Wait,
            "an untrusted folder opens nothing"
        );
    }

    #[test]
    fn only_the_iphones_events_are_heard_here() {
        let cx = AppContext::default();
        assert!(!heard(&cx, None), "a lost connection is the link's");
        assert!(!heard(&cx, Some(&Event::Ending)));
        assert!(heard(&cx, Some(&Event::TabsPending)));
        assert!(heard(&cx, Some(&Event::CompanionBridge(true))));
        let ask = Event::CompanionAsk {
            id: 1,
            action: "{}".to_owned(),
            command: Some("c1".to_owned()),
        };
        assert!(
            heard(&cx, Some(&ask)),
            "an ask while no server answers is still the iPhone's"
        );
    }

    #[test]
    fn without_a_server_the_windows_go_nowhere() {
        let cx = AppContext::default();
        connected(&cx);
        disconnected(&cx);
        // A reporter would read the windows through the workspace host, which no test installs.
        assert!(heard(&cx, Some(&Event::TabsPending)));
    }

    #[test]
    fn what_the_server_opened_in_a_folder_the_user_does_not_trust_stays_the_servers() {
        let cx = Rc::new(AppContext::default());
        let folder = std::path::PathBuf::from("/no/such/folder");
        adopt_one(
            &cx,
            &Adopt::Agent {
                folder: folder.clone(),
                agent: "claude".into(),
                session: "s1".into(),
                title: String::new(),
            },
        );
        adopt_one(
            &cx,
            &Adopt::Terminal {
                folder: folder.clone(),
                id: 7,
            },
        );
        with_window(&cx, &folder, |_| panic!("an untrusted folder has no window"));
        assert!(cx.windows().all().is_empty(), "no window opened");
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
