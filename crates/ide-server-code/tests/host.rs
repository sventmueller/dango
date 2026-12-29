//! The host with the stand-in server of `ide-lsp`, which the user's settings name for files ending in `.fake`.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers, which the allow-*-in-tests settings miss"
)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_agent_core::language::{At, Cancellation, LanguageError, LanguageTools, Reply};
use ide_core::settings::Settings;
use ide_core::testing::{Scratch, scratch, script, write};
use ide_process::Supervisor;
use ide_server_code::{Claimed, Host, Memory, Surroundings, Tools};
use serde_json::json;

const GB: u64 = 1_000_000_000;

/// What the tests change about the server around the host.
struct Around {
    home: PathBuf,
    environment: Vec<(String, String)>,
    trusted: AtomicBool,
    /// The user withdraws the trust as soon as a start asks for the login shell's environment.
    withdraws: AtomicBool,
    in_app: AtomicBool,
    memory: Mutex<Memory>,
}

struct Shared(Arc<Around>);

impl Surroundings for Shared {
    fn trusts(&self, _: &Path) -> bool {
        self.0.trusted.load(Ordering::SeqCst)
    }
    fn app_has(&self, _: &Path) -> bool {
        self.0.in_app.load(Ordering::SeqCst)
    }
    fn environment(&self) -> Vec<(String, String)> {
        if self.0.withdraws.load(Ordering::SeqCst) {
            self.0.trusted.store(false, Ordering::SeqCst);
        }
        self.0.environment.clone()
    }
    fn settings(&self) -> Settings {
        Settings::load(self.0.home.join("settings.json"))
    }
    fn installed(&self) -> PathBuf {
        self.0.home.join("tools")
    }
    fn memory(&self) -> Option<Memory> {
        Some(*self.0.memory.lock().unwrap())
    }
}

struct Fixture {
    host: Arc<Host>,
    around: Arc<Around>,
    project: PathBuf,
    _dir: Scratch,
}

fn fixture(name: &str, environment: &[(&str, &str)]) -> Fixture {
    let dir = scratch(name);
    let base = dir.path().canonicalize().unwrap();
    let project = base.join("shop");
    write(project.join("a.fake"), "let total = 1;\nprint(total);\n");
    let command = env!("CARGO_BIN_EXE_ide-server-code-fake-server");
    let servers = json!({"languageServers": [{"name": "Fake", "extensions": ["fake"], "command": command}]});
    write(base.join("home/settings.json"), servers.to_string());
    let path = format!("{}:/usr/bin:/bin", base.join("bin").display());
    let mut variables = vec![("PATH".to_owned(), path)];
    variables.extend(
        environment
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
    );
    let around = Arc::new(Around {
        home: base.join("home"),
        environment: variables,
        trusted: AtomicBool::new(true),
        withdraws: AtomicBool::new(false),
        in_app: AtomicBool::new(false),
        memory: Mutex::new(Memory {
            total: 32 * GB,
            free: 16 * GB,
        }),
    });
    Fixture {
        host: Host::new(&Supervisor::new(), Shared(Arc::clone(&around))),
        around,
        project,
        _dir: dir,
    }
}

impl Fixture {
    fn tools(&self) -> Tools {
        self.tools_in(&self.project)
    }

    fn tools_in(&self, folder: &Path) -> Tools {
        self.host
            .tools(folder, folder, &Cancellation::new())
            .expect("no app has it")
    }

    fn hover(&self) -> Result<Option<String>, LanguageError> {
        hover(&self.tools(), &self.project)
    }
}

fn answer<T: Send + 'static>(ask: impl FnOnce(Reply<T>)) -> Result<T, LanguageError> {
    let (tell, heard) = std::sync::mpsc::channel();
    ask(Box::new(move |answer| tell.send(answer).unwrap_or_default()));
    heard.recv().expect("an answer")
}

fn at(project: &Path, line: u32, symbol: &str) -> At {
    At {
        path: project.join("a.fake"),
        line,
        symbol: Some(symbol.into()),
        occurrence: 1,
    }
}

fn hover(tools: &Tools, project: &Path) -> Result<Option<String>, LanguageError> {
    answer(|reply| tools.hover(at(project, 2, "total"), tools.over(), reply))
}

fn why<T: std::fmt::Debug>(answer: Result<T, LanguageError>) -> String {
    match answer.expect_err("no answer") {
        LanguageError::Failed(why) => why,
        other => format!("{other:?}"),
    }
}

#[test]
fn an_agent_reads_what_is_on_disk_now() {
    let fixture = fixture("code-reads", &[]);
    assert_eq!(fixture.hover(), Ok(Some("`total`".into())));
    let tools = fixture.tools();
    let used = answer(|reply| tools.references(at(&fixture.project, 2, "total"), tools.over(), reply)).unwrap();
    let lines: Vec<_> = used.iter().map(|place| (place.line, place.text.as_deref())).collect();
    assert_eq!(lines, [(1, Some("let total = 1;")), (2, Some("print(total);"))]);
    let callers = answer(|reply| tools.calls(at(&fixture.project, 1, "total"), false, tools.over(), reply)).unwrap();
    assert_eq!(callers[0].name, "caller of total");
    let entries = answer(|reply| tools.outline(fixture.project.join("a.fake"), tools.over(), reply)).unwrap();
    assert_eq!(entries.len(), 2);

    write(fixture.project.join("a.fake"), "let sum = 1;\n\nprint(sum);\n");
    let moved = answer(|reply| tools.definition(at(&fixture.project, 3, "sum"), tools.over(), reply)).unwrap();
    assert_eq!(moved[0].text.as_deref(), Some("let sum = 1;"));
    let gone = answer(|reply| tools.hover(at(&fixture.project, 1, "total"), tools.over(), reply));
    assert_eq!(gone, Err(LanguageError::NoSymbol));
}

#[test]
fn problems_follow_what_agents_write_and_what_changes_files_needs_the_app() {
    let fixture = fixture("code-problems", &[("FAKE_DIAGNOSTICS_REGISTERED_LATER", "1")]);
    let tools = fixture.tools();
    let all = || answer(|reply| tools.problems(None, tools.over(), reply)).unwrap();
    let of = |file: &str| {
        let file = fixture.project.join(file);
        answer(|reply| tools.problems(Some(file), tools.over(), reply)).unwrap()
    };
    assert!(all().is_empty());
    write(fixture.project.join("b.fake"), "ok\nan error\n");
    let found = of("b.fake");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].line, found[0].column), (2, 4));
    assert_eq!(all(), found);
    std::fs::remove_file(fixture.project.join("b.fake")).unwrap();
    assert!(all().is_empty());

    let symbols = answer(|reply| tools.symbols("print".into(), tools.over(), reply)).unwrap();
    assert_eq!(symbols.len(), 1);
    let renamed = answer(|reply| tools.rename(at(&fixture.project, 1, "total"), "x".into(), tools.over(), reply));
    assert!(why(renamed).contains("needs the app"));
    assert_eq!(tools.notes(), Vec::<String>::new());
}

#[test]
fn no_server_starts_in_a_folder_without_trust_or_on_a_machine_without_room() {
    let fixture = fixture("code-refused", &[]);
    fixture.around.trusted.store(false, Ordering::SeqCst);
    assert!(why(fixture.hover()).contains("does not trust"));
    fixture.around.trusted.store(true, Ordering::SeqCst);
    fixture.around.memory.lock().unwrap().free = 3 * GB;
    assert!(why(fixture.hover()).contains("3.0 GB"));
    assert_eq!(fixture.host.running(), Vec::<String>::new());

    *fixture.around.memory.lock().unwrap() = Memory {
        total: 8 * GB,
        free: 6 * GB,
    };
    assert!(fixture.hover().is_ok());
    let other = fixture.project.with_file_name("other");
    write(other.join("a.fake"), "let total = 1;\nprint(total);\n");
    let refused = why(hover(&fixture.tools_in(&other), &other));
    assert!(refused.contains("at most 1") && refused.contains("shop"), "{refused}");
    assert_eq!(fixture.host.running().len(), 1);
}

/// Has the project ask for an environment, which a `direnv` that runs `body` gives.
fn with_direnv(fixture: &Fixture, body: &str) {
    let bin = fixture.around.home.with_file_name("bin");
    script(&bin, "direnv", &format!("#!/bin/sh\n{body}\n"));
    write(fixture.project.join(".envrc"), "export A=1\n");
}

#[test]
fn nothing_of_a_project_runs_that_lost_its_trust_while_its_server_was_looked_for() {
    for asks in [false, true] {
        let fixture = fixture("code-withdrawn", &[]);
        let ran = fixture.around.home.join("ran");
        if asks {
            with_direnv(&fixture, &format!("echo ran > '{}'", ran.display()));
        }
        fixture.around.withdraws.store(true, Ordering::SeqCst);
        assert!(why(fixture.hover()).contains("does not trust"), "{asks}");
        assert!(!ran.exists(), "nor does its environment");
        assert_eq!(fixture.host.running(), Vec::<String>::new());
    }
}

#[test]
fn a_start_under_way_ends_as_the_trust_is_withdrawn() {
    let fixture = fixture("code-start-ends", &[]);
    let began = fixture.around.home.join("began");
    with_direnv(&fixture, &format!("echo > '{}'\nexec sleep 60", began.display()));
    let (tools, project) = (fixture.tools(), fixture.project.clone());
    let starting = std::thread::spawn(move || hover(&tools, &project));
    let since = Instant::now();
    while !began.exists() {
        assert!(since.elapsed() < Duration::from_secs(15), "its start is under way");
        std::thread::sleep(Duration::from_millis(20));
    }
    let since = Instant::now();
    fixture.around.trusted.store(false, Ordering::SeqCst);
    assert_eq!(starting.join().unwrap(), Err(LanguageError::Cancelled));
    assert!(since.elapsed() < Duration::from_secs(15), "{:?}", since.elapsed());
    assert_eq!(fixture.host.running(), Vec::<String>::new());
}

#[test]
fn a_missing_server_is_named_and_looked_for_anew_the_next_time() {
    let fixture = fixture("code-missing", &[]);
    let settings = json!({"languageServers": [{"name": "Fake", "extensions": ["fake"], "command": "no-such-server"}]});
    let file = fixture.around.home.join("settings.json");
    let there = std::fs::read_to_string(&file).unwrap();
    write(&file, settings.to_string());
    let missing = why(fixture.hover());
    assert!(missing.contains("`no-such-server`"), "{missing}");
    write(&file, &there);
    assert!(fixture.hover().is_ok());
}

#[test]
fn a_server_ends_once_idle_without_trust_or_as_an_app_has_the_project() {
    let fixture = fixture("code-ends", &[]);
    let runs = || fixture.host.running().len();
    fixture.hover().unwrap();
    assert!(fixture.host.look_after(Instant::now()), "it was just asked");
    let later = Instant::now() + Duration::from_secs(6 * 60);
    {
        let _asking = fixture.tools();
        assert!(fixture.host.look_after(later), "a call still runs");
    }
    assert!(!fixture.host.look_after(later));
    assert_eq!(runs(), 0);

    fixture.hover().unwrap();
    fixture.around.trusted.store(false, Ordering::SeqCst);
    assert!(!fixture.host.look_after(Instant::now()));
    assert_eq!(runs(), 0);

    fixture.around.trusted.store(true, Ordering::SeqCst);
    fixture.hover().unwrap();
    fixture.around.in_app.store(true, Ordering::SeqCst);
    assert!(!fixture.host.look_after(Instant::now()));
    assert_eq!(runs(), 0);
}

#[test]
fn an_app_waits_for_the_running_call_and_then_no_server_is_left() {
    let fixture = fixture("code-handover", &[("FAKE_HOVER_MS", "300")]);
    fixture.hover().unwrap();
    let tools = fixture.tools();
    let project = fixture.project.clone();
    let running = std::thread::spawn(move || hover(&tools, &project));
    fixture.host.hand_over(7, &fixture.project);
    assert_eq!(running.join().unwrap(), Ok(Some("`total`".into())), "it could finish");
    assert_eq!(fixture.host.running(), Vec::<String>::new());

    let refused = |folder: &Path| fixture.host.tools(folder, folder, &Cancellation::new()).err();
    assert_eq!(refused(&fixture.project), Some(Claimed));
    assert_eq!(fixture.host.claimed_by(&fixture.project.join("web")), Some(7));
    assert_eq!(refused(&fixture.project.with_file_name("other")), None);
    fixture.host.take_back(8, &fixture.project);
    assert_eq!(refused(&fixture.project), Some(Claimed), "another app's word");
    fixture.host.take_back(7, &fixture.project);
    assert!(fixture.hover().is_ok());
    fixture.host.hand_over(7, &fixture.project);
    fixture.host.app_left(7);
    assert_eq!(refused(&fixture.project), None);
}

#[test]
fn a_call_that_takes_too_long_is_cut_off_for_the_app() {
    let fixture = fixture("code-cut-off", &[("FAKE_HOVER_MS", "20000")]);
    let tools = Arc::new(fixture.tools());
    let (asking, project) = (Arc::clone(&tools), fixture.project.clone());
    let running = std::thread::spawn(move || hover(&asking, &project));
    let since = Instant::now();
    fixture.host.hand_over(7, &fixture.project);
    assert!(since.elapsed() < Duration::from_secs(15), "{:?}", since.elapsed());
    assert_eq!(running.join().unwrap(), Err(LanguageError::Cancelled));
    assert!(tools.was_taken(), "the app answers it");
    assert_eq!(fixture.host.running(), Vec::<String>::new());
}
