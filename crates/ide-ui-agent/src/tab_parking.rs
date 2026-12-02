//! Releases an idle Claude CLI while retaining its conversation and composer in the tab.

use std::cell::Cell;
use std::time::{Duration, Instant};

use dispatch2::MainThreadBound;
use ide_process::{ProcessId, Supervisor};
use ide_thread::{Change, Lane};
use ide_ui_common::util::{main_after, main_soon};
use objc2::MainThreadMarker;

use crate::Agent;
use crate::tab::AgentTab;

const CHECK_AFTER: Duration = Duration::from_secs(30);
const PARK_AFTER: Duration = Duration::from_secs(180);
const WAKE_CHECK: Duration = Duration::from_millis(100);

/// Whether a tab released its idle Claude CLI or waits to start it, and since when it is out of view.
#[derive(Default)]
pub(super) struct Parking {
    hidden_since: Cell<Option<Instant>>,
    process: Cell<Option<ProcessId>>,
    /// Whether a restored tab waits to start its CLI until it comes to the front or gets a prompt.
    deferred: Cell<bool>,
    watching: Cell<bool>,
    waking: Cell<bool>,
}

impl Parking {
    /// The tab is in view, or its session ended: the time out of view starts anew.
    pub(super) fn seen(&self) {
        self.hidden_since.take();
    }

    /// Whether the session waits to start: parked, or restored and not yet started.
    pub(super) fn waits(&self) -> bool {
        self.deferred.get() || self.process.get().is_some()
    }

    /// Whether the tab released its CLI.
    pub(super) fn is_parked(&self) -> bool {
        self.process.get().is_some()
    }

    /// The tab's session is to start: a restored tab no longer waits for it.
    pub(super) fn undefer(&self) {
        self.deferred.set(false);
    }

    /// The tab's session starts: its released CLI is forgotten.
    pub(super) fn unpark(&self) {
        self.process.take();
    }

    /// Has a tab whose remote workspace's connection went away start its CLI only once it is back.
    pub(super) fn defer(&self) {
        self.deferred.set(true);
    }
}

impl Parking {
    pub(super) fn watch(&self, tab: &AgentTab) {
        if self.watching.replace(true) {
            return;
        }
        main_after(
            CHECK_AFTER,
            self.callback(tab, |tab| {
                tab.parking.watching.set(false);
                tab.parking.consider(tab);
            }),
        );
    }

    fn callback(
        &self,
        tab: &AgentTab,
        then: impl FnOnce(&AgentTab) + Send + 'static,
    ) -> impl FnOnce() + Send + 'static {
        let tab = MainThreadBound::new(tab.me.borrow().clone(), tab.mtm);
        move || {
            if let Some(tab) = MainThreadMarker::new().and_then(|mtm| tab.get(mtm).upgrade()) {
                then(&tab);
            }
        }
    }

    fn consider(&self, tab: &AgentTab) {
        if tab
            .state
            .borrow()
            .source()
            .session()
            .is_none_or(|session| session.is_ended())
        {
            self.hidden_since.take();
            return;
        }
        self.watch(tab);
        let Some((session, process)) = self.parkable(tab).and_then(|s| s.process_id().map(|p| (s, p))) else {
            self.hidden_since.take();
            return;
        };
        let since = self.hidden_since.get().unwrap_or_else(Instant::now);
        self.hidden_since.set(Some(since));
        if since.elapsed() < PARK_AFTER {
            return;
        }
        let done = self.callback(tab, move |tab| tab.parking.park(tab, process, since));
        let _ = ide_core::lane::WORK.ask(
            move || session.has_process_work(),
            move |busy| {
                if busy == Some(false) {
                    main_soon(done);
                }
            },
        );
    }

    fn parkable(&self, tab: &AgentTab) -> Option<ide_session::Handle> {
        if tab.is_shown() || tab.overlays.current().is_some() {
            return None;
        }
        let state = tab.state.borrow();
        if state.running() || !state.queue().is_empty() || state.fork().is_some() || state.remote() == Some(true) {
            return None;
        }
        state.source().tab_session()?.parkable()
    }

    fn park(&self, tab: &AgentTab, process: ProcessId, since: Instant) {
        if self.hidden_since.get() != Some(since)
            || !self
                .parkable(tab)
                .is_some_and(|session| session.process_id() == Some(process))
        {
            return;
        }
        tab.persist();
        self.process.set(Some(process));
        let source = tab.state.borrow_mut().end();
        source.end();
        tab.refresh();
    }

    /// Opens a restored Claude session as a parked one: its conversation read from the transcript, in a remote
    /// workspace from the machine there once its connection is open, its CLI started only once the tab comes to the
    /// front or gets a prompt. Other agents start at once.
    pub(crate) fn start_parked(&self, tab: &AgentTab) {
        let refused =
            (tab.controller()).is_some_and(|controller| super::tab_trust::refused(tab, &controller).is_some());
        if !matches!(tab.agent, Agent::Claude) || tab.is_driven() || refused {
            tab.launcher.start(tab);
            return;
        }
        self.deferred.set(true);
        tab.refresh();
        let Some((transcript, session)) = tab
            .state
            .borrow()
            .resume()
            .map(|r| (r.transcript.clone(), r.session.clone()))
        else {
            return;
        };
        if transcript.is_none() && !crate::remote_transcript::is_remote(&tab.cwd) {
            return;
        }
        let bound = MainThreadBound::new(tab.me.borrow().clone(), tab.mtm);
        let thread = tab.snapshot();
        let cwd = tab.cwd.clone();
        let spawned = ide_ui_common::util::spawn("claude-parked", move || {
            let rebuilt = match transcript {
                Some(path) => ide_session::history::rebuild(thread, &path).ok(),
                None => ide_session::history::rebuild_remote(
                    thread,
                    &cwd,
                    &session,
                    crate::remote_transcript::WAIT_FOR_CONNECTION,
                ),
            };
            let Some(rebuilt) = rebuilt else {
                return;
            };
            ide_core::memory::give_back_soon();
            main_soon(move || {
                // A start that came first and found no conversation, as one whose connection was not open yet,
                // takes it as well, as long as no session runs on it.
                if let Some(tab) = MainThreadMarker::new().and_then(|mtm| bound.get(mtm).upgrade())
                    && (tab.parking.deferred.get() || !tab.state.borrow().source().is_live())
                    && tab.state.borrow().thread().entries(&Lane::Main).is_empty()
                {
                    tab.absorb(rebuilt, &[Change::Cleared]);
                }
            });
        });
        if spawned.is_err() {
            tab.launcher.start(tab);
        }
    }

    /// Starts the CLI of a restored tab that waited for it, once the tab is in front and, in a remote workspace, its
    /// connection is open; the connection wakes it again when it opens.
    pub(crate) fn wake_deferred(&self, tab: &AgentTab) {
        if self.deferred.get() && tab.is_shown() && !term_remote::registry::waits_for_connection(&tab.cwd) {
            tab.launcher.start(tab);
        }
    }

    /// Keeps the queued prompt until the old process has exited, then uses the usual Claude resume path; a restored
    /// tab that waited starts right away.
    pub(super) fn resume(&self, tab: &AgentTab) {
        if tab.state.borrow().queue().is_empty() {
            return;
        }
        let Some(process) = self.process.get() else {
            if self.deferred.get() && !term_remote::registry::waits_for_connection(&tab.cwd) {
                tab.launcher.start(tab);
            }
            return;
        };
        if Supervisor::global().wait(process, Duration::ZERO).is_some() {
            tab.launcher.start(tab);
        } else if !self.waking.replace(true) {
            main_after(
                WAKE_CHECK,
                self.callback(tab, |tab| {
                    tab.parking.waking.set(false);
                    tab.parking.resume(tab);
                }),
            );
        }
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
