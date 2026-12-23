//! Releases an idle Claude CLI while retaining its conversation and composer in the tab.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use dispatch2::MainThreadBound;
use ide_process::{ProcessId, Supervisor};
use ide_session::SessionId;
use ide_thread::{Change, Lane};
use ide_ui_common::util::{main_after, main_soon};
use objc2::MainThreadMarker;

use crate::Agent;
use crate::driven::Driven;
use crate::tab::AgentTab;
#[cfg(feature = "selftest")]
use ide_agent_host::parking::PARK_AFTER;
use ide_agent_host::parking::{CHECK_AFTER, Quiet};

const WAKE_CHECK: Duration = Duration::from_millis(100);

/// Whether a tab released its idle Claude CLI or waits to start it, and since when it is out of view.
#[derive(Default)]
pub(super) struct Parking {
    hidden: Cell<Quiet>,
    process: Cell<Option<ProcessId>>,
    /// Whether the tab ended its resting session in the server, which has no process here (E291).
    released: Cell<bool>,
    /// Whether a restored tab waits to start its CLI until it comes to the front or gets a prompt.
    deferred: Cell<bool>,
    watching: Cell<bool>,
    waking: Cell<bool>,
    /// Whether the tab's session was lost as its server no longer runs it, as after the server started again, so the
    /// tab starts it again as the server's tab and joins it once the server runs that tab (F1).
    lost: Cell<bool>,
    /// The session the tab rests on while it sleeps in its server (E453).
    asleep: RefCell<Option<crate::Sleeper>>,
}

impl Parking {
    /// The tab is in view, or its session ended: the time out of view starts anew.
    pub(super) fn seen(&self) {
        self.hidden.take();
    }

    /// Whether the session waits to start: parked, or restored and not yet started.
    pub(super) fn waits(&self) -> bool {
        self.deferred.get() || self.is_parked()
    }

    /// Whether the tab released its CLI, here or in the server.
    pub(super) fn is_parked(&self) -> bool {
        self.process.get().is_some() || self.released.get()
    }

    /// The tab's session is to start: a restored tab no longer waits for it.
    pub(super) fn undefer(&self) {
        self.deferred.set(false);
        self.asleep.take();
    }

    /// The tab's session starts: its released CLI is forgotten.
    pub(super) fn unpark(&self) {
        self.process.take();
        self.released.set(false);
        self.lost.set(false);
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
        let tab = MainThreadBound::new(tab.identity.weak(), tab.mtm);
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
            self.hidden.take();
            return;
        }
        self.watch(tab);
        let parkable = self.parkable(tab).and_then(|session| match session.process_id() {
            Some(process) => Some((session, Some(process))),
            None if session.runs_elsewhere() && !self.released.get() => Some((session, None)),
            None => None,
        });
        let mut hidden = self.hidden.get();
        let quiet = hidden.observe(parkable.is_some(), Instant::now());
        self.hidden.set(hidden);
        let (Some((session, process)), Some(since)) = (parkable, quiet) else {
            return;
        };
        let Some(process) = process else {
            return self.release(tab, session);
        };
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

    /// Has the server end the resting session of `tab`, which keeps one that works by then.
    fn release(&self, tab: &AgentTab, session: ide_session::Handle) {
        let Some(own) = tab.state.borrow().source().tab_session().map(Driven::id) else {
            return;
        };
        let done = self.callback(tab, move |tab| tab.parking.let_go(tab, own));
        let _ = ide_core::lane::WORK.ask(
            move || session.release(),
            move |released| {
                if released == Some(true) {
                    main_soon(done);
                }
            },
        );
    }

    /// The server ended `session`: where `tab` still shows it, the next prompt resumes the conversation, one that
    /// waits already at once.
    fn let_go(&self, tab: &AgentTab, session: SessionId) {
        if tab.state.borrow().source().tab_session().map(Driven::id) != Some(session) {
            return;
        }
        tab.persist();
        self.released.set(true);
        let source = tab.state.borrow_mut().end();
        source.end();
        tab.refresh();
        self.resume(tab);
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

    /// Ends the resting session of `tab` with its process `process`, so that the next prompt resumes it.
    fn park(&self, tab: &AgentTab, process: ProcessId, since: Instant) {
        if self.hidden.get().since() != Some(since)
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
    /// front or gets a prompt. Other agents start at once, as does one whose session the registry still runs, such as
    /// the server across the app's quit (E291), unless it sleeps there, when the tab rests on it (E453).
    pub(crate) fn start_parked(&self, tab: &AgentTab) {
        let Some(sessions) = tab.launcher.sessions().cloned() else {
            return self.open_parked(tab);
        };
        let me = tab.identity.weak();
        let asked = sessions.clone();
        sessions.when_ready(Box::new(move || {
            let Some(tab) = me.upgrade() else { return };
            let resume = tab.state.borrow().resume().map(|resume| resume.session.clone());
            match resume {
                Some(resume) if tab.parking.rest(&tab, &*asked, &resume) => {}
                Some(resume) if asked.keeps(&resume) => tab.launcher.start(&tab),
                _ => tab.parking.open_parked(&tab),
            }
        }));
    }

    fn open_parked(&self, tab: &AgentTab) {
        let refused =
            (tab.controller()).is_some_and(|controller| super::tab_trust::refused(tab, &controller).is_some());
        if !matches!(tab.identity.agent(), Agent::Claude) || tab.is_driven() || refused {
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
        if transcript.is_none() && !crate::remote_transcript::is_remote(tab.cwd()) {
            return;
        }
        let bound = MainThreadBound::new(tab.identity.weak(), tab.mtm);
        let thread = tab.snapshot();
        let cwd = tab.cwd().to_path_buf();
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
        if self.deferred.get() && tab.is_shown() && !ide_remote::registry::waits_for_connection(tab.cwd()) {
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
            let waiting = self.deferred.get() || self.released.get();
            if waiting && !ide_remote::registry::waits_for_connection(tab.cwd()) {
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

/// The server no longer runs the session of `tab`, as after it started again (F1): the session ends in the tab, which
/// shows it as resting, and starts again as the server's tab, at once where prompts wait or one's outcome is unclear,
/// else once the tab comes to the front or gets a prompt. A prompt the server took is its own: it keeps it over its
/// restart and sends it in the session it starts again (C2), so it does not go back to the queue to go out twice.
pub(crate) fn lost(tab: &AgentTab) {
    let Some(own) = tab.state.borrow().source().tab_session().cloned() else {
        return;
    };
    tab.persist();
    let waiting = crate::flow::lose(tab, &own);
    tab.parking.released.set(true);
    tab.parking.lost.set(true);
    tab.refresh();
    if crate::flow::starts_now(waiting, tab.is_shown()) {
        tab.launcher.start(tab);
    } else {
        tab.parking.deferred.set(true);
    }
}

/// The server runs the server's tab `tab` shows, as another device started it again: a tab that lost its session
/// joins it now (F1).
pub fn server_tab_runs(tab: &AgentTab) {
    if tab.parking.lost.get() && !tab.state.borrow().source().is_live() {
        tab.launcher.start(tab);
    }
}

mod resting;
#[cfg(feature = "selftest")]
mod selftest_probe;

pub use resting::{server_tab_rests, session_needed, session_rested, session_rests, session_shown};
