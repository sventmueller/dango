//! The AI tab of the `server-detach` scenario (E291): its Claude session runs in the server, goes on while the app is
//! gone, and the tab that comes back joins it instead of starting the agent again.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_ui_agent::AgentTab;

use super::super::agent_stand_in::{StandIn, detach_turns};
use super::super::helpers::{wait_until, window_of};
use super::super::{check, give_up};
use super::SCENARIO;

const BEFORE: &str = "Antwort vor dem Beenden";
const AFTER: &str = "Antwort nach dem Neustart";

fn stand_in_dir(root: &Path) -> PathBuf {
    root.with_file_name("server-detach-claude")
}

fn starts(root: &Path) -> usize {
    StandIn {
        dir: stand_in_dir(root),
    }
    .requests("initialize")
    .len()
}

fn tab_of(root: &Path) -> Option<Rc<AgentTab>> {
    ide_ui_agent::of_workspace(&ide_ui_agent::state(), &*window_of(root)?)
        .into_iter()
        .next()
}

fn shows(root: &Path, words: &str) -> bool {
    tab_of(root).is_some_and(|tab| {
        tab.view_snapshot()
            .entries(&ide_thread::Lane::Main)
            .iter()
            .any(|entry| matches!(&entry.kind, ide_thread::EntryKind::AgentMessage(m) if m.markdown.contains(words)))
    })
}

fn in_server(root: &Path) -> bool {
    tab_of(root)
        .and_then(|tab| ide_ui_agent::probe::tab(&tab).own_session())
        .is_some_and(|session| session.get() > ide_wire::SERVER_SESSIONS)
}

/// Has the AI tabs of both launches run the stand-in for `claude`.
pub(super) fn prepare(root: &Path, first: bool) -> bool {
    let dir = stand_in_dir(root);
    if first {
        let Ok(stand_in) = StandIn::new(&dir, root) else {
            return false;
        };
        if detach_turns(&stand_in, root, BEFORE, AFTER).is_err() {
            return false;
        }
        crate::trust::trust(root);
    }
    ide_ui_agent::probe::set_test_claude(dir.join("claude"));
    true
}

/// The first launch: a new AI tab's session starts in the server and answers, then the app quits.
pub(super) fn first(root: PathBuf, then: impl FnOnce() + 'static) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder has its window");
    };
    let Some(tab) = ide_ui_agent::open_tab(&ide_ui_agent::state(), &*controller, None) else {
        return give_up(SCENARIO, "the AI tab opens");
    };
    ide_ui_agent::probe::tab(&tab).keep_remote_control_off();
    let probe = root.clone();
    wait_until(
        move || tab_of(&probe).is_some_and(|tab| ide_ui_agent::probe::tab(&tab).is_live()),
        move |ok| {
            check("a new AI tab's session runs in the server", ok && in_server(&root), "");
            if let Some(tab) = tab_of(&root) {
                ide_ui_agent::probe::tab(&tab).type_and_send("Erste Frage");
            }
            let probe = root.clone();
            wait_until(
                move || shows(&probe, BEFORE),
                move |ok| {
                    check("the session in the server answers the tab", ok, "");
                    then();
                },
            );
        },
    );
}

/// The second launch: the AI tab comes back, joins the session the server kept and goes on with it.
pub(super) fn second(root: PathBuf, then: impl FnOnce() + 'static) {
    let Some(tab) = tab_of(&root) else {
        check("the AI tab comes back", false, "");
        return then();
    };
    let started = starts(&root);
    let kept = ide_server_sessions::probe::server_session_ids(&*crate::window::app());
    let resume = tab.session_id();
    check(
        "the server kept the AI tab's session",
        !kept.is_empty(),
        format!("{kept:?}, the tab resumes {resume:?}"),
    );
    tab.select();
    let probe = root.clone();
    wait_until(
        move || in_server(&probe) && shows(&probe, BEFORE),
        move |ok| {
            check(
                "the AI tab joins the session the server kept, without starting the agent again",
                ok && starts(&root) == started,
                format!(
                    "{} starts against {started}; {:?}",
                    starts(&root),
                    tab_of(&root).map(|tab| (
                        ide_ui_agent::probe::tab(&tab).own_session(),
                        ide_ui_agent::probe::tab(&tab).is_live(),
                        ide_ui_agent::probe::tab(&tab).problem_texts(),
                        tab.view_snapshot().entries(&ide_thread::Lane::Main).len()
                    ))
                ),
            );
            if let Some(tab) = tab_of(&root) {
                ide_ui_agent::probe::tab(&tab).type_and_send("Zweite Frage");
            }
            let probe = root.clone();
            wait_until(
                move || shows(&probe, AFTER),
                move |ok| {
                    check("the kept session answers after the launch", ok, "");
                    then();
                },
            );
        },
    );
}
