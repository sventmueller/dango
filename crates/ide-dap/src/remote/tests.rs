//! The scripts there with `/bin/sh` of this Mac as the server: the guard that ends an adapter with its connection,
//! the socket of one that listens, the look for each adapter, and the paths in both directions.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use ide_core::testing::{Scratch, eventually, executable, scratch};
use ide_process::Supervisor;
use serde_json::json;

use super::*;
use crate::adapter::{AdapterKind, Transport};
use crate::prepare::StartError;
use crate::there::paths;
use crate::there::scripts::{self, Launch, SOCKET_MARK, quote};

const WAIT: Duration = Duration::from_secs(10);

struct Sh {
    copy: PathBuf,
    folder: PathBuf,
    tools: PathBuf,
}

impl There for Sh {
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
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn dial(&self, socket: &str) -> Command {
        let mut command = Command::new("/usr/bin/nc");
        command.args(["-U", socket]);
        command
    }

    fn tools(&self) -> Option<String> {
        Some(quote(&self.tools.to_string_lossy()))
    }
}

fn sh(dir: &Scratch) -> Arc<dyn There> {
    for part in ["copy", "there", "tools/bin"] {
        std::fs::create_dir_all(dir.join(part)).unwrap();
    }
    Arc::new(Sh {
        copy: dir.join("copy"),
        folder: dir.join("there"),
        tools: dir.join("tools"),
    })
}

#[expect(unsafe_code, reason = "asks the kernel whether a process exists")]
fn alive(pid: u32) -> bool {
    let pid = libc::pid_t::try_from(pid).unwrap();
    // SAFETY: Signal 0 only asks whether the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

/// Reads the number the adapter wrote into `file`, once it did.
fn pid_in(file: &Path) -> u32 {
    let read = || std::fs::read_to_string(file).ok().and_then(|t| t.trim().parse().ok());
    eventually(WAIT, "the adapter did not start", || read().is_some());
    read().unwrap_or_default()
}

/// The script of `launch` run by `/bin/sh` in a process group of its own, as the server's sshd runs a command.
/// The script in a session of its own, as sshd starts each command, so that its guard ends only what it started.
#[expect(unsafe_code, reason = "starts the script in a session of its own")]
fn run_there(dir: &Path, launch: &Launch) -> std::process::Child {
    let script = scripts::adapter(
        Some(&quote(&dir.join("tools").to_string_lossy())),
        &dir.to_string_lossy(),
        launch,
    );
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", &script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // SAFETY: `setsid` is async-signal-safe and touches no memory of the parent.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    command.spawn().unwrap()
}

#[test]
fn an_adapter_on_its_standard_streams_ends_with_everything_it_started_when_its_input_closes() {
    let dir = scratch("dap-there-guard");
    let pid = dir.join("pid");
    let adapter = dir.join("adapter");
    // The adapter starts a program of its own in the background, as an adapter launches the program it debugs.
    executable(
        &adapter,
        format!(
            "#!/bin/sh\nsleep 60 &\necho $! > '{}'\nwhile read -r line;do echo \"got $line\";done\nwait\n",
            pid.display()
        ),
    );
    let launch = Launch {
        words: vec![quote(&adapter.to_string_lossy())],
        listens: false,
    };
    let mut child = run_there(&dir, &launch);
    let mut input = child.stdin.take().unwrap();
    writeln!(input, "hello").unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    assert_eq!(line, "got hello\n");
    let program = pid_in(&pid);
    assert!(alive(program));
    drop(input);
    eventually(WAIT, "the program outlived the connection", || !alive(program));
    eventually(WAIT, "the script outlived the connection", || {
        child.try_wait().unwrap().is_some()
    });
}

#[test]
fn an_adapter_that_ends_by_itself_ends_the_script_and_its_programs() {
    let dir = scratch("dap-there-own-end");
    let pid = dir.join("pid");
    let adapter = dir.join("adapter");
    executable(
        &adapter,
        format!(
            "#!/bin/sh\nsleep 60 &\necho $! > '{}'\nsleep 0.3\nexit 3\n",
            pid.display()
        ),
    );
    let launch = Launch {
        words: vec![quote(&adapter.to_string_lossy())],
        listens: false,
    };
    let mut child = run_there(&dir, &launch);
    let program = pid_in(&pid);
    eventually(WAIT, "the program outlived the adapter", || !alive(program));
    eventually(WAIT, "the script outlived the adapter", || {
        child.try_wait().unwrap().is_some()
    });
    drop(child.stdin.take());
}

#[test]
fn an_adapter_that_listens_gets_a_private_socket_which_goes_with_the_connection() {
    let dir = scratch("dap-there-socket");
    let pid = dir.join("pid");
    let adapter = dir.join("adapter");
    executable(
        &adapter,
        format!(
            "#!/bin/sh\necho $$ > '{}'\nexec /usr/bin/nc -lU \"$1\"\n",
            pid.display()
        ),
    );
    let launch = Launch {
        words: vec![quote(&adapter.to_string_lossy()), "\"$S/s\"".into()],
        listens: true,
    };
    let mut child = run_there(&dir, &launch);
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    let socket = PathBuf::from(line.trim_end().strip_prefix(SOCKET_MARK).unwrap());
    let folder = socket.parent().unwrap().to_path_buf();
    assert!(std::os::unix::fs::FileTypeExt::is_socket(
        &std::fs::metadata(&socket).unwrap().file_type()
    ));
    let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&folder).unwrap().permissions());
    assert_eq!(mode & 0o777, 0o700, "only its user reaches the socket");
    let program = pid_in(&pid);
    drop(child.stdin.take());
    eventually(WAIT, "the adapter outlived the connection", || !alive(program));
    eventually(WAIT, "the socket's folder stayed", || !folder.exists());
    let _ = child.wait();
}

/// Adapters whose server finds only the system's programs and the tools folder there: no login shell, no home.
fn restricted(dir: &Path, tools: &Path) -> Adapters {
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let env = vec![
        ("PATH".to_string(), "/usr/bin:/bin".to_string()),
        ("SHELL".to_string(), "/usr/bin/false".to_string()),
        ("HOME".to_string(), dir.join("home").display().to_string()),
    ];
    Adapters::with_tools(&Supervisor::new(), env, tools.to_path_buf())
}

fn adapters() -> Adapters {
    Adapters::with_tools(&Supervisor::new(), std::env::vars().collect(), PathBuf::from("/none"))
}

/// The script an adapter found there runs, and whether it listens.
fn launched(found: Result<find::Found, StartError>) -> (String, bool) {
    let found = found.unwrap_or_else(|e| panic!("{e}"));
    match found.adapter.transport {
        Transport::There { command, listens } => {
            let script = command.get_args().nth(1).unwrap().to_string_lossy().into_owned();
            (script, listens)
        }
        _ => panic!("not an adapter there"),
    }
}

#[test]
fn each_adapter_is_found_there_by_what_the_server_has() {
    let dir = scratch("dap-there-find");
    let there = sh(&dir);
    let tools = dir.join("tools");
    let copy = dir.join("copy");
    let cancel = Cancel::new();
    let adapters = restricted(&dir, Path::new("/none"));
    let missing = adapters.find_there(AdapterKind::Go, &copy, &there, &cancel);
    match missing {
        Err(StartError::MissingThere(missing)) => {
            assert_eq!(missing.program, "dlv");
            assert!(missing.command.unwrap().contains("go-delve"));
        }
        other => panic!("{other:?}"),
    }
    executable(tools.join("bin/dlv"), "#!/bin/sh\n");
    let (script, listens) = launched(adapters.find_there(AdapterKind::Go, &copy, &there, &cancel));
    assert!(listens);
    assert!(script.contains("dap --listen=unix:\"$S/s\""), "{script}");
    assert!(
        script.contains(&format!("cd {}", quote(&dir.join("there").to_string_lossy()))),
        "{script}"
    );

    executable(tools.join("bin/lldb-dap-19"), "#!/bin/sh\n");
    let (script, listens) = launched(adapters.find_there(AdapterKind::Lldb, &copy, &there, &cancel));
    assert!(!listens);
    assert!(script.contains("lldb-dap"), "{script}");

    executable(
        dir.join("there/.venv/bin/python"),
        "#!/bin/sh\n[ \"$1\" = -c ]&&exit 0\nexit 1\n",
    );
    let found = adapters
        .find_there(AdapterKind::Python, &copy, &there, &cancel)
        .unwrap();
    assert_eq!(
        found
            .python
            .as_deref()
            .map(PathBuf::from)
            .map(|p| p.canonicalize().unwrap()),
        Some(dir.join("there/.venv/bin/python").canonicalize().unwrap())
    );
    let (script, _) = launched(Ok(found));
    assert!(script.contains("-m debugpy.adapter"), "{script}");
}

/// A server whose connection ends before anything runs there.
struct Gone;

impl There for Gone {
    fn there(&self, path: &Path) -> Option<PathBuf> {
        Some(path.to_path_buf())
    }

    fn here(&self, path: &Path) -> Option<PathBuf> {
        Some(path.to_path_buf())
    }

    fn shell(&self, _script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "echo 'Connection closed by remote host' >&2; exit 255"]);
        command
    }

    fn dial(&self, _socket: &str) -> Command {
        self.shell("")
    }
}

#[test]
fn a_connection_that_ends_during_the_look_is_not_taken_for_a_missing_adapter() {
    let dir = scratch("dap-there-gone");
    let there: Arc<dyn There> = Arc::new(Gone);
    let adapters = restricted(&dir, Path::new("/none"));
    for kind in [
        AdapterKind::Go,
        AdapterKind::JsDebug,
        AdapterKind::Lldb,
        AdapterKind::Python,
    ] {
        let found = adapters.find_there(kind, &dir, &there, &Cancel::new());
        assert!(
            matches!(&found, Err(StartError::Io(error)) if error.to_string() == "Connection closed by remote host"),
            "{kind:?}: {found:?}"
        );
    }
}

#[test]
fn js_debug_needs_node_there_and_comes_from_the_tools_folder_there_or_this_macs() {
    let dir = scratch("dap-there-js");
    let there = sh(&dir);
    let tools = dir.join("tools");
    let copy = dir.join("copy");
    let cancel = Cancel::new();
    let local = scratch("dap-there-js-local");
    let adapters = restricted(&dir, &local);
    if !Path::new("/usr/local/bin/node").exists() {
        let refused = adapters.find_there(AdapterKind::JsDebug, &copy, &there, &cancel);
        assert!(
            matches!(refused, Err(StartError::MissingThere(ref m)) if m.needs == Some("node")),
            "{refused:?}"
        );
    } else {
        eprintln!("skipped: this Mac's own node in /usr/local/bin would be found");
    }
    executable(tools.join("bin/node"), "#!/bin/sh\n");
    let missing = adapters.find_there(AdapterKind::JsDebug, &copy, &there, &cancel);
    assert!(
        matches!(missing, Err(StartError::Missing(ref m)) if m.install == Some(crate::Install::JsDebug)),
        "{missing:?}: installed on this Mac first"
    );
    let server = crate::js_debug::js_debug_server(&local);
    ide_core::testing::write(&server, "// js-debug\n");
    let (script, listens) = launched(adapters.find_there(AdapterKind::JsDebug, &copy, &there, &cancel));
    assert!(listens);
    let copied = tools.join(scripts::js_debug_server());
    assert_eq!(
        std::fs::read_to_string(&copied).unwrap(),
        "// js-debug\n",
        "copied there"
    );
    assert!(script.contains("dapDebugServer.js' \"$S/s\""), "{script}");
    std::fs::write(&copied, "// already there\n").unwrap();
    let _ = launched(adapters.find_there(AdapterKind::JsDebug, &copy, &there, &cancel));
    assert_eq!(
        std::fs::read_to_string(&copied).unwrap(),
        "// already there\n",
        "not copied twice"
    );
}

#[test]
fn a_tools_folder_given_takes_what_the_programs_write_for_themselves() {
    let dir = scratch("dap-there-state");
    let there = sh(&dir);
    let script = format!(
        "{}printf '%s\\n' \"$GOPATH\" \"$XDG_CONFIG_HOME\"",
        scripts::prelude(there.tools().as_deref())
    );
    let output = run(&adapters(), there.as_ref(), &script, LOOK_TIMEOUT, None, &mut |_| {}).unwrap();
    let state = dir.join("tools/state");
    assert_eq!(
        output.stdout,
        format!("{}\n{}\n", state.join("go").display(), state.join("config").display())
    );
    let plain = scripts::prelude(None);
    assert!(
        plain.contains(ide_product::BUNDLE_ID) && !plain.contains("GOPATH"),
        "{plain}"
    );
}

#[test]
fn sources_go_out_as_paths_there_and_come_back_as_paths_of_the_copy() {
    let dir = scratch("dap-there-paths");
    let there = sh(&dir);
    let copy = dir.join("copy");
    let folder = dir.join("there");
    let mut out = json!({"source": {"path": copy.join("a.go")}, "breakpoints": [{"line": 3}]});
    paths::outgoing(there.as_ref(), &mut out);
    assert_eq!(out["source"]["path"], json!(folder.join("a.go")));
    let mut back = json!({
        "stackFrames": [
            {"source": {"path": folder.join("a.go")}, "line": 3},
            {"source": {"path": "/usr/lib/go/src/fmt/print.go"}, "line": 9},
        ],
        "sources": [{"path": folder.join("b.go")}],
    });
    paths::incoming(there.as_ref(), &mut back);
    assert_eq!(back["stackFrames"][0]["source"]["path"], json!(copy.join("a.go")));
    assert_eq!(
        back["stackFrames"][1]["source"]["path"],
        json!("/usr/lib/go/src/fmt/print.go")
    );
    assert_eq!(back["sources"][0]["path"], json!(copy.join("b.go")));
}

#[test]
fn the_processes_there_are_the_users_own() {
    let dir = scratch("dap-there-ps");
    let there = sh(&dir);
    let list = processes_there(&adapters(), there.as_ref()).unwrap();
    assert!(
        list.iter().any(|p| p.pid == std::process::id()),
        "this test runs as the user"
    );
}
