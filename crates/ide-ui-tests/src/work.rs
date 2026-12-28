//! What the panel does of the steps its flow asks for, none of it holding up the main thread: tools are found and
//! runs started on the disk lane, a run's output is read on a worker, and each answer goes back to the flow.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_core::explain::Explained;
use ide_core::lane::Lane;
use ide_ui_common::util::{main_after, main_soon};
use objc2::{DefinedClass, MainThreadMarker};
use splat_i18n::t;

use crate::coverage::Pending;
use crate::flow::{Event, Start, Step};
use crate::gutter;
use crate::panel::{TestsPanel, login_path};
use crate::run;
use crate::scratch::Scratch;

/// How often a running tool's output is read again.
const POLL: Duration = Duration::from_millis(300);

impl TestsPanel {
    /// Hands `event` to the flow and carries out what follows from it.
    pub(crate) fn tell(&self, event: Event) {
        let steps = self.ivars().flow.borrow_mut().on(event, self);
        for step in steps {
            self.carry_out(step);
        }
        self.ivars().agents.waiting.look(self);
    }

    fn carry_out(&self, step: Step) {
        match step {
            Step::FindTools => self.find_tools(),
            Step::ReadSources(tool, folder) => self.ask(
                &ide_core::lane::DISK,
                move || tool.from_source(&folder),
                move |tests| Event::SourcesRead(tool, tests.unwrap_or_default()),
            ),
            Step::Start(start) => self.start(start),
            Step::StopProcess(process) => run::stop(process),
            Step::PollLater => {
                let panel = self.handle();
                main_after(POLL, move || panel.with(|panel| panel.tell(Event::PollDue)));
            }
            Step::Poll(looks) => self.ask(
                &ide_core::lane::WORK,
                move || looks.into_iter().map(run::look).collect::<Vec<_>>(),
                |polled| Event::Polled(polled.unwrap_or_default()),
            ),
            Step::ReadReport {
                generation,
                pending,
                text,
                scratch,
            } => self.read_report(generation, pending, text, scratch),
            Step::AskRunThere => {
                if let Some(remote) = self.ivars().folder.remote() {
                    remote.ask_run_there();
                }
            }
            Step::Say(text) => self.say(&text),
            Step::Show => self.show(),
            Step::MarksChanged => gutter::marks_changed(self),
            Step::ToolsChanged => self.coverage_tools_found(),
            Step::CoverageChanged => self.coverage_changed(),
        }
    }

    /// Runs `work` on `lane` and tells the flow what `event` makes of its answer, `None` where the work was lost or
    /// the lane took no more.
    fn ask<A: Send + 'static>(
        &self,
        lane: &'static Lane,
        work: impl FnOnce() -> A + Send + 'static,
        event: impl FnOnce(Option<A>) -> Event + Send + 'static,
    ) {
        let panel = self.handle();
        let event = Arc::new(Mutex::new(Some(event)));
        let answered = event.clone();
        let queued = lane.ask(work, move |answer| {
            main_soon(move || {
                let event = answered.lock_ignoring_poison().take();
                panel.with(|panel| {
                    if let Some(event) = event {
                        panel.tell(event(answer));
                    }
                });
            });
        });
        if queued.is_err()
            && let Some(event) = event.lock_ignoring_poison().take()
        {
            self.tell(event(None));
        }
    }

    fn find_tools(&self) {
        // The programs a remote workspace has are on its server's PATH, which no folder of this Mac shows.
        let path = login_path().filter(|_| self.ivars().folder.remote().is_none());
        let root = self.root().to_path_buf();
        self.ask(
            &ide_core::lane::DISK,
            move || ide_test::tools(&root, path.as_deref()),
            |tools| {
                if tools.is_none() {
                    ide_ui_common::diag::report("finding the folder's test tools", "the disk lane lost the search");
                }
                Event::ToolsFound(tools)
            },
        );
    }

    /// The list and the editors' marks show the coverage as it is now.
    fn coverage_changed(&self) {
        let rows = self.flow().coverage.rows(self.root());
        self.ivars().coverage.list.show(rows);
        gutter::coverage_changed(self);
    }

    fn start(&self, start: Start) {
        let Start {
            key,
            command,
            label,
            listing,
            fetch,
            cancel,
        } = start;
        let panel = self.handle();
        let env = ide_ui_common::workspace_host::try_environment(Duration::ZERO).unwrap_or_default();
        let there = self.there();
        let root = self.root().to_path_buf();
        let covered = panel.clone();
        let fetch = fetch.map(|report| run::Fetch {
            report: report.to_string_lossy().into_owned(),
            arrived: Box::new(move |key, text| {
                main_soon(move || {
                    covered.with(|panel| panel.tell(Event::CoverageArrived(key, text)));
                });
            }),
        });
        let work = move || match &there {
            _ if cancel.is_cancelled() => None,
            Some(there) => Some(run::start_there(key, &command, there, &label, listing, fetch)),
            None => {
                let env = project_environment(&root, env, &cancel);
                (!cancel.is_cancelled()).then(|| run::start(key, &command, &env, &label, listing))
            }
        };
        let work = Arc::new(Mutex::new(Some(work)));
        let queued = {
            let work = work.clone();
            ide_core::lane::DISK.ask(
                move || work.lock_ignoring_poison().take().and_then(|start| start()),
                move |started| {
                    main_soon(move || {
                        let mut started = started.flatten();
                        panel.with(|panel| panel.tell(Event::Started(key, started.take().map(Box::new))));
                        // The window closed while the run started.
                        if let Some(Ok(running)) = started {
                            run::stop(running.id);
                        }
                    });
                },
            )
        };
        if queued.is_err()
            && let Some(start) = work.lock_ignoring_poison().take()
        {
            self.tell(Event::Started(key, start().map(Box::new)));
        }
    }

    fn read_report(&self, generation: u64, pending: Pending, text: Option<String>, scratch: Option<Scratch>) {
        let Pending {
            tool,
            folder,
            report,
            format,
            ..
        } = pending;
        self.ask(
            &ide_core::lane::DISK,
            move || {
                let _until_read = scratch;
                match text {
                    Some(text) => Ok(ide_test::coverage::read_report(&format, &text, &folder)),
                    None => ide_test::coverage::read_file(&format, &report, &folder),
                }
            },
            move |read| {
                let (coverage, written) = match read {
                    Some(Ok((coverage, written))) => (Ok(coverage), written),
                    Some(Err(error)) => (Err(Explained::of(&error)), BTreeMap::new()),
                    None => {
                        let busy = t("Die App ist gerade ausgelastet. Versuch es gleich noch einmal.");
                        (Err(Explained(busy.to_string())), BTreeMap::new())
                    }
                };
                Event::CoverageRead {
                    generation,
                    tool,
                    coverage,
                    written,
                }
            },
        );
    }
}

/// `login` with what `root`'s direnv or mise files add; evaluating them may take long, so a run the main thread starts,
/// as when the disk lane is full, keeps `login`.
fn project_environment(root: &Path, login: Vec<(String, String)>, cancel: &ide_core::Cancel) -> Vec<(String, String)> {
    if MainThreadMarker::new().is_some() {
        return login;
    }
    let env = ide_ui_common::workspace_host::environment_in(root, Duration::ZERO, Some(cancel));
    if env.is_empty() { login } else { env }
}
