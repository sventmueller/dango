use std::cell::Cell;
use std::sync::{Arc, Mutex};

use proptest::prelude::*;

use super::*;

/// Surroundings the tests set as they need them.
struct Place {
    access: Cell<Access>,
    there: bool,
}

impl Around for Place {
    fn access(&self) -> Access {
        self.access.get()
    }

    fn is_there(&self) -> bool {
        self.there
    }

    fn scratch(&self, key: u64) -> PathBuf {
        format!("/scratch/{key}").into()
    }

    fn path(&self) -> Option<String> {
        None
    }
}

/// A trusted folder of this Mac.
fn here() -> Place {
    Place {
        access: Cell::new(Access::Allowed),
        there: false,
    }
}

/// What the last event asked of the panel.
#[derive(Default)]
struct Done {
    starts: Vec<Start>,
    said: Vec<String>,
    stopped: Vec<ProcessId>,
    looks: Vec<Vec<Look>>,
    reports: Vec<(u64, Pending, Option<String>)>,
    searches: usize,
    planned: usize,
    asked: usize,
    sources: Vec<Tool>,
}

struct World {
    flow: Flow,
    place: Place,
    done: Done,
}

impl World {
    fn new(place: Place) -> World {
        World {
            flow: Flow::new("/p".into()),
            place,
            done: Done::default(),
        }
    }

    /// A folder with `tools`, already found and with nothing under way.
    fn with(tools: &[Tool]) -> World {
        let mut world = World::new(here());
        world.flow.tools = tools.iter().map(|tool| (*tool, "/p".into())).collect();
        world.flow.listed = true;
        world
    }

    fn tell(&mut self, event: Event) -> &mut Done {
        self.done = Done::default();
        let done = &mut self.done;
        for step in self.flow.on(event, &self.place) {
            match step {
                Step::FindTools => done.searches += 1,
                Step::ReadSources(tool, _) => done.sources.push(tool),
                Step::Start(start) => done.starts.push(start),
                Step::StopProcess(id) => done.stopped.push(id),
                Step::PollLater => done.planned += 1,
                Step::Poll(looks) => done.looks.push(looks),
                Step::ReadReport {
                    generation,
                    pending,
                    text,
                    ..
                } => done.reports.push((generation, pending, text)),
                Step::AskRunThere => done.asked += 1,
                Step::Say(text) => done.said.push(text),
                Step::Show | Step::MarksChanged | Step::ToolsChanged | Step::CoverageChanged => {}
            }
        }
        done
    }

    fn started(&mut self, start: &Start) -> &mut Done {
        self.tell(Event::Started(start.key, Some(Box::new(Ok(running(start))))))
    }

    /// The poll that is due finds `answers`, given for the runs' keys.
    fn polled(&mut self, answers: Vec<Polled>) -> &mut Done {
        assert_eq!(self.tell(Event::PollDue).looks.len(), 1);
        self.tell(Event::Polled(answers))
    }

    fn last_said(&self) -> &str {
        self.done.said.last().map_or("", String::as_str)
    }
}

fn running(start: &Start) -> Running {
    Running {
        key: start.key,
        id: ProcessId(1000 + start.key),
        output: Arc::new(Mutex::new(String::new())),
        readers: std::sync::Weak::new(),
        results: None,
        listing: start.listing,
        progress: Some(run::Progress::default()),
        reports: Vec::new(),
        applied: None,
        stopped: false,
        there: None,
    }
}

fn goes_on(key: u64) -> Polled {
    Polled {
        key,
        ending: None,
        tests: None,
        restarted: false,
        reports: Vec::new(),
        output: None,
        unread: None,
        progress: run::Progress::default(),
    }
}

fn ended(key: u64, code: i32) -> Polled {
    Polled {
        ending: Some(Ending::Code(code)),
        output: Some(format!("run {key}")),
        ..goes_on(key)
    }
}

/// An ended listing of `tool` that named one test.
fn listed(key: u64, tool: Tool) -> Polled {
    let output = "math.test.ts > adds\n";
    let mut tests = tool.tests("/p".as_ref(), output);
    if tests.is_empty() {
        let printed = "     Running unittests src/lib.rs (/t/deps/sample-0123456789abcdef)\ntests::adds: test\n";
        tests = Tool::Cargo.tests("/p".as_ref(), printed);
    }
    assert!(!tests.is_empty());
    Polled {
        tests: Some(tests),
        ..ended(key, 0)
    }
}

/// The outcome of one test that passed, as `cargo test` prints it.
fn passed() -> Vec<(usize, ide_test::Report)> {
    let mut reading = ide_test::Reading::new(Tool::Cargo, "/p".as_ref());
    reading.feed("     Running unittests src/lib.rs (/t/deps/sample-0123456789abcdef)\nrunning 1 test\ntest tests::adds ... ok\n");
    reading.end();
    let reports = reading.changed();
    assert!(!reports.is_empty());
    reports
}

fn summary_of(passed: usize) -> String {
    tf(
        "{} bestanden, {} fehlgeschlagen, {} übersprungen",
        &[&passed.to_string(), "0", "0"],
    )
}

#[test]
fn a_run_of_everything_shows_how_it_stands_while_a_listing_goes_on_beside_it() {
    let mut world = World::new(here());
    assert_eq!(world.tell(Event::RunAll).searches, 1);
    let found = vec![(Tool::Vitest, PathBuf::from("/p"))];
    let starts = std::mem::take(&mut world.tell(Event::ToolsFound(Some(found))).starts);
    let [listing, run] = starts.as_slice() else {
        panic!("a listing and a run: {starts:?}");
    };
    assert!(listing.listing && !run.listing);
    assert_eq!(world.started(listing).planned, 1);
    assert_eq!(world.started(run).planned, 0, "one poll reads both");

    world.polled(vec![goes_on(listing.key), goes_on(run.key)]);
    assert_eq!(world.last_said(), tf("Läuft … {}", &[&summary_of(0)]));
    world.polled(vec![listed(listing.key, Tool::Vitest), goes_on(run.key)]);
    assert_eq!(world.last_said(), tf("Läuft … {}", &[&summary_of(0)]));
    let done = world.polled(vec![ended(run.key, 0)]);
    assert_eq!(done.planned, 0);
    assert_eq!(world.last_said(), tf("Fertig: {}", &[&summary_of(0)]));
}

#[test]
fn a_listing_alone_says_what_it_does_and_then_that_nothing_ran() {
    let mut world = World::with(&[Tool::Vitest]);
    assert_eq!(world.tell(Event::List { all: false }).searches, 1);
    let found = Some(world.flow.tools.clone());
    let start = world.tell(Event::ToolsFound(found)).starts.remove(0);
    world.started(&start);
    assert_eq!(world.last_said(), run_label(Tool::Vitest, true));
    world.polled(vec![goes_on(start.key)]);
    assert_eq!(world.last_said(), run_label(Tool::Vitest, true));
    world.polled(vec![listed(start.key, Tool::Vitest)]);
    assert_eq!(world.last_said(), t("Noch keine Tests ausgeführt"));
}

#[test]
fn a_listing_that_fails_says_why_only_where_there_is_no_test() {
    let mut world = World::with(&[Tool::Vitest]);
    for known in [false, true] {
        world.tell(Event::List { all: false });
        let found = Some(world.flow.tools.clone());
        let start = world.tell(Event::ToolsFound(found)).starts.remove(0);
        world.started(&start);
        world.polled(vec![ended(start.key, 1)]);
        if known {
            assert_eq!(world.last_said(), t("Noch keine Tests ausgeführt"));
        } else {
            let refused = listing_refused(Tool::Vitest, Some(&format!("run {}", start.key)));
            assert_eq!(world.last_said(), refused);
            world
                .flow
                .board
                .listed(Tool::Vitest, listed(0, Tool::Vitest).tests.unwrap());
        }
    }
}

#[test]
fn tools_that_list_by_building_are_read_from_their_sources_until_the_user_lists() {
    let mut world = World::with(&[Tool::Cargo]);
    world.tell(Event::List { all: false });
    let found = Some(world.flow.tools.clone());
    let done = world.tell(Event::ToolsFound(found.clone()));
    assert!(done.starts.is_empty());
    assert_eq!(done.sources, [Tool::Cargo]);
    assert_eq!(world.last_said(), t("Auflisten baut das Projekt; dafür ↻ drücken"));

    world.tell(Event::List { all: true });
    let done = world.tell(Event::ToolsFound(found));
    assert_eq!(done.starts.len(), 1);
    assert!(done.sources.is_empty());
}

#[test]
fn one_search_serves_everything_that_waits_for_the_tools() {
    let mut world = World::new(here());
    assert_eq!(world.tell(Event::Needed).searches, 1);
    assert_eq!(world.tell(Event::Needed).searches, 0);
    assert_eq!(world.tell(Event::RunAll).searches, 0);
    assert_eq!(world.tell(Event::RunAll).searches, 0);
    let done = world.tell(Event::ToolsFound(Some(vec![(Tool::Cargo, "/p".into())])));
    assert_eq!(done.starts.len(), 1, "the run asked for twice starts once");
    assert_eq!(done.sources, [Tool::Cargo]);
}

#[test]
fn a_search_that_was_lost_is_made_again_when_the_tests_are_needed() {
    let mut world = World::new(here());
    world.tell(Event::Needed);
    world.tell(Event::ToolsFound(None));
    assert!(!world.flow.found_none());
    assert_eq!(world.tell(Event::Needed).searches, 1);
}

#[test]
fn nothing_runs_in_a_folder_that_is_not_trusted_until_it_is() {
    let mut world = World::with(&[Tool::Vitest]);
    world.place.access.set(Access::Untrusted);
    for event in [
        Event::List { all: true },
        Event::Run(Tool::Vitest, Scope::All),
        Event::RunAll,
        Event::RunCoverage,
    ] {
        let done = world.tell(event);
        assert_eq!((done.searches, done.starts.len(), done.asked), (0, 0, 0));
        assert_eq!(world.last_said(), t("Tests nur in vertrauten Ordnern"));
    }
    world.place.access.set(Access::Allowed);
    assert_eq!(world.tell(Event::Trusted).searches, 1);
    world.place.access.set(Access::Untrusted);
    let found = Some(world.flow.tools.clone());
    let done = world.tell(Event::ToolsFound(found));
    assert!(
        done.starts.is_empty(),
        "the trust went while the tools were searched for"
    );
}

#[test]
fn a_run_on_a_server_asks_for_leave_and_a_listing_only_says_so() {
    let mut world = World::new(Place {
        access: Cell::new(Access::WaitsForServer),
        there: true,
    });
    assert_eq!(world.tell(Event::Needed).asked, 0);
    assert_eq!(
        world.last_said(),
        t("Tests laufen auf dem Server, sobald du das erlaubst")
    );
    for event in [Event::RunAll, Event::RunCoverage, Event::Rerun] {
        assert_eq!(world.tell(event).asked, 1);
    }
}

#[test]
fn a_run_that_does_not_start_is_told_again_once_the_others_ended() {
    let mut world = World::with(&[Tool::Cargo, Tool::Vitest]);
    let starts = std::mem::take(&mut world.tell(Event::RunAll).starts);
    world.started(&starts[0]);
    let error = std::io::Error::other("no such program");
    world.tell(Event::Started(starts[1].key, Some(Box::new(Err(error)))));
    world.polled(vec![goes_on(starts[0].key)]);
    assert_eq!(world.last_said(), tf("Läuft … {}", &[&summary_of(0)]));
    world.polled(vec![ended(starts[0].key, 0)]);
    let said = tf("{} startet nicht: {}", &[Tool::Vitest.name(), "no such program"]);
    assert_eq!(world.last_said(), said);
}

#[test]
fn a_listing_that_does_not_start_leaves_the_run_beside_it_alone() {
    let mut world = World::with(&[Tool::Vitest]);
    world
        .flow
        .board
        .listed(Tool::Vitest, listed(0, Tool::Vitest).tests.unwrap());
    let run = world.tell(Event::Run(Tool::Vitest, Scope::All)).starts.remove(0);
    world.started(&run);
    let states = |world: &World| world.flow.board.entries().iter().map(|e| e.state).collect::<Vec<_>>();
    let before = states(&world);
    world.tell(Event::List { all: true });
    let found = Some(world.flow.tools.clone());
    let listing = world.tell(Event::ToolsFound(found)).starts.remove(0);
    world.tell(Event::Started(listing.key, None));
    assert_eq!(states(&world), before);
}

#[test]
fn stop_ends_what_runs_and_what_still_starts() {
    let mut world = World::with(&[Tool::Cargo, Tool::Vitest]);
    let starts = std::mem::take(&mut world.tell(Event::RunAll).starts);
    world.started(&starts[0]);
    assert_eq!(world.tell(Event::Stop).stopped, [ProcessId(1000 + starts[0].key)]);
    assert!(starts[1].cancel.is_cancelled());
    assert_eq!(world.started(&starts[1]).stopped, [ProcessId(1000 + starts[1].key)]);
    let next = world.tell(Event::Run(Tool::Cargo, Scope::All)).starts.remove(0);
    assert!(!next.cancel.is_cancelled(), "a later run starts as ever");
    assert!(world.started(&next).stopped.is_empty());
}

#[test]
fn a_panel_that_goes_gives_up_its_starts() {
    let mut world = World::with(&[Tool::Cargo]);
    let start = world.tell(Event::RunAll).starts.remove(0);
    world.tell(Event::Closed);
    assert!(start.cancel.is_cancelled());
}

#[test]
fn what_a_run_reports_reaches_the_board_and_a_lost_look_reads_it_from_the_start() {
    let mut world = World::with(&[Tool::Cargo]);
    let start = world.tell(Event::RunAll).starts.remove(0);
    world.started(&start);
    assert_eq!(world.polled(Vec::new()).planned, 1, "the answer was lost");
    assert_eq!(
        world.tell(Event::PollDue).looks[0].len(),
        1,
        "the run is looked at again"
    );
    world.tell(Event::Polled(vec![Polled {
        reports: passed(),
        ..ended(start.key, 0)
    }]));
    assert_eq!(world.last_said(), tf("Fertig: {}", &[&summary_of(1)]));
    assert_eq!(world.flow.output(), format!("run {}", start.key));
}

#[test]
fn results_that_cannot_be_read_are_told_once_all_ended() {
    let mut world = World::with(&[Tool::Cargo, Tool::Go]);
    let starts = std::mem::take(&mut world.tell(Event::RunAll).starts);
    for start in &starts {
        world.started(start);
    }
    let unread = Polled {
        unread: Some("denied".into()),
        ..ended(starts[0].key, 0)
    };
    world.polled(vec![unread, goes_on(starts[1].key)]);
    assert_eq!(world.last_said(), tf("Läuft … {}", &[&summary_of(0)]));
    world.polled(vec![ended(starts[1].key, 0)]);
    let said = tf("Die Ergebnisse der Tests ließen sich nicht lesen: {}", &["denied"]);
    assert_eq!(world.last_said(), said);
}

#[test]
fn the_report_of_a_run_with_coverage_is_read_once_it_ended() {
    let mut world = World::with(&[Tool::Go]);
    let start = world.tell(Event::RunCoverage).starts.remove(0);
    assert!(start.fetch.is_none());
    world.started(&start);
    assert!(world.polled(vec![goes_on(start.key)]).reports.is_empty());
    let (generation, pending, text) = world.polled(vec![ended(start.key, 0)]).reports.remove(0);
    assert_eq!((pending.tool, text), (Tool::Go, None));

    world.tell(Event::RunCoverage);
    let late = |generation| Event::CoverageRead {
        generation,
        tool: Tool::Go,
        coverage: Ok(Coverage::default()),
        written: BTreeMap::new(),
    };
    assert!(
        world.tell(late(generation)).said.is_empty(),
        "a report of the runs before counts for nothing"
    );
}

#[test]
fn a_coverage_report_that_cannot_be_read_is_said_and_not_taken_for_none() {
    let mut world = World::with(&[Tool::Go]);
    let start = world.tell(Event::RunCoverage).starts.remove(0);
    world.started(&start);
    let (generation, _, _) = world.polled(vec![ended(start.key, 0)]).reports.remove(0);
    let done = world.tell(Event::CoverageRead {
        generation,
        tool: Tool::Go,
        coverage: Err(Explained("kaputt".into())),
        written: BTreeMap::new(),
    });
    let said = tf(
        "Der Abdeckungsbericht von {} ließ sich nicht lesen: {}",
        &["go test", "kaputt"],
    );
    assert_eq!(done.said, [said]);
}

#[test]
fn a_report_on_a_server_is_waited_for_and_one_of_a_run_that_did_not_start_is_not() {
    let mut world = World::with(&[Tool::Go]);
    world.place.there = true;
    let start = world.tell(Event::RunCoverage).starts.remove(0);
    assert!(start.fetch.is_some());
    world.started(&start);
    assert!(world.polled(vec![ended(start.key, 0)]).reports.is_empty());
    let done = world.tell(Event::CoverageArrived(start.key, "mode: set".into()));
    assert_eq!(done.reports[0].2.as_deref(), Some("mode: set"));

    let start = world.tell(Event::RunCoverage).starts.remove(0);
    world.tell(Event::Started(start.key, None));
    let done = world.tell(Event::CoverageArrived(start.key, String::new()));
    assert!(done.reports.is_empty());
}

#[test]
fn a_tool_that_measures_no_coverage_is_named_and_does_not_run() {
    let mut world = World::with(&[Tool::Bun]);
    let done = world.tell(Event::RunCoverage);
    assert!(done.starts.is_empty());
    assert_eq!(done.said, [tf("{} misst keine Abdeckung.", &["bun test"])]);
}

#[test]
fn hiding_the_coverage_and_showing_only_failed_tests_are_kept() {
    let mut world = World::with(&[Tool::Go]);
    world.tell(Event::CoverageShown(false));
    assert!(world.flow.coverage.hidden);
    world.tell(Event::CoverageShown(true));
    assert!(!world.flow.coverage.hidden);
    world.tell(Event::FailedOnly(true));
    assert!(world.flow.board.failed_only);
}

#[test]
fn the_last_run_runs_again() {
    let mut world = World::with(&[Tool::Cargo, Tool::Go]);
    world.tell(Event::Run(Tool::Go, Scope::All));
    let starts = std::mem::take(&mut world.tell(Event::Rerun).starts);
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0].label, run_label(Tool::Go, false));
}

/// What a user or the panel's surroundings may do in any order.
#[derive(Debug, Clone)]
enum Act {
    List(bool),
    Needed,
    RunAll,
    RunCoverage,
    Stop,
    Trust(bool),
    /// The search under way ends.
    Found(bool),
    /// The oldest start under way ends as the number says.
    Starts(u8),
    /// The poll that is due or on the worker goes on; the runs whose bits are set end.
    Poll(u8),
}

fn act() -> impl Strategy<Value = Act> {
    prop_oneof![
        any::<bool>().prop_map(Act::List),
        Just(Act::Needed),
        Just(Act::RunAll),
        Just(Act::RunCoverage),
        Just(Act::Stop),
        any::<bool>().prop_map(Act::Trust),
        any::<bool>().prop_map(Act::Found),
        any::<u8>().prop_map(Act::Starts),
        any::<u8>().prop_map(Act::Poll),
    ]
}

/// The panel's side of the flow: what it was asked to do and has not answered yet.
struct Panel {
    world: World,
    searching: bool,
    starts: std::collections::VecDeque<Start>,
    planned: bool,
    looking: Option<Vec<u64>>,
    status: String,
}

impl Panel {
    fn tell(&mut self, event: Event) {
        let allowed = self.world.place.access.get() == Access::Allowed;
        let done = std::mem::take(self.world.tell(event));
        assert!(done.searches <= usize::from(!self.searching), "two searches at a time");
        assert!(
            allowed || (done.searches == 0 && done.starts.is_empty()),
            "started without leave"
        );
        self.searching |= done.searches > 0;
        self.starts.extend(done.starts);
        for looks in &done.looks {
            assert!(self.looking.is_none(), "two polls at a time");
            self.looking = Some(looks.iter().map(|look| look.key).collect());
        }
        assert!(
            done.planned == 0 || (done.planned == 1 && !self.planned && self.looking.is_none()),
            "two polls at a time"
        );
        self.planned |= done.planned > 0;
        if let Some(said) = done.said.last() {
            self.status.clone_from(said);
        }
        assert!(
            self.world.flow.runs.is_empty() || self.planned || self.looking.is_some(),
            "a run that nobody reads"
        );
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::List(all) => self.tell(Event::List { all }),
            Act::Needed => self.tell(Event::Needed),
            Act::RunAll => self.tell(Event::RunAll),
            Act::RunCoverage => self.tell(Event::RunCoverage),
            Act::Stop => self.tell(Event::Stop),
            Act::Trust(yes) => {
                let access = if yes { Access::Allowed } else { Access::Untrusted };
                self.world.place.access.set(access);
            }
            Act::Found(some) => {
                if std::mem::take(&mut self.searching) {
                    let tools = [Tool::Cargo, Tool::Vitest].map(|tool| (tool, PathBuf::from("/p")));
                    self.tell(Event::ToolsFound(some.then(|| tools.to_vec())));
                }
            }
            Act::Starts(how) => {
                if let Some(start) = self.starts.pop_front() {
                    let started = match how % 4 {
                        0 => None,
                        1 => Some(Box::new(Err(std::io::Error::other("no")))),
                        _ => Some(Box::new(Ok(running(&start)))),
                    };
                    self.tell(Event::Started(start.key, started));
                }
            }
            Act::Poll(which) => {
                if let Some(keys) = self.looking.take() {
                    let answers = keys.into_iter().enumerate().map(|(at, key)| {
                        if which >> (at % 8) & 1 == 1 {
                            ended(key, 0)
                        } else {
                            goes_on(key)
                        }
                    });
                    self.tell(Event::Polled(answers.collect()));
                } else if std::mem::take(&mut self.planned) {
                    self.tell(Event::PollDue);
                }
            }
        }
    }
}

proptest! {
    #[test]
    fn whatever_happens_one_poll_reads_every_run_and_the_end_is_told(acts in proptest::collection::vec(act(), 0..60)) {
        let mut panel = Panel {
            world: World::new(here()),
            searching: false,
            starts: std::collections::VecDeque::new(),
            planned: false,
            looking: None,
            status: String::new(),
        };
        for act in acts {
            panel.act(act);
        }
        panel.act(Act::Found(true));
        while !panel.starts.is_empty() {
            panel.act(Act::Starts(2));
        }
        while panel.planned || panel.looking.is_some() {
            panel.act(Act::Poll(u8::MAX));
        }
        prop_assert!(panel.world.flow.runs.is_empty());
        prop_assert!(!panel.status.starts_with(tf("Läuft … {}", &[""]).trim_end()), "{}", panel.status);
        prop_assert!(
            panel.world.flow.board.entries().iter().all(|entry| entry.state != ide_test::State::Running)
        );
    }
}

#[test]
fn a_panel_that_goes_stops_what_runs() {
    let mut world = World::with(&[Tool::Cargo]);
    let start = world.tell(Event::RunAll).starts.remove(0);
    world.started(&start);
    assert_eq!(world.tell(Event::Closed).stopped, [ProcessId(1000 + start.key)]);
}

#[test]
fn runs_at_the_same_time_write_their_results_apart() {
    let mut world = World::with(&[Tool::Vitest, Tool::Jest]);
    let starts = std::mem::take(&mut world.tell(Event::RunAll).starts);
    let again = world.tell(Event::Run(Tool::Vitest, Scope::All)).starts.remove(0);
    let files: Vec<_> = starts
        .iter()
        .chain([&again])
        .map(|start| &start.command.results)
        .collect();
    assert!(files.iter().all(|file| file.is_some()));
    assert_ne!(files[0], files[1], "two tools");
    assert_ne!(files[0], files[2], "two runs of one tool");
}

#[test]
fn the_folder_of_a_run_goes_once_the_run_ended_or_did_not_start() {
    let mut world = World::with(&[Tool::Vitest, Tool::Jest]);
    let starts = std::mem::take(&mut world.tell(Event::RunAll).starts);
    world.started(&starts[0]);
    assert_eq!(world.flow.scratches.len(), 2);
    let error = std::io::Error::other("no such program");
    world.tell(Event::Started(starts[1].key, Some(Box::new(Err(error)))));
    assert_eq!(world.flow.scratches.len(), 1);
    world.polled(vec![ended(starts[0].key, 0)]);
    assert!(world.flow.scratches.is_empty());
}
