//! The open log tabs: showing a job's log in its tab and reading it, again while the job runs.

use std::path::Path;
use std::rc::Rc;

use ide_ci::{Client, Job};
use ide_ui_common::reading::Ended;
use ide_ui_common::registry::Handle;
use ide_ui_common::workspace_host::{TabKind, Tabs, Workspace};
use objc2::DefinedClass;
use objc2::rc::Weak;
use splat_i18n::{t, tf};

use super::log_tab::{LogTab, Prepared};
use super::panel::State;
use super::{model, work};

pub(crate) fn key(host: &str, job: &Job) -> String {
    format!("ci-log:{host}:{}", job.id)
}

/// Shows the log of `job` in its tab, opening one if there is none.
pub(crate) fn show(state: &State, window: Workspace, window_root: &Path, client: Client, job: Job, run: String) {
    let key = key(&client.forge().host, &job);
    if window.select_tab(&key) {
        let shown = state.log_tabs.live().into_iter().find(|tab| {
            let ivars = tab.ivars();
            ivars.window == window.id()
                && ivars.job.borrow().id == job.id
                && ivars.client.borrow().forge().host == client.forge().host
        });
        if let Some(tab) = shown {
            *tab.ivars().client.borrow_mut() = client;
            if tab.ivars().shown.get().is_none() {
                tab.reload();
            }
        }
        came_to_front(state, window);
        return;
    }
    let title = tf("Log: {}", &[&job.name]);
    let handle = Handle::new(&state.log_tabs, state.log_tabs.next_id(), window.mtm());
    let panels = Rc::downgrade(&state.panels);
    let to_agent = Box::new(move |job| {
        if let Some(panel) = panels.upgrade().and_then(|panels| panels.of(window)) {
            panel.send_to_agent(Some(job));
        }
    });
    let tab = LogTab::new(
        handle.clone(),
        window,
        window_root.to_path_buf(),
        client,
        (job, run),
        to_agent,
    );
    state.log_tabs.insert(handle.id(), Weak::from(&*tab));
    tab.reload();
    let text = tab.ui().text.clone();
    window.add_tab(TabKind::Log, Some(key), &title, tab.into_super());
    if let Some(window) = text.window() {
        window.makeFirstResponder(Some(&text));
    }
}

/// Takes the jobs and the client of a read of the window that shows `window_root`; a tab whose job runs reads its log
/// again.
pub(crate) fn refresh_for(state: &State, window_root: &Path, client: Option<&Client>, runs: &[ide_ci::panel::RunRow]) {
    for tab in state.log_tabs.live() {
        if tab.ivars().window_root != window_root {
            continue;
        }
        let id = tab.ivars().job.borrow().id;
        let Some(job) = runs.iter().flat_map(|r| r.jobs.iter()).find(|j| j.id == id) else {
            continue;
        };
        if let Some(client) = client {
            tab.ivars().client.replace(client.clone());
        }
        let was_active = tab.ivars().job.borrow().state.is_active();
        *tab.ivars().job.borrow_mut() = job.clone();
        tab.show_state();
        if was_active || job.state.is_active() {
            tab.reload_in_view();
        }
    }
}

/// A tab of `window` may have come to the front: the log tabs that left out a read and show now read.
pub fn came_to_front(state: &State, window: Workspace) {
    for tab in state.log_tabs.live() {
        if tab.ivars().window == window.id() {
            tab.catch_up();
        }
    }
}

impl LogTab {
    pub(crate) fn reload(&self) {
        let Some(ticket) = self.ivars().reading.borrow_mut().begin() else {
            return;
        };
        self.ivars().stale.set(false);
        let client = self.ivars().client.borrow().clone();
        let job = self.ivars().job.borrow().clone();
        let handle = self.ivars().handle.clone();
        let before = self.ivars().shown.get();
        let skipped = job.state == ide_ci::State::Skipped;
        let queued = work::run(
            move || {
                client
                    .log(&job)
                    .map(|raw| (raw.is_empty(), Prepared::of(ide_ci::log::lines(&raw), before)))
            },
            move |result| {
                handle.with(|tab| {
                    let ended = tab.ivars().reading.borrow_mut().end(&ticket);
                    match result {
                        Some(Ok((true, _))) if skipped => {
                            tab.show_message(t("Der Job wurde übersprungen und hat kein Log."));
                        }
                        Some(Ok((_, Some(prepared)))) => tab.show_lines(prepared),
                        Some(Err(error)) => tab.show_message(&model::problem(&error)),
                        Some(Ok((_, None))) | None => {}
                    }
                    if ended == (Ended::Current { again: true }) {
                        tab.reload_in_view();
                    }
                });
            },
        );
        if !queued {
            self.ivars().reading.borrow_mut().abandon();
        }
    }
}
