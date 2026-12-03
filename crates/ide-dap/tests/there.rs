//! Debugging in a remote workspace (E216) with `/bin/sh` of this Mac as the server and `nc -U` in place of
//! `ssh -W`: the fake adapter as a process started by the script there, breakpoints set on the copy that hit in the
//! folder there and stops that show the copy's file; the real adapters of this Mac the same way, ignored in
//! `make check` and run by `make test-integration` where they are installed.

#![allow(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use ide_core::testing::{Scratch, scratch};
use ide_dap::fake::Script;
use ide_dap::{
    Adapters, Event, LaunchConfig, Session, SessionId, Setup, SourceBreakpoint, State, StopReason, There,
    current_program_there, prepare_there, wait,
};
use ide_net::Cancel;
use ide_process::Supervisor;

const WAIT: Duration = Duration::from_secs(60);

/// The server: a folder of this Mac, reached through `/bin/sh`, whose copy is another folder.
struct Server {
    copy: PathBuf,
    folder: PathBuf,
    tools: PathBuf,
    env: Vec<(String, String)>,
}

impl There for Server {
    fn there(&self, path: &Path) -> Option<PathBuf> {
        Some(self.folder.join(path.strip_prefix(&self.copy).ok()?))
    }

    fn here(&self, path: &Path) -> Option<PathBuf> {
        Some(self.copy.join(path.strip_prefix(&self.folder).ok()?))
    }

    fn shell(&self, script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", script])
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn dial(&self, socket: &str) -> Command {
        let mut command = Command::new("/usr/bin/nc");
        command
            .args(["-U", socket])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn tools(&self) -> Option<String> {
        Some(format!("'{}'", self.tools.display()))
    }
}

/// A copy, its folder there with the same files, and a tools folder there.
struct Bench {
    dir: Scratch,
    server: Arc<dyn There>,
}

/// Canonical, as the adapters name files with their links resolved, such as /private/var for /var.
fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap()
}

fn bench(name: &str, files: &[(&str, &str)], env: Vec<(String, String)>) -> Bench {
    let dir = scratch(&format!("dap-there-{name}"));
    for part in ["copy", "there", "tools"] {
        std::fs::create_dir_all(dir.join(part)).unwrap();
    }
    for (file, text) in files {
        for side in ["copy", "there"] {
            let path = dir.join(side).join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
    }
    let server = Server {
        copy: real(&dir.join("copy")),
        folder: real(&dir.join("there")),
        tools: real(&dir.join("tools")),
        env,
    };
    Bench {
        dir,
        server: Arc::new(server),
    }
}

impl Bench {
    fn copy(&self) -> PathBuf {
        real(&self.dir.join("copy"))
    }

    fn there(&self) -> PathBuf {
        real(&self.dir.join("there"))
    }
}

fn breakpoint_at(path: &Path, line: u32) -> Setup {
    let mut setup = Setup::default();
    let breakpoint = SourceBreakpoint {
        line,
        ..SourceBreakpoint::default()
    };
    setup.breakpoints.insert(path.to_path_buf(), vec![breakpoint]);
    setup
}

fn started(
    adapters: &Adapters,
    bench: &Bench,
    config: LaunchConfig,
    setup: Setup,
) -> (Session, Receiver<(SessionId, Event)>) {
    let (adapter, config) = prepare_there(
        adapters,
        &bench.server,
        true,
        &bench.copy(),
        config,
        &Cancel::new(),
        &mut |_| {},
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let (tx, rx) = channel();
    let session = Session::start(adapters.supervisor(), adapter, config, setup, move |id, event| {
        let _ = tx.send((id, event));
    })
    .unwrap();
    (session, rx)
}

/// Waits for the stop at a breakpoint and returns the file and line of the top frame, as the editor gets them; the
/// stop may come from a child session, as js-debug starts one for the program.
fn stopped_at(session: &Session, rx: &Receiver<(SessionId, Event)>) -> (Option<PathBuf>, u32) {
    let deadline = Instant::now() + WAIT;
    let stop = loop {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok((id, Event::Stopped(stop))) => break (id, stop),
            Ok((id, Event::Ended(end))) if id == session.id() => panic!("the session ended: {end:?}"),
            Ok(_) => {}
            Err(_) => panic!("no stop: {:?}", session.state()),
        }
    };
    let (id, stop) = stop;
    let session = &std::iter::once(session.clone())
        .chain(session.children())
        .find(|s| s.id() == id)
        .expect("the stopped session");
    assert_eq!(stop.reason, StopReason::Breakpoint);
    let threads = wait(|r| session.threads(r)).unwrap();
    let thread = stop.thread.unwrap_or(threads[0].id);
    let frames = wait(|r| session.stack_trace(thread, r)).unwrap();
    let top = frames.into_iter().find(|f| f.source.is_some()).unwrap();
    (top.source.and_then(|s| s.path).map(|p| real(&p)), top.line)
}

fn alive(pid: u32) -> bool {
    let pid = libc::pid_t::try_from(pid).unwrap();
    // SAFETY: Signal 0 only asks whether the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

/// The fake adapter as a process there, through a wrapper that notes its number and serves the script in
/// `script.json` beside it.
fn fake_env(dir: &Path) -> Vec<(String, String)> {
    let wrapper = dir.join("fake");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\necho $$ > '{}'\nexec '{}' '{}'\n",
            dir.join("pid").display(),
            env!("CARGO_BIN_EXE_ide-dap-fake-adapter"),
            dir.join("script.json").display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    vec![("IDE_DAP_FAKE".into(), wrapper.display().to_string())]
}

#[test]
fn a_breakpoint_on_the_copy_hits_there_and_the_stop_shows_the_copys_file() {
    let dir = scratch("dap-there-fake-adapter");
    let bench = bench("fake", &[("main.rs", "fn main() {}\n")], fake_env(&dir));
    let script = Script {
        path: bench.there().join("main.rs"),
        ..Script::default()
    };
    std::fs::write(dir.join("script.json"), serde_json::to_vec(&script).unwrap()).unwrap();
    let adapters = Adapters::with_tools(&Supervisor::new(), std::env::vars().collect(), PathBuf::from("/none"));
    let copy_file = bench.copy().join("main.rs");
    let (session, rx) = started(&adapters, &bench, script.launch_config(), breakpoint_at(&copy_file, 3));
    let (file, line) = stopped_at(&session, &rx);
    assert_eq!((file, line), (Some(copy_file), 3));
    let pid: u32 = std::fs::read_to_string(dir.join("pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(alive(pid));
    assert!(session.stop_and_wait(WAIT));
    let deadline = Instant::now() + Duration::from_secs(10);
    while alive(pid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!alive(pid), "the adapter there outlived its session");
}

#[test]
fn nothing_starts_there_before_the_user_lets_the_workspace_run_programs_there() {
    let bench = bench("refused", &[("main.go", "package main\n")], Vec::new());
    let adapters = Adapters::with_tools(&Supervisor::new(), std::env::vars().collect(), PathBuf::from("/none"));
    let file = bench.copy().join("main.go");
    let refused = current_program_there(
        &adapters,
        &bench.server,
        false,
        &bench.copy(),
        &file,
        "go",
        &Cancel::new(),
        &mut |_| {},
    );
    assert_eq!(
        refused.map_err(|e| e.to_string()),
        Err("the folder is not trusted".to_string())
    );
    let config = current_program_there(
        &adapters,
        &bench.server,
        true,
        &bench.copy(),
        &file,
        "go",
        &Cancel::new(),
        &mut |_| {},
    )
    .unwrap();
    let there = bench.there().display().to_string();
    assert_eq!(config.arguments["program"].as_str(), Some(there.as_str()));
    let prepared = prepare_there(
        &adapters,
        &bench.server,
        false,
        &bench.copy(),
        config,
        &Cancel::new(),
        &mut |_| {},
    );
    assert!(matches!(prepared, Err(ide_dap::StartError::Untrusted)));
}

/// Debugs `file` of a project there with `language`, a breakpoint on `line` of its copy, and checks the stop.
fn hits(name: &str, files: &[(&str, &str)], file: &str, language: &str, line: u32) {
    let bench = bench(name, files, Vec::new());
    let adapters = Adapters::new(&Supervisor::new(), std::env::vars().collect());
    let copy_file = bench.copy().join(file);
    let config = current_program_there(
        &adapters,
        &bench.server,
        true,
        &bench.copy(),
        &copy_file,
        language,
        &Cancel::new(),
        &mut |_| {},
    )
    .unwrap();
    let (session, rx) = started(&adapters, &bench, config, breakpoint_at(&copy_file, line));
    assert_eq!(stopped_at(&session, &rx), (Some(copy_file), line));
    assert!(session.stop_and_wait(WAIT));
    assert!(matches!(session.state(), State::Ended(_)));
}

const NODE: &str = "let total = 0;\nfor (let i = 0; i < 3; i++) {\n  total += i;\n}\nconsole.log(total);\n";
const GO: &str = "package main\n\nimport \"fmt\"\n\nfunc main() {\n\ttotal := 0\n\tfor i := 0; i < 3; i++ {\n\t\ttotal += i\n\t}\n\tfmt.Println(total)\n}\n";
const PYTHON: &str = "total = 0\nfor i in range(3):\n    total += i\nprint(total)\n";

#[test]
#[ignore = "needs node and js-debug in the app's tools folder; run by make test-integration"]
fn js_debug_there_stops_at_a_breakpoint_of_the_copy() {
    hits("node", &[("main.js", NODE)], "main.js", "javascript", 3);
}

#[test]
#[ignore = "needs go and dlv; run by make test-integration"]
fn delve_there_stops_at_a_breakpoint_of_the_copy() {
    let module = "module example.com/there\n\ngo 1.21\n";
    // A module below the workspace's folder, which is where the adapter starts there.
    hits(
        "go",
        &[("cmd/go.mod", module), ("cmd/main.go", GO)],
        "cmd/main.go",
        "go",
        8,
    );
}

#[test]
#[ignore = "needs python3 with debugpy; run by make test-integration"]
fn debugpy_there_stops_at_a_breakpoint_of_the_copy() {
    hits("python", &[("main.py", PYTHON)], "main.py", "python", 3);
}

#[test]
#[ignore = "needs lldb-dap and cargo; run by make test-integration"]
fn lldb_dap_there_stops_at_a_breakpoint_of_the_copy() {
    let manifest = "[package]\nname = \"there\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n";
    let main = "fn main() {\n    let mut total = 0;\n    for i in 0..3 {\n        total += i;\n    }\n    println!(\"{total}\");\n}\n";
    hits(
        "rust",
        &[("Cargo.toml", manifest), ("src/main.rs", main)],
        "src/main.rs",
        "rust",
        4,
    );
}
