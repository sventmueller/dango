//! The panel's runs from start to end, none of it holding up the main thread: tools are found and runs started on
//! the disk lane, and a run's output is read on a worker, which hands back only the reports that changed.

use ide_core::LockIgnoringPoison;

use crate::model::run_label;

use super::*;

impl TestsPanel {
    /// Finds the folder's tools on the disk lane, then hands the panel to `then`.
    pub(super) fn find_tools(&self, then: impl FnOnce(&TestsPanel) + Send + 'static) {
        if !self.may_run(false) {
            return;
        }
        let env = ide_ui_common::workspace_host::try_environment(Duration::ZERO).unwrap_or_default();
        // The programs a remote workspace has are on its server's PATH, which no folder of this Mac shows (E216).
        let path = ide_process::tool::var(&env, "PATH")
            .map(str::to_string)
            .filter(|_| self.ivars().remote.is_none());
        let root = self.root().to_path_buf();
        let id = self.id();
        let then = std::sync::Arc::new(std::sync::Mutex::new(Some(then)));
        let later = then.clone();
        let asked = path.clone();
        let queued = ide_core::lane::DISK.ask(
            move || ide_test::tools(&root, asked.as_deref()),
            move |tools| {
                main_soon(move || {
                    crate::with_panel(id, |panel| {
                        let tools = tools.unwrap_or_default();
                        panel.ivars().found_none.set(tools.is_empty());
                        *panel.ivars().tools.borrow_mut() = tools;
                        panel.coverage_tools_found();
                        if let Some(then) = later.lock_ignoring_poison().take() {
                            then(panel);
                        }
                    });
                });
            },
        );
        if queued.is_err() {
            let tools = ide_test::tools(self.root(), path.as_deref());
            self.ivars().found_none.set(tools.is_empty());
            *self.ivars().tools.borrow_mut() = tools;
            self.coverage_tools_found();
            if let Some(then) = then.lock_ignoring_poison().take() {
                then(self);
            }
        }
    }

    /// Starts `command` of `tool` on the disk lane, a listing without `scope`, and reads it until it ends; the run's
    /// key.
    pub(super) fn launch(
        &self,
        tool: Tool,
        command: ide_test::Command,
        scope: Option<Scope>,
        fetch: Option<run::Fetch>,
    ) -> u64 {
        let env = ide_ui_common::workspace_host::try_environment(Duration::ZERO).unwrap_or_default();
        let listing = scope.is_none();
        let label = run_label(tool, listing);
        let key = self.ivars().next_run.get();
        self.ivars().next_run.set(key + 1);
        let cancel = self.ivars().starting.begin();
        let id = self.id();
        let there = self.there();
        let root = self.root().to_path_buf();
        let start = move || match &there {
            Some(there) => Some(run::start_there(key, &command, there, &label, listing, fetch)),
            None => {
                let env = project_environment(&root, env, &cancel);
                (!cancel.is_cancelled()).then(|| run::start(key, &command, &env, &label, listing))
            }
        };
        let job = std::sync::Arc::new(std::sync::Mutex::new(Some(start)));
        let queued = {
            let job = job.clone();
            ide_core::lane::DISK.ask(
                move || job.lock_ignoring_poison().take().and_then(|start| start()),
                move |started| {
                    main_soon(move || {
                        let mut started = started.flatten();
                        crate::with_panel(id, |panel| panel.started(key, tool, listing, started.take()));
                        // The window closed while the run started.
                        if let Some(Ok(mut running)) = started {
                            run::stop(&mut running);
                        }
                    });
                },
            )
        };
        if queued.is_err()
            && let Some(start) = job.lock_ignoring_poison().take()
        {
            self.started(key, tool, listing, start());
        }
        key
    }

    /// Run `key` of `tool` started, or did not.
    fn started(&self, key: u64, tool: Tool, listing: bool, started: Option<std::io::Result<Running>>) {
        self.ivars().starting.end();
        match started {
            Some(Ok(running)) => {
                self.ivars().runs.borrow_mut().push((tool, running));
                self.say(&run_label(tool, listing));
                self.poll_later(listing);
            }
            Some(Err(error)) => {
                self.ivars().board.borrow_mut().finished(tool, false);
                self.coverage_run_not_started(key);
                self.say(&tf("{} startet nicht: {}", &[tool.name(), &error.to_string()]));
            }
            None => {
                self.ivars().board.borrow_mut().finished(tool, false);
                self.coverage_run_not_started(key);
            }
        }
        self.show();
    }

    pub(super) fn poll_later(&self, listing: bool) {
        if self.ivars().polling.replace(true) {
            return;
        }
        let id = self.id();
        main_after(POLL, move || {
            crate::with_panel(id, |panel| panel.poll(listing));
        });
    }

    /// Reads the runs again on a worker: what each said since the last poll, a listing once it ended.
    fn poll(&self, listing: bool) {
        let folders: Vec<PathBuf> = self
            .ivars()
            .runs
            .borrow()
            .iter()
            .map(|(tool, _)| self.folder(*tool))
            .collect();
        let looks: Vec<run::Look> = self
            .ivars()
            .runs
            .borrow_mut()
            .iter_mut()
            .zip(&folders)
            .filter_map(|((tool, running), folder)| running.look(*tool, folder))
            .collect();
        let id = self.id();
        let queued = ide_core::lane::WORK.ask(
            move || looks.into_iter().map(run::look).collect::<Vec<_>>(),
            move |polled| {
                main_soon(move || {
                    crate::with_panel(id, |panel| panel.polled(listing, polled.unwrap_or_default()));
                });
            },
        );
        if queued.is_err() {
            self.polled(listing, Vec::new());
        }
    }

    /// Takes what the worker read of the runs.
    fn polled(&self, listing: bool, answers: Vec<run::Polled>) {
        self.ivars().polling.set(false);
        let mut unread = None;
        let (still, refused, finished) = {
            let mut runs = self.ivars().runs.borrow_mut();
            let mut board = self.ivars().board.borrow_mut();
            let mut ended = Vec::new();
            let mut refused = Vec::new();
            for answer in answers {
                let Some((tool, running)) = runs.iter_mut().find(|(_, r)| r.key == answer.key) else {
                    continue;
                };
                running.progress = Some(answer.progress);
                unread = unread.or(answer.unread);
                if answer.restarted {
                    running.reports.clear();
                    running.applied = None;
                }
                if let Some(tests) = answer.tests {
                    board.listed(*tool, tests);
                } else if !running.listing {
                    let reports = run::outcomes(running, answer.reports);
                    apply(&mut board, *tool, running, reports);
                }
                if let Some(ending) = answer.ending {
                    if running.listing && !matches!(ending, Ending::Code(0)) {
                        refused.push(listing_refused(*tool, answer.output.as_deref()));
                    }
                    *self.ivars().output.borrow_mut() = answer.output.unwrap_or_default();
                    ended.push((answer.key, matches!(ending, Ending::Code(_))));
                }
            }
            // A look that was lost reads its run again from the start.
            for (_, running) in runs.iter_mut().filter(|(_, r)| r.progress.is_none()) {
                running.progress = Some(run::Progress::default());
                running.reports.clear();
                running.applied = None;
            }
            let finished: Vec<u64> = ended.iter().map(|(key, _)| *key).collect();
            for (key, complete) in ended {
                if let Some(index) = runs.iter().position(|(_, r)| r.key == key) {
                    let (tool, running) = runs.remove(index);
                    if !running.listing {
                        board.finished(tool, complete);
                    }
                }
            }
            (!runs.is_empty() || self.ivars().starting.any(), refused, finished)
        };
        self.show();
        self.coverage_runs_ended(&finished);
        let revision = self.ivars().board.borrow().revision();
        if self.ivars().marked.replace(Some(revision)) != Some(revision) {
            crate::gutter::marks_changed(self);
        }
        let summary = summary(&self.ivars().board.borrow());
        let listed = self.ivars().board.borrow().entries().len();
        if still {
            if !listing {
                self.say(&tf("Läuft … {}", &[&summary]));
            }
            self.poll_later(listing);
        } else if let Some(why) = unread {
            self.say(&tf("Die Ergebnisse der Tests ließen sich nicht lesen: {}", &[&why]));
        } else if let Some(refused) = refused.first().filter(|_| listing && listed == 0) {
            self.say(refused);
        } else if listing
            && self
                .ivars()
                .board
                .borrow()
                .entries()
                .iter()
                .all(|entry| entry.state == ide_test::State::NotRun)
        {
            // Where nothing is listed, the hint in the middle of the panel says so already.
            self.say(if listed == 0 {
                ""
            } else {
                t("Noch keine Tests ausgeführt")
            });
        } else {
            self.say(&tf("Fertig: {}", &[&summary]));
        }
    }
}

/// Gives the board the reports of `running` that `changed`; all of them where the board's entries of `tool` changed
/// otherwise since, as another run, a listing or a start may have overwritten what the run said.
fn apply(board: &mut Board, tool: Tool, running: &mut Running, changed: Vec<(usize, ide_test::Report)>) {
    let current = running.applied == Some(board.tool_revision(tool));
    for (index, report) in &changed {
        if running.reports.len() <= *index {
            running.reports.resize(index + 1, None);
        }
        running.reports[*index] = Some(report.clone());
    }
    let reports = if current {
        changed.into_iter().map(|(_, report)| report).collect()
    } else {
        running.reports.iter().flatten().cloned().collect()
    };
    board.reported(tool, reports);
    running.applied = Some(board.tool_revision(tool));
}

/// What the panel says when `tool` could not list the tests: that, and the last line it printed, which names the cause.
fn listing_refused(tool: Tool, output: Option<&str>) -> String {
    let said = tf("{} konnte die Tests nicht auflisten.", &[tool.name()]);
    match output.and_then(|output| output.lines().map(str::trim).rfind(|line| !line.is_empty())) {
        Some(cause) => format!("{said} {cause}"),
        None => said,
    }
}

/// The runs handed to the disk lane to start, and what stops the project environment they wait for (E376).
#[derive(Default)]
pub(super) struct Starting {
    count: Cell<usize>,
    cancel: RefCell<ide_core::Cancel>,
}

impl Starting {
    /// One more run starts; what stops its environment.
    fn begin(&self) -> ide_core::Cancel {
        self.count.set(self.count.get() + 1);
        self.cancel.borrow().clone()
    }

    fn end(&self) {
        self.count.set(self.count.get().saturating_sub(1));
    }

    pub(super) fn any(&self) -> bool {
        self.count.get() > 0
    }
}

impl TestsPanel {
    /// Stops the project environment the runs waiting to start resolve, as Stop or the window's closing do; those
    /// runs then do not start.
    pub(crate) fn cancel_starts(&self) {
        self.ivars().starting.cancel.replace(ide_core::Cancel::new()).cancel();
    }
}

/// `login` with what `root`'s direnv or mise files add (E376); evaluating them may take long, so a run the main thread
/// starts, as when the disk lane is full, keeps `login`.
fn project_environment(
    root: &std::path::Path,
    login: Vec<(String, String)>,
    cancel: &ide_core::Cancel,
) -> Vec<(String, String)> {
    if objc2::MainThreadMarker::new().is_some() {
        return login;
    }
    let env = ide_ui_common::workspace_host::environment_in(root, Duration::ZERO, Some(cancel));
    if env.is_empty() { login } else { env }
}
