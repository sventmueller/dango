//! What the Containers panel does beyond its view: it hands events to its flow, carries out the steps and reads and
//! runs `docker` on workers, whose answers come back to the panel by its id.

use std::panic::AssertUnwindSafe;
use std::time::Duration;

use ide_core::explain::{Explain, Explained};
use ide_ui_common::panel::HeldReload;
use ide_ui_common::util::{main_after, main_soon};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::NSStackView;
use splat_i18n::t;

use crate::docker::{self, DockerError, Purpose};
use crate::flow::{Event, Now, Step};
use crate::host::{host, with_panel};
use crate::model::Origin;
use crate::panel::ContainersPanel;

/// How long a read waits for the login shell's environment, which the app reads once at launch.
const ENVIRONMENT_WAIT: Duration = Duration::from_secs(30);

impl ContainersPanel {
    /// Shows what a scrolling list held back once it comes to rest.
    pub(crate) fn follow_scrolling(&self, page: &NSStackView) {
        let id = self.id();
        HeldReload::watch(page, move || {
            with_panel(id, |panel| {
                let table = panel.ivars().table.borrow().clone();
                if table.is_some_and(|table| panel.ivars().held.catch_up(&table)) {
                    panel.show();
                }
            });
        });
    }

    /// The panel shows: it reads Docker the first time, and again if a retry waited for it.
    pub(crate) fn start(&self) {
        if let Some(remote) = self.remote().filter(|remote| !remote.runs_there()) {
            remote.ask_run_there();
        }
        self.tell(Event::Shown);
    }

    /// Reads Docker once while the panel is hidden, so it opens with its list; watching starts only when it shows.
    pub(crate) fn preload(&self) {
        if self.may_preload() {
            self.tell(Event::Preload);
        }
    }

    /// How things stand outside the panel.
    pub(crate) fn now(&self) -> Now {
        let workspace = ide_ui_common::workbench::workspace_of(self.window());
        let shown = host().shown_panel(workspace) == Some(ide_ui_common::workbench::Panel::Containers);
        Now {
            server: self.remote().map(|remote| remote.target().account()),
            allowed: self.remote().is_none_or(|remote| remote.runs_there()),
            shown,
        }
    }

    /// Hands `event` to the flow and carries out what follows from it.
    pub(crate) fn tell(&self, event: Event) {
        let now = self.now();
        let steps = self.ivars().flow.borrow_mut().on(event, &now);
        self.carry_out(steps);
    }

    pub(crate) fn carry_out(&self, steps: Vec<Step>) {
        let id = self.id();
        for step in steps {
            match step {
                Step::Read(ticket) => {
                    let (source, root) = (self.source(), self.root().to_path_buf());
                    let context = ticket.source().context.clone();
                    ask(
                        "docker-read",
                        id,
                        move || docker::read_all(&source.place(ENVIRONMENT_WAIT), context.as_deref(), &root),
                        move |read| Event::Read(ticket, read),
                    );
                }
                Step::ReadContainers(ticket, context) => {
                    let source = self.source();
                    ask(
                        "docker-ps",
                        id,
                        move || {
                            source
                                .place(ENVIRONMENT_WAIT)
                                .run(&ide_docker::list_containers(&context), Purpose::Read)
                                .map_err(|error| Explained::of(&error))
                        },
                        move |listed| Event::Listed(ticket, listed.and_then(|listed| listed)),
                    );
                }
                Step::Watch { watch, context } => self.watch(watch, &context),
                Step::StopWatching => {
                    if let Some((_, process)) = self.ivars().events.take() {
                        ide_process::Supervisor::global().stop(process, Duration::from_secs(1));
                    }
                }
                Step::After(wait, timer) => {
                    main_after(wait, move || {
                        with_panel(id, |panel| panel.tell(Event::Due(timer)));
                    });
                }
                Step::Show => self.show(),
            }
        }
    }

    /// Starts `docker events` for `context` as number `watch`.
    fn watch(&self, watch: u64, context: &str) {
        let place = self.source().place(Duration::ZERO);
        let id = self.id();
        let started = place.watch(
            &ide_docker::watch_events(context),
            move |line| {
                if ide_docker::event(line).is_some_and(|e| e.changes_listing()) {
                    main_soon(move || {
                        with_panel(id, |panel| panel.tell(Event::Changed(watch)));
                    });
                }
            },
            move |why| {
                main_soon(move || {
                    with_panel(id, |panel| {
                        if panel.ivars().events.get().is_some_and(|(running, _)| running == watch) {
                            panel.ivars().events.set(None);
                        }
                        panel.tell(Event::WatchEnded(watch, why));
                    });
                });
            },
        );
        match started {
            Ok(process) => self.ivars().events.set(Some((watch, process))),
            Err(error) => self.tell(Event::WatchEnded(watch, error.explain())),
        }
    }

    /// Runs `command`, made for what was read from `origin`, and reads Docker again after it; an error shows in an
    /// alert. Nothing runs, and the user hears so, once the panel reads from elsewhere.
    pub(crate) fn run(&self, origin: &Origin, command: ide_docker::Command) {
        if !self.flow().is_from(origin, &self.now()) {
            let why = t("Der Docker-Kontext des Fensters hat inzwischen gewechselt, daher wurde nichts ausgeführt.");
            return ide_ui_common::alert::notice(
                self.mtm(),
                "ideDockerContextChanged",
                t("Docker-Befehl fehlgeschlagen"),
                why,
            );
        }
        let id = self.id();
        let source = self.source();
        let spawned = ide_ui_common::util::spawn("docker-action", move || {
            let outcome = source.place(ENVIRONMENT_WAIT).run(&command, Purpose::Action);
            main_soon(move || {
                if let Err(error) = outcome
                    && let Some(mtm) = MainThreadMarker::new()
                {
                    ide_ui_common::alert::warn(mtm, t("Docker-Befehl fehlgeschlagen"), &error.explain());
                }
                with_panel(id, |panel| panel.tell(Event::Refresh));
            });
        });
        if let Err(error) = spawned {
            ide_ui_common::alert::warn(self.mtm(), t("Docker-Befehl fehlgeschlagen"), &error.explain());
        }
    }
}

/// Runs `work` on a thread called `name` and tells the panel `id` the event its result makes, or why there is none.
fn ask<T: Send + 'static>(
    name: &str,
    id: u64,
    work: impl FnOnce() -> T + Send + 'static,
    event: impl FnOnce(Result<T, Explained>) -> Event + Send + 'static,
) {
    let started = ide_ui_common::util::spawn_with(name, event, move |event| {
        ide_core::priority::set_qos(ide_core::priority::Qos::Utility);
        let done =
            std::panic::catch_unwind(AssertUnwindSafe(work)).map_err(|_| Explained::of(&DockerError::Incomplete));
        main_soon(move || with_panel(id, |panel| panel.tell(event(done))));
    });
    if let Err((event, why)) = started {
        // Told in a turn of its own, as the step that asked is still being carried out.
        main_soon(move || with_panel(id, |panel| panel.tell(event(Err(why)))));
    }
}

/// The login shell's environment, waiting up to `wait` for it, with `path` as its PATH if given.
fn environment(path: Option<String>, wait: Duration) -> Vec<(String, String)> {
    let mut env = ide_ui_common::workspace_host::environment(wait);
    if let Some(path) = path {
        env.retain(|(k, _)| k != "PATH");
        env.push(("PATH".into(), path));
    }
    env
}

/// Where `docker` runs, taken on the main thread and made a [`docker::Place`] on a worker.
enum Source {
    /// On this Mac, with this PATH in place of the login shell's where given.
    Here(Option<String>),
    There(docker::Place),
}

impl Source {
    fn place(self, wait: Duration) -> docker::Place {
        match self {
            Source::Here(path) => docker::Place::Here(environment(path, wait)),
            Source::There(place) => place,
        }
    }
}

impl ContainersPanel {
    fn source(&self) -> Source {
        match self.remote() {
            Some(remote) => Source::There(docker::Place::There {
                mirror: remote.mirror(),
                root: self.root().to_path_buf(),
                path: self.path(),
            }),
            None => Source::Here(self.path()),
        }
    }
}
