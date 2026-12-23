//! The start under way: a session has been asked for and has not come yet, for as long as a build or macOS takes. The
//! user may stop it meanwhile; the session that still comes then stops at once.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use ide_core::explain::Explained;
use ide_dap::persisted::ConsoleKind;
use ide_dap::{Event, Session};
use ide_ui_common::util::main_soon;
use ide_ui_common::workbench::Inspector;
use objc2::DefinedClass;
use splat_i18n::{t, tf};

use super::model::session::{Origin, Session as Shown};
use super::panel::{DebugPanel, with_panel};
use super::there::Place;

/// Where a session's events go, on the thread its adapter reports on.
pub(super) type Events = Box<dyn Fn(ide_dap::SessionId, Event) + Send + Sync>;

/// The number of a session the panel shows while its start has not returned one yet.
pub(super) const PENDING: u64 = 0;

/// How long a start may go unanswered before the panel says it waits, as for macOS's Developer Tools Access.
const ANSWER_WAIT: Duration = Duration::from_secs(2);

/// The one start a window can have under way.
#[derive(Default)]
pub(crate) struct Start {
    under_way: RefCell<Option<UnderWay>>,
    /// Counts the starts, so that a check for an answer finds only the start it was made for.
    count: Cell<u64>,
}

struct UnderWay {
    name: String,
    origin: Origin,
    cancel: ide_lsp::Cancel,
    stopped: bool,
}

/// What became of a start as it ends.
#[derive(Debug, PartialEq)]
pub(crate) struct Ended {
    /// The name and kind of the session it was for.
    pub(crate) session: Option<(String, Origin)>,
    /// The user stopped it before its session came.
    pub(crate) stopped: bool,
}

impl Start {
    /// A session called `name` is being started; what cancels the build it may wait for.
    pub(crate) fn begin(&self, name: &str, origin: Origin) -> ide_lsp::Cancel {
        let cancel = ide_lsp::Cancel::new();
        *self.under_way.borrow_mut() = Some(UnderWay {
            name: name.to_string(),
            origin,
            cancel: cancel.clone(),
            stopped: false,
        });
        self.count.set(self.count.get() + 1);
        cancel
    }

    pub(crate) fn is_under_way(&self) -> bool {
        self.under_way.borrow().is_some()
    }

    /// The name and kind of the session being started, for its first events.
    pub(crate) fn session(&self) -> Option<(String, Origin)> {
        self.under_way
            .borrow()
            .as_ref()
            .map(|start| (start.name.clone(), start.origin))
    }

    /// The number of the last start.
    pub(crate) fn number(&self) -> u64 {
        self.count.get()
    }

    /// Cancels the build, and has the session that still comes stopped.
    pub(crate) fn stop(&self) {
        let cancel = self.under_way.borrow_mut().as_mut().map(|start| {
            start.stopped = true;
            start.cancel.clone()
        });
        if let Some(cancel) = cancel {
            cancel.cancel();
        }
    }

    /// The session came, or it is known why it did not: the next one can start.
    pub(crate) fn end(&self) -> Ended {
        let start = self.under_way.borrow_mut().take();
        Ended {
            stopped: start.as_ref().is_some_and(|start| start.stopped),
            session: start.map(|start| (start.name, start.origin)),
        }
    }
}

/// Starting a session in the window of `panel`.
impl Start {
    /// Whether a session can start now: where sessions are allowed, while no other is being started.
    pub(crate) fn can_start(&self, panel: &DebugPanel) -> bool {
        Place::of(panel).allowed() && !self.is_under_way()
    }

    /// Starts a session named `name` with `run`, off the main thread: it gets the breakpoints, a way to cancel, where
    /// to report progress, and the callback for the session's events, and returns the session or why it did not start.
    pub(crate) fn launch(
        &self,
        panel: &DebugPanel,
        name: String,
        origin: Origin,
        run: impl FnOnce(ide_dap::Setup, &ide_lsp::Cancel, &mut dyn FnMut(&str), Events) -> Result<Session, Explained>
        + Send
        + 'static,
    ) {
        if !self.can_start(panel) {
            if Place::of(panel).is_remote() && !Place::of(panel).allowed() {
                panel.tell(t(
                    "Debuggen startet Programme auf dem Server und geht erst, wenn du dort Ausführen erlaubst.",
                ));
            } else if !Place::of(panel).allowed() {
                panel.tell(t(
                    "Debuggen startet Programme des Ordners und geht erst, wenn du ihm vertraust.",
                ));
            }
            return;
        }
        let Some(controller) = panel.controller() else {
            return;
        };
        let cancel = self.begin(&name, origin);
        let console = panel.ivars().consoles.for_start(panel, &controller, &name);
        console.push(ConsoleKind::Note, &tf("„{}“ startet …", &[&name]));
        panel.model().started(Shown::new(PENDING, name.clone(), origin));
        controller.show_inspector(true);
        let (id, setup) = (panel.id(), panel.setup());
        let started = ide_ui_common::util::spawn("debug-start", move || {
            let mut line = |text: &str| {
                let text = format!("{text}\n");
                main_soon(move || with_panel(id, |p| p.starts().note(p, &text)));
            };
            let events: Events = Box::new(move |session, event| {
                main_soon(move || with_panel(id, |p| p.event(session.get(), event)));
            });
            let result = run(setup, &cancel, &mut line, events);
            main_soon(move || with_panel(id, |p| p.starts().came(p, result)));
        });
        if started.is_err() {
            self.came(
                panel,
                Err(Explained(t("Der Debugger konnte nicht starten.").to_string())),
            );
        }
        panel.refresh();
    }

    /// The adapter has been asked to start the program, after any build: from now on a start without an answer
    /// waits for something else, such as macOS.
    pub(crate) fn adapter_asked(&self, panel: &DebugPanel) {
        let (id, start) = (panel.id(), self.number());
        ide_ui_common::util::main_after(ANSWER_WAIT, move || {
            with_panel(id, |p| p.starts().check_answer(p, start))
        });
    }

    /// The start has gone unanswered for a while: the panel and the console say the session waits, as when macOS
    /// asks for the password before a debugger may take control of a program, and Stop stays at hand.
    fn check_answer(&self, panel: &DebugPanel, start: u64) {
        if self.number() != start {
            return;
        }
        let waiting: Vec<u64> = {
            let mut model = panel.model();
            let ids: Vec<u64> = model.sessions.iter().map(|s| s.id).collect();
            ids.into_iter().filter(|id| model.still_starting(*id)).collect()
        };
        for id in waiting {
            let console = panel.console_for(id).or_else(|| panel.ivars().consoles.waiting());
            if let Some(console) = console {
                console.push(
                    ConsoleKind::Note,
                    &format!(
                        "{}\n{}\n",
                        t("Wartet auf Freigabe durch macOS …"),
                        t("Erscheint keine Passwortabfrage von macOS, erlaube Debugger einmal im Terminal mit „sudo DevToolsSecurity -enable“, oder brich mit Stopp ab. Nach zehn Minuten gibt der Start von selbst auf."),
                    ),
                );
            }
        }
        panel.refresh();
    }

    /// Stop on a session whose start has not returned yet: a build is cancelled, and a session that still comes is
    /// stopped as soon as it does.
    pub(crate) fn stop_pending(&self, panel: &DebugPanel, id: u64) {
        self.stop();
        panel.model().ended(id, None, None);
        panel.refresh();
    }

    fn note(&self, panel: &DebugPanel, text: &str) {
        if let Some(console) = panel.ivars().consoles.waiting() {
            console.push(ConsoleKind::Output, text);
        }
    }

    /// The start ended: the session runs, or the console says why it did not.
    fn came(&self, panel: &DebugPanel, result: Result<Session, Explained>) {
        let Ended {
            session: asked,
            stopped,
        } = self.end();
        match result {
            Ok(session) if stopped => {
                session.stop();
                panel.register(session, None, "", Origin::Launched);
            }
            Ok(session) => {
                let id = session.id().get();
                let (name, origin) = asked.unwrap_or_else(|| (session.name().to_string(), Origin::Launched));
                panel.register(session, None, &name, origin);
                if let Some(console) = panel.ivars().consoles.waiting() {
                    console.session.set(Some(id));
                }
            }
            Err(Explained(why)) => {
                panel.model().ended(PENDING, None, (!stopped).then(|| why.clone()));
                if let Some(console) = panel.ivars().consoles.waiting() {
                    console.finish(&why);
                }
                if !stopped {
                    panel.tell(&why);
                }
            }
        }
        panel.refresh();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_stopped_before_its_session_came_says_so_once() {
        let start = Start::default();
        let cancel = start.begin("app", Origin::Launched);
        assert!(start.is_under_way() && !cancel.is_cancelled());
        start.stop();
        assert!(cancel.is_cancelled() && start.is_under_way());
        let session = Some(("app".to_string(), Origin::Launched));
        assert_eq!(start.end(), Ended { session, stopped: true });
        start.begin("next", Origin::Attached);
        assert!(!start.end().stopped);
    }

    #[test]
    fn a_check_made_for_an_earlier_start_finds_another_number() {
        let start = Start::default();
        start.begin("app", Origin::Launched);
        let first = start.number();
        start.end();
        assert_eq!(start.number(), first);
        start.begin("app", Origin::Launched);
        assert_ne!(start.number(), first);
    }
}
