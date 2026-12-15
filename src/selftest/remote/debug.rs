//! The seventh part of the `remote` scenario (phase 16, stage 7b, E216): the debugger of a remote workspace runs its
//! adapters on the server over the workspace's connection. A breakpoint set in a file of the copy pauses the program
//! there, the paused place is that file of the copy again, and stopping leaves no process of the program there. Node
//! with js-debug, which the app copies from its tools folder on this Mac, and Go with Delve must be found there;
//! Python with debugpy and Rust with lldb-dap and cargo run when the server has them. The scenario removes its folder
//! there afterwards.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_process::{Event, Kind, ProcessId, Subscription};
use ide_ui_remote::Remote;
use objc2::rc::Retained;
use splat_i18n::t;

use super::{CONNECT, SCENARIO};
use crate::debug::probe::{self as debug, Command};
use crate::selftest::helpers::wait_within;
use crate::selftest::{check, give_up, give_up_saying};
use crate::window::{self, Panel, WindowController};

/// Long enough to fetch js-debug onto this Mac, or to build a Go or Rust program there on a slow machine.
const SLOW: Duration = Duration::from_secs(300);

/// One program the part debugs there.
struct Case {
    /// What the server's probe prints when it has what the case needs.
    key: &'static str,
    /// The start of the adapter's label in the supervisor's register.
    adapter: &'static str,
    file: &'static str,
    /// The line of the breakpoint, from 0.
    line: usize,
    /// Whether the server must have it; others are left out when it lacks them.
    required: bool,
    paused: &'static str,
    ended: &'static str,
}

static CASES: [Case; 4] = [
    Case {
        key: "node",
        adapter: "js-debug",
        file: "node/main.js",
        line: 2,
        required: true,
        paused: "a breakpoint in a JavaScript file of the copy pauses node there, at that file of the copy",
        ended: "stopping ends js-debug and node there",
    },
    Case {
        key: "go",
        adapter: "Delve",
        file: "go/main.go",
        line: 6,
        required: true,
        paused: "a breakpoint in a Go file of the copy pauses the program Delve built there, at that file of the copy",
        ended: "stopping ends Delve and the Go program there",
    },
    Case {
        key: "python",
        adapter: "debugpy",
        file: "python/main.py",
        line: 2,
        required: false,
        paused: "a breakpoint in a Python file of the copy pauses python there, at that file of the copy",
        ended: "stopping ends debugpy and python there",
    },
    Case {
        key: "rust",
        adapter: "lldb",
        file: "rust/src/main.rs",
        line: 2,
        required: false,
        paused: "a breakpoint in a Rust file of the copy pauses the program cargo built there, at that file of the copy",
        ended: "stopping ends lldb-dap and the Rust program there",
    },
];

/// The script that writes the programs into `folder` there and prints what the server has to debug them.
fn project(folder: &str, tools: &str) -> String {
    format!(
        r#"set -e
mkdir -p '{folder}' && cd '{folder}'
mkdir -p node go python rust/src
cat > node/main.js <<'EOF'
let n = 0;
const tick = () => {{
  n += 1;
  if (n < 600) setTimeout(tick, 100);
}};
tick();
EOF
cat > go/go.mod <<'EOF'
module selftest

go 1.18
EOF
cat > go/main.go <<'EOF'
package main

import "time"

func main() {{
	for n := 0; n < 600; n++ {{
		time.Sleep(100 * time.Millisecond)
	}}
}}
EOF
cat > python/main.py <<'EOF'
import time
for n in range(600):
    time.sleep(0.1)
EOF
cat > rust/Cargo.toml <<'EOF'
[package]
name = "p"
version = "0.1.0"
edition = "2021"

[workspace]
EOF
cat > rust/src/main.rs <<'EOF'
fn main() {{
    for n in 0..600u64 {{
        std::thread::sleep(std::time::Duration::from_millis(100 + n % 2));
    }}
}}
EOF
set +e
p=$("${{SHELL:-/bin/sh}}" -lc 'printf %s "$PATH"' </dev/null 2>/dev/null);[ -n "$p" ]&&PATH=$p
T={tools}
PATH="$T/bin:$T/go/bin:$PATH:$HOME/go/bin:/usr/local/go/bin:$HOME/.local/bin:/usr/local/bin"
command -v node >/dev/null && echo node
command -v dlv >/dev/null && command -v go >/dev/null && echo go
python3 -c 'import debugpy' >/dev/null 2>&1 && echo python
{{ command -v lldb-dap || command -v lldb-vscode; }} >/dev/null && command -v cargo >/dev/null && echo rust
echo ok"#
    )
}

/// The tools folder there as the debugger takes it, a shell word.
fn tools() -> String {
    match std::env::var("IDE_REMOTE_TOOLS") {
        Ok(tools) => format!("'{}'", tools.replace('\'', r"'\''")),
        Err(_) => format!("\"${{XDG_CACHE_HOME:-$HOME/.cache}}\"/{}/debug", ide_product::BUNDLE_ID),
    }
}

struct Part {
    controller: Retained<WindowController>,
    remote: Rc<Remote>,
    /// The project's folder of the copy, as the window names it.
    root: PathBuf,
    folder: String,
    found: RefCell<Vec<String>>,
    adapters: Arc<Mutex<Vec<(ProcessId, String)>>>,
    ended: Arc<Mutex<Vec<ProcessId>>>,
    listening: RefCell<Option<Subscription>>,
    then: RefCell<Option<Box<dyn FnOnce()>>>,
}

impl Part {
    fn here(&self, file: &str) -> PathBuf {
        self.root.join(&self.folder).join(file)
    }
}

/// The debugger of `remote`'s workspace, which `controller` shows, on its server, then `then`.
pub(super) fn run(controller: Retained<WindowController>, remote: Rc<Remote>, then: impl FnOnce() + 'static) {
    let symbols = window::enabled_symbols(&controller);
    check(
        "the debugger is offered in a remote workspace",
        symbols.contains(&Panel::Debug),
        format!("{symbols:?}"),
    );
    if !remote.runs_there() {
        return give_up(
            SCENARIO,
            "the workspace may run programs on its server, as the Git part allowed",
        );
    }
    let Some(root) = controller.folder().project_root() else {
        return give_up(SCENARIO, "the remote workspace's window shows its copy");
    };
    let (adapters, ended): (Arc<Mutex<Vec<_>>>, Arc<Mutex<Vec<_>>>) = Default::default();
    let (heard, gone) = (adapters.clone(), ended.clone());
    let listening = ide_process::Supervisor::global().subscribe(move |event| match event {
        Event::Started(info) if info.kind == Kind::DebugAdapter => {
            heard.lock_ignoring_poison().push((info.id, info.label.clone()));
        }
        Event::Ended { id, .. } => gone.lock_ignoring_poison().push(*id),
        _ => {}
    });
    let part = Rc::new(Part {
        controller,
        remote,
        root,
        folder: format!("ide-selftest-{}-debug", std::process::id()),
        found: RefCell::default(),
        adapters,
        ended,
        listening: RefCell::new(Some(listening)),
        then: RefCell::new(Some(Box::new(then))),
    });
    part.controller.sidebar().activate_panel(Panel::Debug);
    installed(part);
}

/// Installs js-debug into the app's tools folder on this Mac, from where the debugger copies it to the server, so that
/// no sheet asks for it.
fn installed(part: Rc<Part>) {
    let done: Arc<Mutex<Option<Result<PathBuf, String>>>> = Arc::default();
    let into = done.clone();
    std::thread::spawn(move || {
        let env = ide_ui_common::workspace_host::environment(Duration::from_secs(30));
        let adapters = ide_dap::Adapters::new(ide_process::Supervisor::global(), env);
        let result = adapters
            .install(
                ide_dap::Install::JsDebug,
                &ide_net::Http::new("debug adapter installer"),
                &ide_net::Cancel::new(),
                &mut |_| {},
            )
            .map_err(|error| ide_core::explain::Explain::explain(&error).to_string());
        *into.lock_ignoring_poison() = Some(result);
    });
    let probe = done.clone();
    wait_within(
        SLOW,
        move || probe.lock_ignoring_poison().is_some(),
        move |_| match done.lock_ignoring_poison().take() {
            Some(Ok(_)) => written(part),
            other => give_up_saying(
                SCENARIO,
                "js-debug is in the app's tools folder on this Mac",
                format!("{other:?}"),
            ),
        },
    );
}

/// Writes the programs there and waits until they come into the copy.
fn written(part: Rc<Part>) {
    let script = project(&part.folder, &tools());
    super::git::script(&part.remote.clone(), script, move |said| {
        let said = said.unwrap_or_default();
        check("the server holds the programs to debug", said.ends_with("ok"), &said);
        *part.found.borrow_mut() = said.lines().map(str::to_string).collect();
        part.remote.sync(ide_ui_remote::Trigger::Save);
        let landed: Vec<PathBuf> = CASES.iter().map(|case| part.here(case.file)).collect();
        wait_within(
            CONNECT,
            move || landed.iter().all(|file| file.is_file()),
            move |copied| {
                check("the programs come into the copy", copied, "");
                case(part, 0);
            },
        );
    });
}

/// Debugs the `index`-th of `CASES` there, or ends the part after the last.
fn case(part: Rc<Part>, index: usize) {
    let Some(case) = CASES.get(index) else {
        return cleaned(part);
    };
    if !part.found.borrow().iter().any(|key| key == case.key) {
        check(
            case.paused,
            !case.required,
            format!("skipped: the server lacks what {} needs", case.key),
        );
        return self::case(part, index + 1);
    }
    let file = part.here(case.file);
    part.controller.open_file(&file);
    let (probe, wanted) = (part.controller.clone(), file.clone());
    wait_within(
        CONNECT,
        move || super::copy::editor_of(&probe, &wanted).is_some(),
        move |shown| {
            check(
                "the program's file of the copy opens",
                shown,
                file.display().to_string(),
            );
            debug::toggle_breakpoint(&part.controller, &file, case.line);
            let started = debug::start_configuration(&part.controller, t("Aktuelles Programm debuggen"));
            check("the debugger offers to debug the current program", started, "");
            paused(part, index, file);
        },
    );
}

/// Waits until the program there pauses at the breakpoint, then stops it.
fn paused(part: Rc<Part>, index: usize, file: PathBuf) {
    let case = &CASES[index];
    let same =
        |a: &PathBuf, b: &PathBuf| a == b || a.canonicalize().ok().is_some_and(|a| b.canonicalize().ok() == Some(a));
    let (probe, wanted) = (part.controller.clone(), file.clone());
    wait_within(
        SLOW,
        move || {
            debug::seen(&probe)
                .and_then(|seen| seen.paused)
                .is_some_and(|(path, line)| same(&path, &wanted) && line == case.line)
        },
        move |hit| {
            let seen = debug::seen(&part.controller).unwrap_or_default();
            check(
                case.paused,
                hit && !seen.frames.is_empty(),
                format!("{:?}, {:?}, {:?}", seen.paused, seen.frames, seen.consoles.last()),
            );
            let adapter = part
                .adapters
                .lock_ignoring_poison()
                .iter()
                .rev()
                .find(|(_, label)| label.starts_with(case.adapter))
                .map(|(id, _)| *id);
            check(
                "the session's adapter is the one of the program's language",
                adapter.is_some(),
                format!("{:?}", part.adapters.lock_ignoring_poison()),
            );
            debug::run(&part.controller, Command::Stop);
            stopped(part, index, file, adapter);
        },
    );
}

/// Waits until the adapter's connection ended, then looks there for what is left of the program.
fn stopped(part: Rc<Part>, index: usize, file: PathBuf, adapter: Option<ProcessId>) {
    let case = &CASES[index];
    let ended = part.ended.clone();
    wait_within(
        CONNECT,
        move || adapter.is_none_or(|id| ended.lock_ignoring_poison().contains(&id)),
        move |gone| {
            check(
                "the adapter's connection ends with the session",
                gone,
                format!(
                    "{adapter:?} among {:?}, sessions {:?}",
                    part.ended.lock_ignoring_poison(),
                    debug::seen(&part.controller).map(|seen| seen.sessions)
                ),
            );
            debug::toggle_breakpoint(&part.controller, &file, case.line);
            // The bracket keeps the pattern from finding the shell that runs it.
            let left = format!(
                "sleep 2; pgrep -f 'ide-selftest-{}-debu[g]' || ps -A -o args= | grep 'ide-selftest-{}-debu[g]'; echo ok",
                std::process::id(),
                std::process::id()
            );
            super::git::script(&part.remote.clone(), left, move |said| {
                check(case.ended, said.as_deref() == Some("ok"), format!("{said:?}"));
                self::case(part, index + 1);
            });
        },
    );
}

/// Removes the folder there and ends the part.
fn cleaned(part: Rc<Part>) {
    drop(part.listening.borrow_mut().take());
    let remove = format!("rm -rf '{}' && printf ok", part.folder);
    super::git::script(&part.remote.clone(), remove, move |removed| {
        check(
            "the debugger's folder there is gone again",
            removed.as_deref() == Some("ok"),
            format!("{removed:?}"),
        );
        if let Some(then) = part.then.borrow_mut().take() {
            then();
        }
    });
}
