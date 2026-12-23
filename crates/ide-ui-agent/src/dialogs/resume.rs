//! `/resume`: the agent's past sessions of the folder, newest first, each continued in a tab of its own; a tab that
//! holds no conversation yet gives its place to the one continued.

use std::path::Path;
use std::time::SystemTime;

use ide_thread::{Lane, ThreadIndex};
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use splat_i18n::t;

use super::{Open, answer, rows};
use crate::tab::AgentTab;
use crate::{Resume, ui};

/// How many past sessions the overlay lists at most.
const LISTED: usize = 200;

/// A past session with when it was last active and the id of the agent that ran it.
type Past = (Resume, SystemTime, String);

pub(super) fn fill(tab: &AgentTab, open: &Open) {
    open.frame.set_waiting();
    let shown = answer(tab.mtm, open, |tab, open, past: Vec<Past>| show(tab, open, past));
    let cwd = tab.cwd().to_path_buf();
    let read = move || shown(read_past(&cwd));
    if let Err(why) = ide_ui_common::util::spawn("agent-resume", read) {
        rows::failed(tab, open, &why.0);
    }
}

/// The past sessions of `cwd` with their agents. Reads the disk.
fn read_past(cwd: &Path) -> Vec<Past> {
    let index = ThreadIndex::open(&ThreadIndex::default_dir());
    crate::thread_records::past_sessions(cwd, LISTED)
        .into_iter()
        .map(|(resume, when)| {
            let agent = crate::thread_records::agent_id_of(&index, &resume);
            (resume, when, agent)
        })
        .collect()
}

fn show(tab: &AgentTab, open: &Open, past: Vec<Past>) {
    let mtm = tab.mtm;
    let own = own_session(tab);
    let past: Vec<(Resume, SystemTime)> = past
        .into_iter()
        .filter(|(resume, _, agent)| {
            agent == tab.identity.agent().id() && own.as_deref() != Some(resume.session.as_str())
        })
        .map(|(resume, when, _)| (resume, when))
        .collect();
    let mut views: Vec<Retained<NSView>> = Vec::new();
    if past.is_empty() {
        views.push(rows::text(mtm, t("Keine früheren Sitzungen")));
    }
    let searched = !past.is_empty();
    for (resume, when) in past {
        let title = resume.title.clone().unwrap_or_else(|| resume.session.clone());
        let text = rows::entry(
            mtm,
            rows::BESIDE_ONE,
            &crate::format::first_line(&title, 200),
            true,
            &[&crate::format::age(when)],
        );
        let button = rows::button(mtm, open, t("Fortsetzen"), move |tab| {
            continue_session(tab, resume.clone())
        });
        views.push(rows::beside(mtm, &[&text, &ui::spacer(mtm), &button]));
    }
    open.frame.set_rows(&views);
    if searched {
        open.frame.reveal_search();
    }
}

/// The CLI's id of the session `tab` runs or continues.
fn own_session(tab: &AgentTab) -> Option<String> {
    let state = tab.state.borrow();
    state
        .thread()
        .session()
        .map(str::to_string)
        .or_else(|| state.resume().map(|r| r.session.clone()))
}

/// Continues `resume` in a tab of its own, or brings its open tab to the front; `tab` closes when it holds nothing yet.
fn continue_session(tab: &AgentTab, resume: Resume) {
    let Some(controller) = tab.controller() else { return };
    let untouched = {
        let state = tab.state.borrow();
        state.resume().is_none()
            && state.thread().entries(&Lane::Main).is_empty()
            && state.status() == ide_thread::Status::Idle
    };
    tab.overlays.close(tab);
    if tab
        .opener
        .open(&controller, tab.identity.agent().clone(), Some(resume))
        .is_some()
        && untouched
        && let Some(id) = tab.tab()
    {
        use ide_ui_common::workspace_host::Tabs;
        controller.close_tab(id);
    }
}
