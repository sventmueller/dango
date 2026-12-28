//! What the Tests panel lists, runs and reads, and when (E525): the panel hands in what happened and carries out the
//! [`Step`]s it gets back. The tools are searched for once for everything that waits for them, one poll at a time
//! reads all runs, and what the status line says follows from what is under way.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::SystemTime;

use ide_core::Cancel;
use ide_core::explain::Explained;
use ide_process::{Ending, ProcessId};
use ide_test::board::Board;
use ide_test::coverage::Coverage;
use ide_test::{Scope, Test, Tool};
use splat_i18n::{t, tf};

use crate::coverage::{Pending, Shown};
use crate::model::{listing_refused, run_label, summary, unavailable};
use crate::run::{self, Look, Polled, Running};
use crate::scratch::Scratch;

/// Whether tests may be found and run in the panel's folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    Allowed,
    /// The folder of this Mac is not trusted.
    Untrusted,
    /// The user did not let the remote workspace run programs on its server yet.
    WaitsForServer,
}

/// What the flow asks of its surroundings while it takes an event.
pub(crate) trait Around {
    fn access(&self) -> Access;
    /// Whether the tests run on a remote workspace's server.
    fn is_there(&self) -> bool;
    /// The folder for the files of the run `key`, which no other run uses.
    fn scratch(&self, key: u64) -> PathBuf;
    /// The login shell's PATH.
    fn path(&self) -> Option<String>;
}

pub(crate) enum Event {
    /// List the tests; with `all`, also of the tools that list by building.
    List {
        all: bool,
    },
    /// The panel shows or an editor needs the tests.
    Needed,
    /// The user trusts the folder now.
    Trusted,
    /// The tools of the folder, each with the folder it runs in; `None` where the search was lost.
    ToolsFound(Option<Vec<(Tool, PathBuf)>>),
    /// The sources show these tests of a tool that lists by building.
    SourcesRead(Tool, Vec<Test>),
    Run(Tool, Scope),
    RunAll,
    Rerun,
    RunCoverage,
    /// The start with this key ended: with a run, an error, or `None` where it was cancelled.
    Started(u64, Option<Box<std::io::Result<Running>>>),
    PollDue,
    Polled(Vec<Polled>),
    Stop,
    FailedOnly(bool),
    CoverageShown(bool),
    /// The coverage report of the run with this key came back from the server.
    CoverageArrived(u64, String),
    /// A report of the runs with coverage counted `generation` was read, with when its files were last written, or
    /// could not be.
    CoverageRead {
        generation: u64,
        tool: Tool,
        coverage: Result<Coverage, Explained>,
        written: BTreeMap<PathBuf, SystemTime>,
    },
    /// The panel goes.
    Closed,
}

/// A run to start, or a listing; its end comes back as [`Event::Started`].
#[derive(Debug)]
pub(crate) struct Start {
    pub(crate) key: u64,
    pub(crate) command: ide_test::Command,
    pub(crate) label: String,
    pub(crate) listing: bool,
    /// The coverage report on the server that comes back with the run.
    pub(crate) fetch: Option<PathBuf>,
    pub(crate) cancel: Cancel,
}

pub(crate) enum Step {
    FindTools,
    /// Read the tests of the tool from the sources in the folder.
    ReadSources(Tool, PathBuf),
    Start(Start),
    StopProcess(ProcessId),
    /// Come back with [`Event::PollDue`] after a while.
    PollLater,
    Poll(Vec<Look>),
    /// Read a coverage report: the text where it came back from a server, else its file.
    ReadReport {
        generation: u64,
        pending: Pending,
        text: Option<String>,
        /// The run's folder on this Mac, which holds the file.
        scratch: Option<Scratch>,
    },
    /// Ask the user to let the workspace run programs on its server.
    AskRunThere,
    Say(String),
    Show,
    /// The editors' marks no longer show the board.
    MarksChanged,
    ToolsChanged,
    CoverageChanged,
}

/// What waits for the search for the folder's tools.
#[derive(Debug, Clone, Copy, Default)]
struct Wants {
    /// List also the tools that list by building.
    all: bool,
    run: bool,
    coverage: bool,
}

struct Starting {
    tool: Tool,
    listing: bool,
    cancelled: bool,
}

/// What happened since the panel last had nothing under way.
#[derive(Default)]
struct Round {
    listed: bool,
    ran: bool,
    /// The first run that did not start or whose results could not be read.
    problem: Option<String>,
    /// The first listing that failed.
    refused: Option<String>,
}

#[derive(Default)]
pub(crate) struct Flow {
    /// The panel's folder.
    root: PathBuf,
    pub(crate) board: Board,
    pub(crate) coverage: Shown,
    /// The tools found, each with the folder it runs in.
    tools: Vec<(Tool, PathBuf)>,
    /// Whether the last search for the folder's tools found none.
    found_none: bool,
    /// What waits for the search under way.
    finding: Option<Wants>,
    /// Whether the folder's tests were listed, which waits until the panel shows or an editor needs them.
    listed: bool,
    next_key: u64,
    starts: BTreeMap<u64, Starting>,
    /// The folder on this Mac of each run that starts or goes.
    scratches: BTreeMap<u64, Scratch>,
    cancel: Cancel,
    runs: Vec<(Tool, Running)>,
    /// Whether a poll is planned or on the worker.
    polling: bool,
    round: Round,
    /// The board's revision the editors' marks were last shown for.
    marked: Option<u64>,
    /// What the run that ended last printed.
    output: String,
    /// How many tools' tests are read from the sources now.
    reading: usize,
    /// The first run of the last round that did not start or whose results could not be read.
    problem: Option<String>,
}

impl Flow {
    pub(crate) fn new(root: PathBuf) -> Flow {
        Flow {
            root,
            ..Flow::default()
        }
    }

    /// Takes `event`; what the panel is to do now, in this order.
    pub(crate) fn on(&mut self, event: Event, around: &dyn Around) -> Vec<Step> {
        let mut steps = Vec::new();
        let out = &mut steps;
        match event {
            Event::List { all } => self.list(all, around, out),
            Event::Needed if !self.listed => self.list(false, around, out),
            Event::Trusted if self.listed => self.list(false, around, out),
            Event::Needed | Event::Trusted => {}
            Event::ToolsFound(tools) => self.tools_found(tools, around, out),
            Event::SourcesRead(tool, tests) => {
                self.reading = self.reading.saturating_sub(1);
                self.board.guessed(tool, tests);
                out.extend([Step::Show, Step::MarksChanged]);
            }
            Event::Run(tool, scope) => self.run(tool, scope, around, out),
            Event::RunAll => self.run_all(around, out),
            Event::Rerun => match self.board.last_run.clone() {
                Some((tool, scope)) => self.run(tool, scope, around, out),
                None => self.run_all(around, out),
            },
            Event::RunCoverage => self.run_coverage(around, out),
            Event::Started(key, started) => self.started(key, started, out),
            Event::PollDue => self.poll(out),
            Event::Polled(answers) => self.polled(answers, out),
            Event::Stop => self.stop(out),
            Event::FailedOnly(on) => {
                self.board.failed_only = on;
                out.push(Step::Show);
            }
            Event::CoverageShown(shown) => {
                self.coverage.hidden = !shown;
                out.push(Step::CoverageChanged);
            }
            Event::CoverageArrived(key, text) => {
                if let Some(pending) = self.coverage.ended(key) {
                    out.push(self.read_report(pending, Some(text), None));
                }
            }
            Event::CoverageRead {
                generation,
                tool,
                coverage,
                written,
            } => self.coverage_read(generation, tool, &coverage, written, out),
            Event::Closed => self.stop(out),
        }
        steps
    }

    pub(crate) fn tools(&self) -> &[(Tool, PathBuf)] {
        &self.tools
    }

    /// The folder `tool` runs in: where its files are, the panel's folder until the tools are found.
    pub(crate) fn folder(&self, tool: Tool) -> PathBuf {
        let found = self.tools.iter().find(|(found, _)| *found == tool);
        found.map_or_else(|| self.root.clone(), |(_, folder)| folder.clone())
    }

    /// Whether there is anything to show in the tree.
    pub(crate) fn is_known(&self) -> bool {
        self.board.last_run.is_some() || !self.board.entries().is_empty()
    }

    pub(crate) fn found_none(&self) -> bool {
        self.found_none
    }

    /// Whether tests run, as against a listing.
    pub(crate) fn is_running(&self) -> bool {
        self.runs.iter().any(|(_, running)| !running.listing)
    }

    /// Whether the tests are still being looked for or listed.
    pub(crate) fn is_listing(&self) -> bool {
        self.finding.is_some()
            || self.reading > 0
            || self.starts.values().any(|start| start.listing)
            || self.runs.iter().any(|(_, running)| running.listing)
    }

    /// Whether tests run or are about to.
    pub(crate) fn is_testing(&self) -> bool {
        self.is_running()
            || self.starts.values().any(|start| !start.listing)
            || self.finding.is_some_and(|wants| wants.run || wants.coverage)
    }

    /// Why a run of the last round did not start or could not be read.
    pub(crate) fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    pub(crate) fn output(&self) -> &str {
        &self.output
    }

    /// Whether anything runs or starts, listings too.
    #[cfg(feature = "selftest")]
    pub(crate) fn is_busy(&self) -> bool {
        !self.runs.is_empty() || !self.starts.is_empty()
    }

    /// Whether tests may run; otherwise it says why not, and asks for it where the user `asks` to run.
    fn may_run(around: &dyn Around, asks: bool, out: &mut Vec<Step>) -> bool {
        match around.access() {
            Access::Allowed => return true,
            Access::Untrusted => out.push(Step::Say(t("Tests nur in vertrauten Ordnern").into())),
            Access::WaitsForServer => {
                out.push(Step::Say(
                    t("Tests laufen auf dem Server, sobald du das erlaubst").into(),
                ));
                if asks {
                    out.push(Step::AskRunThere);
                }
            }
        }
        false
    }

    fn list(&mut self, all: bool, around: &dyn Around, out: &mut Vec<Step>) {
        self.listed = true;
        if Self::may_run(around, false, out) {
            self.find(out, |wants| wants.all |= all);
        }
    }

    /// Has the search for the tools serve what `want` asks for, and starts it unless one is under way.
    fn find(&mut self, out: &mut Vec<Step>, want: impl FnOnce(&mut Wants)) {
        if self.finding.is_none() {
            out.push(Step::FindTools);
        }
        want(self.finding.get_or_insert_default());
    }

    fn tools_found(&mut self, tools: Option<Vec<(Tool, PathBuf)>>, around: &dyn Around, out: &mut Vec<Step>) {
        let wants = self.finding.take();
        let Some(tools) = tools else {
            self.listed = false;
            return;
        };
        self.found_none = tools.is_empty();
        self.tools = tools;
        out.push(Step::ToolsChanged);
        let Some(wants) = wants else { return };
        if !Self::may_run(around, false, out) {
            return;
        }
        self.list_found(wants.all, around, out);
        if wants.run {
            self.run_found(around, out);
        }
        if wants.coverage {
            self.start_coverage(around, out);
        }
    }

    /// Lists the tests of the tools found; with `all`, also those that list by building.
    fn list_found(&mut self, all: bool, around: &dyn Around, out: &mut Vec<Step>) {
        if self.tools.is_empty() {
            out.extend([Step::Say(String::new()), Step::Show]);
            return;
        }
        for (tool, folder) in self.tools.clone() {
            if tool.lists_by_building() && !all {
                self.reading += 1;
                out.push(Step::ReadSources(tool, folder));
            } else {
                let scratch = around.scratch(self.next_key);
                let command = tool.list(&folder, &scratch);
                let key = self.start(tool, command, true, None, out);
                self.keep(key, scratch, around);
            }
        }
        out.push(Step::Show);
        if !all && self.tools.iter().all(|(tool, _)| tool.lists_by_building()) {
            out.push(Step::Say(t("Auflisten baut das Projekt; dafür ↻ drücken").into()));
        }
    }

    fn run(&mut self, tool: Tool, scope: Scope, around: &dyn Around, out: &mut Vec<Step>) {
        if !Self::may_run(around, true, out) {
            return;
        }
        self.run_in(tool, &scope, around, out);
        out.push(Step::Show);
    }

    fn run_in(&mut self, tool: Tool, scope: &Scope, around: &dyn Around, out: &mut Vec<Step>) {
        let scratch = around.scratch(self.next_key);
        let command = tool.run(&self.folder(tool), scope, Some(&scratch));
        self.board.started(tool, scope);
        let key = self.start(tool, command, false, None, out);
        self.keep(key, scratch, around);
    }

    /// Holds the folder `scratch` of the run `key` until the run ended; one on a server goes with the run there.
    fn keep(&mut self, key: u64, scratch: PathBuf, around: &dyn Around) {
        if !around.is_there() {
            self.scratches.insert(key, Scratch::new(scratch));
        }
    }

    fn run_all(&mut self, around: &dyn Around, out: &mut Vec<Step>) {
        if !Self::may_run(around, true, out) {
            return;
        }
        if self.tools.is_empty() {
            self.listed = true;
            self.find(out, |wants| wants.run = true);
        } else {
            self.run_found(around, out);
        }
    }

    fn run_found(&mut self, around: &dyn Around, out: &mut Vec<Step>) {
        for (tool, _) in self.tools.clone() {
            self.run_in(tool, &Scope::All, around, out);
        }
        out.push(Step::Show);
    }

    /// Has `command` of `tool` started; the key of the run.
    fn start(
        &mut self,
        tool: Tool,
        command: ide_test::Command,
        listing: bool,
        fetch: Option<PathBuf>,
        out: &mut Vec<Step>,
    ) -> u64 {
        let key = self.next_key;
        self.next_key += 1;
        self.starts.insert(
            key,
            Starting {
                tool,
                listing,
                cancelled: false,
            },
        );
        out.push(Step::Start(Start {
            key,
            command,
            label: run_label(tool, listing),
            listing,
            fetch,
            cancel: self.cancel.clone(),
        }));
        key
    }

    fn started(&mut self, key: u64, started: Option<Box<std::io::Result<Running>>>, out: &mut Vec<Step>) {
        let Some(start) = self.starts.remove(&key) else {
            if let Some(Ok(running)) = started.as_deref() {
                out.push(Step::StopProcess(running.id));
            }
            return;
        };
        match started.map(|started| *started) {
            Some(Ok(mut running)) => {
                if start.cancelled {
                    running.stopped = true;
                    out.push(Step::StopProcess(running.id));
                }
                self.runs.push((start.tool, running));
                if start.listing {
                    self.round.listed = true;
                } else {
                    self.round.ran = true;
                }
                out.push(Step::Say(run_label(start.tool, start.listing)));
                self.poll_later(out);
            }
            failed => {
                self.scratches.remove(&key);
                if !start.listing {
                    self.board.finished(start.tool, false);
                }
                self.coverage.not_started(key);
                self.say_coverage_notes(out);
                if let Some(Err(error)) = failed {
                    let said = tf("{} startet nicht: {}", &[start.tool.name(), &error.to_string()]);
                    self.round.problem.get_or_insert(said);
                }
                self.say_where_it_stands(out);
            }
        }
        out.push(Step::Show);
    }

    fn cancel_starts(&mut self) {
        std::mem::replace(&mut self.cancel, Cancel::new()).cancel();
        for start in self.starts.values_mut() {
            start.cancelled = true;
        }
    }

    fn stop(&mut self, out: &mut Vec<Step>) {
        self.cancel_starts();
        for (_, running) in &mut self.runs {
            running.stopped = true;
            out.push(Step::StopProcess(running.id));
        }
    }

    fn poll_later(&mut self, out: &mut Vec<Step>) {
        if !self.runs.is_empty() && !std::mem::replace(&mut self.polling, true) {
            out.push(Step::PollLater);
        }
    }

    fn poll(&mut self, out: &mut Vec<Step>) {
        let folders: Vec<PathBuf> = self.runs.iter().map(|(tool, _)| self.folder(*tool)).collect();
        let runs = self.runs.iter_mut().zip(&folders);
        let looks = runs.filter_map(|((tool, running), folder)| running.look(*tool, folder));
        out.push(Step::Poll(looks.collect()));
    }

    fn polled(&mut self, answers: Vec<Polled>, out: &mut Vec<Step>) {
        self.polling = false;
        let mut ended = Vec::new();
        for answer in answers {
            ended.extend(self.take(answer));
        }
        // A look that was lost reads its run again from the start.
        for (_, running) in self.runs.iter_mut().filter(|(_, r)| r.progress.is_none()) {
            running.progress = Some(run::Progress::default());
            running.reports.clear();
            running.applied = None;
        }
        out.push(Step::Show);
        for key in ended {
            // A report on a server comes back on its own.
            if self.coverage.comes_back(key) {
                continue;
            }
            let scratch = self.scratches.remove(&key);
            if let Some(pending) = self.coverage.ended(key) {
                out.push(self.read_report(pending, None, scratch));
            }
        }
        let revision = self.board.revision();
        if self.marked.replace(revision) != Some(revision) {
            out.push(Step::MarksChanged);
        }
        self.say_where_it_stands(out);
        self.poll_later(out);
    }

    /// Takes what the worker read of one run; its key if it ended.
    fn take(&mut self, answer: Polled) -> Option<u64> {
        let at = self.runs.iter().position(|(_, running)| running.key == answer.key)?;
        let (tool, running) = &mut self.runs[at];
        let tool = *tool;
        running.progress = Some(answer.progress);
        if let Some(why) = answer.unread {
            let said = tf("Die Ergebnisse der Tests ließen sich nicht lesen: {}", &[&why]);
            self.round.problem.get_or_insert(said);
        }
        if answer.restarted {
            running.reports.clear();
            running.applied = None;
        }
        if let Some(tests) = answer.tests {
            self.board.listed(tool, tests);
        } else if !running.listing {
            let reports = run::outcomes(running, answer.reports);
            apply(&mut self.board, tool, running, reports);
        }
        let ending = answer.ending?;
        if !running.listing {
            self.board.finished(tool, matches!(ending, Ending::Code(_)));
        } else if !matches!(ending, Ending::Code(0)) {
            let refused = listing_refused(tool, answer.output.as_deref());
            self.round.refused.get_or_insert(refused);
        }
        self.output = answer.output.unwrap_or_default();
        self.runs.remove(at);
        Some(answer.key)
    }

    /// Says how the tests under way stand, or once nothing is, how they ended.
    fn say_where_it_stands(&mut self, out: &mut Vec<Step>) {
        let summary = summary(&self.board);
        if self.is_running() || self.starts.values().any(|start| !start.listing) {
            if self.round.ran {
                out.push(Step::Say(tf("Läuft … {}", &[&summary])));
            }
            return;
        }
        if let Some((tool, _)) = self.runs.first() {
            out.push(Step::Say(run_label(*tool, true)));
            return;
        }
        if !self.starts.is_empty() {
            return;
        }
        let round = std::mem::take(&mut self.round);
        if round.ran || round.problem.is_some() {
            self.problem.clone_from(&round.problem);
        }
        let entries = self.board.entries();
        let said = if let Some(problem) = round.problem {
            problem
        } else if round.ran {
            tf("Fertig: {}", &[&summary])
        } else if !round.listed {
            return;
        } else if entries.is_empty() {
            // Without a cause, the hint in the middle of the panel says so already.
            round.refused.unwrap_or_default()
        } else if entries.iter().all(|entry| entry.state == ide_test::State::NotRun) {
            t("Noch keine Tests ausgeführt").into()
        } else {
            tf("Fertig: {}", &[&summary])
        };
        out.push(Step::Say(said));
    }

    /// Runs every test of each tool that can with coverage, after finding the tools where they are not known yet.
    fn run_coverage(&mut self, around: &dyn Around, out: &mut Vec<Step>) {
        if !Self::may_run(around, true, out) {
            return;
        }
        if self.tools.is_empty() {
            self.listed = true;
            self.find(out, |wants| wants.coverage = true);
        } else {
            self.start_coverage(around, out);
        }
    }

    fn start_coverage(&mut self, around: &dyn Around, out: &mut Vec<Step>) {
        let there = around.is_there();
        let path = around.path();
        self.coverage.start(SystemTime::now());
        for (tool, folder) in self.tools.clone() {
            let scratch = around.scratch(self.next_key);
            let plan = if there {
                tool.coverage_there(&folder, &Scope::All, &scratch)
            } else {
                tool.coverage(&folder, &Scope::All, &scratch, path.as_deref())
            };
            match plan {
                Ok(plan) => {
                    self.board.started(tool, &Scope::All);
                    let fetch = there.then(|| plan.report.clone());
                    let key = self.start(tool, plan.command, false, fetch, out);
                    self.keep(key, scratch, around);
                    self.coverage.wait_for(Pending {
                        key,
                        tool,
                        folder,
                        report: plan.report,
                        format: plan.format,
                        there,
                    });
                }
                Err(why) => self.coverage.note(unavailable(tool, why)),
            }
        }
        out.extend([Step::Show, Step::CoverageChanged]);
        self.say_coverage_notes(out);
    }

    fn read_report(&self, pending: Pending, text: Option<String>, scratch: Option<Scratch>) -> Step {
        Step::ReadReport {
            generation: self.coverage.generation(),
            pending,
            text,
            scratch,
        }
    }

    fn coverage_read(
        &mut self,
        generation: u64,
        tool: Tool,
        coverage: &Result<Coverage, Explained>,
        written: BTreeMap<PathBuf, SystemTime>,
        out: &mut Vec<Step>,
    ) {
        if self.coverage.generation() != generation {
            return;
        }
        self.coverage.read();
        self.coverage.wrote(written);
        match coverage {
            Ok(coverage) if coverage.is_empty() => self.coverage.note(match tool.coverage_needs() {
                Some(needs) => tf(
                    "{} schrieb keinen Abdeckungsbericht; dafür braucht es {}.",
                    &[tool.name(), needs],
                ),
                None => tf("{} schrieb keinen Abdeckungsbericht.", &[tool.name()]),
            }),
            Ok(coverage) => self.coverage.took(coverage),
            Err(why) => self.coverage.note(tf(
                "Der Abdeckungsbericht von {} ließ sich nicht lesen: {}",
                &[tool.name(), &why.0],
            )),
        }
        out.push(Step::CoverageChanged);
        self.say_coverage_notes(out);
    }

    fn say_coverage_notes(&mut self, out: &mut Vec<Step>) {
        let notes = self.coverage.notes_if_done();
        if !notes.is_empty() {
            out.push(Step::Say(notes.join(" ")));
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

#[cfg(test)]
mod tests;
