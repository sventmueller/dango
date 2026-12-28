//! Starting a session in the window of a panel, and what its console says until the session came or did not.

use std::time::Duration;

use ide_core::explain::Explained;
use ide_dap::persisted::ConsoleKind;
use ide_dap::{Event, Session};
use ide_ui_common::util::main_soon;
use ide_ui_common::workbench::Inspector;
use objc2::DefinedClass;
use objc2::runtime::ProtocolObject;
use splat_i18n::{t, tf};

use super::model::session::{Origin, Session as Shown};
use super::panel::DebugPanel;
use super::start::{Ended, PENDING, Start};
use super::there::Place;

/// Where a session's events go, on the thread its adapter reports on.
pub(super) type Events = Box<dyn Fn(ide_dap::SessionId, Event) + Send + Sync>;

/// How long a start may go unanswered before the panel says it waits, as for macOS's Developer Tools Access.
const ANSWER_WAIT: Duration = Duration::from_secs(2);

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
        panel.ivars().agents.launches();
        let cancel = self.begin(&name, origin);
        let console = panel
            .ivars()
            .consoles
            .for_start(ProtocolObject::from_ref(panel), &controller, &name);
        console.push(ConsoleKind::Note, &tf("„{}“ startet …", &[&name]));
        panel.model().started(Shown::new(PENDING, name.clone(), origin));
        controller.show_inspector(true);
        let (handle, setup) = (panel.handle(), panel.setup());
        let given = setup.clone();
        let started = ide_ui_common::util::spawn("debug-start", move || {
            let mut line = |text: &str| {
                let (panel, text) = (handle.clone(), format!("{text}\n"));
                main_soon(move || panel.with(|p| p.starts().note(p, &text)));
            };
            let reports = handle.clone();
            let events: Events = Box::new(move |session, event| {
                let panel = reports.clone();
                main_soon(move || panel.with(|p| p.event(session.get(), event)));
            });
            let result = run(setup, &cancel, &mut line, events);
            main_soon(move || handle.with(|p| p.starts().came(p, result, &given)));
        });
        if started.is_err() {
            self.came(
                panel,
                Err(Explained(t("Der Debugger konnte nicht starten.").to_string())),
                &ide_dap::Setup::default(),
            );
        }
        panel.refresh();
    }

    /// The adapter has been asked to start the program, after any build: from now on a start without an answer
    /// waits for something else, such as macOS.
    pub(crate) fn adapter_asked(&self, panel: &DebugPanel) {
        let (panel, start) = (panel.handle(), self.number());
        ide_ui_common::util::main_after(ANSWER_WAIT, move || panel.with(|p| p.starts().check_answer(p, start)));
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

    /// The start ended: the session, which got the breakpoints `given` before any build, runs, or the console says why
    /// it did not.
    fn came(&self, panel: &DebugPanel, result: Result<Session, Explained>, given: &ide_dap::Setup) {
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
                panel.catch_up(id, given);
                if let Some(console) = panel.ivars().consoles.waiting() {
                    console.session.set(Some(id));
                }
            }
            Err(Explained(why)) => {
                panel.ivars().agents.failed(&why);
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
