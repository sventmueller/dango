//! The tools part of the `remote` scenario (phase 16, stage 6): in a folder there it makes a pytest project with a
//! passing and a failing test, a Prettier stand-in in `node_modules/.bin`, a stand-in `docker` and a page; then pytest
//! runs on the server and its failure marks the copy's file, saving formats with the Prettier there, the Containers
//! panel reads the stand-in there and stops its `docker events` there, a page the server serves on its loopback opens
//! through a forwarded port that only this Mac's 127.0.0.1 reaches, and the CI panel reads the repository there. pytest
//! comes from `python3` there, else from `IDE_REMOTE_PYTHON`, a Python there that has it; without either the tests are
//! skipped with a note. The folder there goes afterwards.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_core::LockIgnoringPoison;
use ide_core::settings::Settings;
use ide_test::{Scope, State, Tool};
use ide_ui_common::workspace_host::AsWorkspace;
use ide_ui_lsp::keys;
use ide_ui_remote::{Remote, Start};
use ide_ui_tests::probe as tests;
use objc2::rc::Retained;

use super::{CONNECT, SCENARIO};
use crate::selftest::helpers::wait_within;
use crate::selftest::{check, give_up, give_up_saying};
use crate::window::{Panel, WindowController};

/// How long a test run there may take.
const RUN: Duration = Duration::from_secs(120);
const MESSY: &str = "let  a = 1;;";
const TIDY: &str = "let a = 1;";
/// Formats as Prettier would the one line above and notes the folder it ran in beside itself, there.
const PRETTIER: &str = r#"#!/bin/sh
pwd > "$(dirname "$0")/ran-in"
sed -e 's/  */ /g' -e 's/;;*/;/g'
"#;
/// Answers the Containers panel from the files beside it and notes each call; `events` notes its process.
const DOCKER: &str = r#"#!/bin/sh
dir="$(dirname "$0")"
echo "$*" >> "$dir/calls"
if [ "$1" = --context ]; then shift 2; fi
case "$1" in
  context) echo '{"Current":true,"Description":"","Name":"default"}';;
  version) echo 29.0.1;;
  ps) cat "$dir/ps.jsonl";;
  events) echo $$ > "$dir/events.pid"; exec sleep 600;;
esac
exit 0
"#;

/// The folder there the part makes, by its name in the workspace's folder, and the port its page is served on.
struct Names {
    folder: String,
    port: u16,
}

impl Names {
    fn new() -> Names {
        let pid = std::process::id();
        Names {
            folder: format!("ide-selftest-{pid}-tools"),
            port: 20_000 + u16::try_from(pid % 20_000).unwrap_or(0),
        }
    }

    /// The script that writes the project there; it says `ok`, `no-python` where the server has no `python3` and
    /// `no-pytest` where no Python there has pytest.
    fn project(&self) -> String {
        let python = std::env::var("IDE_REMOTE_PYTHON").unwrap_or_default();
        let ps = format!(
            "{{\"ID\":\"a1b2c3\",\"Image\":\"python:3\",\"Labels\":\"maintainer=x\",\"Names\":\"tools-web\",\
             \"Ports\":\"127.0.0.1:{}->80/tcp\",\"State\":\"running\",\"Status\":\"Up 1 minute\"}}",
            self.port
        );
        format!(
            r#"set -e
mkdir -p '{folder}' && cd '{folder}'
mkdir -p bin www tests web/src web/node_modules/.bin
printf '[pytest]\n' > pytest.ini
cat > tests/test_sample.py <<'END'
def test_passes():
    assert 1 + 1 == 2


def test_fails():
    assert 1 + 1 == 3
END
printf '{{}}\n' > web/.prettierrc
printf '%s\n' '{MESSY}' > web/src/a.js
cat > web/node_modules/.bin/prettier <<'END'
{PRETTIER}END
cat > bin/docker <<'END'
{DOCKER}END
chmod +x web/node_modules/.bin/prettier bin/docker
printf '%s\n' '{ps}' > bin/ps.jsonl
printf 'tools-ok\n' > www/marker.txt
printf '<!doctype html><title>Served there</title>' > www/page.html
command -v python3 >/dev/null 2>&1 || echo no-python
if ! python3 -c 'import pytest' 2>/dev/null; then
  if [ -n '{python}' ] && [ -x '{python}' ]; then
    mkdir -p .venv/bin
    printf '#!/bin/sh\nexec %s "$@"\n' '{python}' > .venv/bin/python
    chmod +x .venv/bin/python
  else
    echo no-pytest
  fi
fi
echo ok"#,
            folder = self.folder,
        )
    }
}

/// What the part carries from step to step.
struct Part {
    controller: Retained<WindowController>,
    remote: Rc<Remote>,
    names: Rc<Names>,
    /// The folder there of the part's project.
    there: String,
    /// The copy's folder as the window holds it.
    root: PathBuf,
    /// Whether the server has `python3`, which serves the page.
    python: bool,
    pytest: bool,
    then: Box<dyn FnOnce()>,
}

impl Part {
    fn here(&self, path: &str) -> PathBuf {
        self.root.join(&self.names.folder).join(path)
    }
}

/// The tools of `remote`'s workspace on its server, then `then`.
pub(super) fn run(remote: Rc<Remote>, then: impl FnOnce() + 'static) {
    let Some(controller) = super::remote_window() else {
        return give_up(SCENARIO, "the remote workspace's window is open for its tools");
    };
    if !remote.runs_there() {
        return give_up(
            SCENARIO,
            "the workspace may run programs on its server, as the Git part allowed",
        );
    }
    let (Some(there), Some(root)) = (remote.mirror().there(&remote.base), controller.folder().project_root()) else {
        return give_up(SCENARIO, "the copy knows its folder there");
    };
    let names = Rc::new(Names::new());
    let part = Part {
        there: format!("{}/{}", there.display(), names.folder),
        controller,
        remote,
        names,
        root,
        python: false,
        pytest: false,
        then: Box::new(then),
    };
    super::git::script(&part.remote.clone(), part.names.project(), move |said| {
        let said = said.unwrap_or_default();
        let mut part = part;
        part.python = !said.contains("no-python");
        part.pytest = part.python && !said.contains("no-pytest");
        check("the server holds the tools' project", said.ends_with("ok"), &said);
        part.remote.sync(ide_ui_remote::Trigger::Save);
        let landed = part.here("web/src/a.js");
        wait_within(
            CONNECT,
            move || landed.is_file(),
            move |copied| {
                check("the tools' project comes into the copy", copied, "");
                formatted(part);
            },
        );
    });
}

/// Saving a file the project's Prettier configuration names formats it with the Prettier there, then saves there.
fn formatted(part: Part) {
    let mut settings = Settings::load_user();
    if let Err(error) = settings.set(&keys::FORMAT_ON_SAVE, &true) {
        return give_up_saying(SCENARIO, "format on save is turned on", error.to_string());
    }
    let file = part.here("web/src/a.js");
    part.controller.tabs().open_file(&file);
    let (probe, wanted) = (part.controller.clone(), file.clone());
    wait_within(
        CONNECT,
        move || super::copy::editor_of(&probe, &wanted).is_some(),
        move |opened| {
            let Some(view) = super::copy::editor_of(&part.controller, &file).filter(|_| opened) else {
                return give_up(SCENARIO, "the file Prettier formats opens in an editor");
            };
            let root = part.controller.folder().project_root().unwrap_or_default();
            let language = view
                .document()
                .language()
                .map(|l| l.name().to_string())
                .unwrap_or_default();
            let setting = Settings::load_user().in_project(&root).get(&keys::FORMATTER);
            let chosen = ide_project::prettier::choose(&file, &root, &language, &setting);
            let probe = format!(
                "{language}: {chosen:?}, on save {}",
                Settings::load_user().in_project(&root).get(&keys::FORMAT_ON_SAVE)
            );
            let app = objc2_app_kit::NSApplication::sharedApplication(objc2::MainThreadOnly::mtm(&*view));
            // SAFETY: An action the editor answers, sent to it with no sender, as ⌘S sends it.
            unsafe { app.sendAction_to_from(objc2::sel!(ideSave:), Some(&view), None) };
            let script = format!(
                "cat '{f}/web/src/a.js'; cat '{f}/web/node_modules/.bin/ran-in' 2>/dev/null; true",
                f = part.names.folder
            );
            let web = format!("{}/web", part.there);
            poll(
                &part.remote.clone(),
                script,
                move |said| said.starts_with(TIDY),
                move |said| {
                    check(
                        "saving formats with the project's Prettier on the server, in its folder there, and saves there",
                        said.lines().next() == Some(TIDY) && said.lines().nth(1) == Some(web.as_str()),
                        format!("{said:?}; {probe}"),
                    );
                    tested(part);
                },
            );
        },
    );
}

/// pytest runs on the server; its outcomes fill the panel and its failure marks the copy's file.
fn tested(part: Part) {
    if !part.pytest {
        check(
            "pytest is skipped: no Python there has it and IDE_REMOTE_PYTHON names none",
            true,
            "",
        );
        return contained(part);
    }
    if !tests::exists(&*part.controller) {
        return give_up(SCENARIO, "the remote workspace has a Tests panel");
    }
    part.controller.sidebar().activate_panel(Panel::Tests);
    tests::list(&*part.controller, false);
    let found = part.controller.clone();
    wait_within(
        CONNECT,
        move || tests::tools_found(&*found).contains(&Tool::Pytest),
        move |found| {
            check("the Tests panel finds pytest in the copy", found, "");
            tests::run(&*part.controller, Tool::Pytest, Scope::All);
            let probe = part.controller.clone();
            let deadline = Instant::now() + Duration::from_secs(2);
            wait_within(
                RUN,
                move || Instant::now() > deadline && !tests::running(&*probe),
                move |ended| {
                    let rows = tests::rows(&*part.controller);
                    let state = |name: &str| rows.iter().find(|(_, label, _)| label.ends_with(name)).map(|r| r.2);
                    check(
                        "pytest ran on the server: one test passed, one failed",
                        ended
                            && state("test_passes") == Some(State::Passed)
                            && state("test_fails") == Some(State::Failed),
                        format!("{rows:?}"),
                    );
                    let marked = tests::failures_in(&*part.controller, &part.here("tests/test_sample.py"));
                    check(
                        "the failure marks the copy's file at its line",
                        marked.iter().any(|(line, _)| *line == 6),
                        format!("{marked:?}"),
                    );
                    contained(part);
                },
            );
        },
    );
}

/// The Containers panel reads the stand-in `docker` there, whose `docker events` ends there with the panel's watch.
fn contained(part: Part) {
    use crate::containers_panel as panel;
    if !panel::attached(&part.controller) {
        return give_up(SCENARIO, "the remote workspace has a Containers panel");
    }
    part.controller.sidebar().activate_panel(Panel::Containers);
    panel::set_path(&part.controller, std::path::Path::new(&format!("{}/bin", part.there)));
    let probe = part.controller.clone();
    wait_within(
        CONNECT,
        move || panel::reach(&probe) == Some(panel::Reach::Ready) && panel::watching(&probe),
        move |ready| {
            let (rows, note) = panel::listed(&part.controller);
            check(
                "the Containers panel reads Docker on the server and watches its events there",
                ready && rows.iter().any(|row| row.1 == "tools-web"),
                format!("{rows:?} {note}"),
            );
            let selected = panel::select(&part.controller, "tools-web");
            let title = splat_i18n::t("Port im Browser öffnen");
            let opened = selected && panel::perform_titled(&part.controller, title);
            served(part, opened);
        },
    );
}

/// The page there opens through a port forwarded to this Mac's loopback, which no other address of this Mac reaches.
fn served(part: Part, opened: bool) {
    let port = part.names.port;
    let remote = part.remote.clone();
    wait_within(
        CONNECT,
        move || remote.forwarded_to(port).is_some(),
        move |forwarded| {
            check("the container's port opens through a forward", opened && forwarded, "");
            if !part.python {
                check("the page is skipped: the server has no python3 to serve it", true, "");
                return stopped(part, None);
            }
            let Ok(server) =
                part.remote
                    .mirror()
                    .start_there(&page_server(&part), ide_process::Kind::Tool, "http.server")
            else {
                return give_up(SCENARIO, "a page is served there");
            };
            let local = part.remote.forwarded_to(port).unwrap_or(0);
            let page: Arc<Mutex<Option<String>>> = Arc::default();
            fetch(local, page.clone());
            let probe = page.clone();
            wait_within(
                CONNECT,
                move || probe.lock_ignoring_poison().is_some(),
                move |got| {
                    check(
                        "the page served on the server's loopback comes through the forwarded port",
                        got && part.remote.forwards().len() == 1,
                        format!("{:?} {:?}", page.lock_ignoring_poison(), part.remote.forwards()),
                    );
                    let outside = outside_reaches(local);
                    check(
                        "the forwarded port listens on this Mac's 127.0.0.1 only",
                        outside != Some(true),
                        format!("{outside:?}"),
                    );
                    used_by_an_agent(part, server);
                },
            );
        },
    );
}

/// An agent there opens `localhost` of its machine in its browser on this Mac.
fn used_by_an_agent(part: Part, server: ide_ui_remote::Started) {
    let url = format!("http://localhost:{}/page.html", part.names.port);
    let controller = part.controller.clone();
    let root = part.root.clone();
    let place = (root.as_path(), controller.as_workspace().id());
    crate::probe::agent_there_opens(controller.context(), place, &url, move |page| {
        check(
            "an agent on the server opens localhost of its machine in its browser",
            page.as_ref().is_ok_and(|page| page.title == "Served there"),
            format!("{page:?}"),
        );
        stopped(part, Some(server));
    });
}

/// Python's own web server for the folder `www` there, on the server's loopback only.
fn page_server(part: &Part) -> Start {
    let port = part.names.port.to_string();
    Start {
        dir: part.here(""),
        program: "python3".into(),
        args: ["-m", "http.server", &port, "--bind", "127.0.0.1", "--directory", "www"]
            .map(str::to_string)
            .to_vec(),
        ..Start::default()
    }
}

/// Reads `/marker.txt` from this Mac's port `local` on a thread of its own, into `page`, trying for a while.
fn fetch(local: u16, page: Arc<Mutex<Option<String>>>) {
    let read = move || {
        let deadline = Instant::now() + CONNECT;
        while Instant::now() < deadline {
            let address = SocketAddr::from((Ipv4Addr::LOCALHOST, local));
            if let Ok(mut stream) = TcpStream::connect_timeout(&address, Duration::from_secs(2)) {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let _ = stream.write_all(b"GET /marker.txt HTTP/1.0\r\nHost: localhost\r\n\r\n");
                let mut text = String::new();
                let _ = stream.read_to_string(&mut text);
                if text.contains("tools-ok") {
                    *page.lock_ignoring_poison() = Some(text);
                    return;
                }
            }
            // The forwarding announces no moment it starts to answer, so this thread tries again at intervals.
            std::thread::sleep(Duration::from_millis(300));
        }
    };
    if ide_core::thread::detach("fetching a forwarded page", read).is_err() {
        crate::diag::report("fetching a forwarded page", "no thread");
    }
}

/// Whether another address of this Mac reaches its port `local`; `None` where this Mac has no other address.
fn outside_reaches(local: u16) -> Option<bool> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect(("192.0.2.1", 9)).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    if ip.is_loopback() || ip.is_unspecified() {
        return None;
    }
    Some(TcpStream::connect_timeout(&SocketAddr::new(ip, local), Duration::from_secs(1)).is_ok())
}

/// The page's server and `docker events` end there with their sessions; the CI panel reads, the folder goes.
fn stopped(part: Part, server: Option<ide_ui_remote::Started>) {
    crate::containers_panel::stop_watching(&part.controller);
    drop(server.map(|server| server.stdin));
    let script = format!(
        "sleep 3;p=$(cat '{f}/bin/events.pid' 2>/dev/null);if [ -n \"$p\" ]&&kill -0 \"$p\" 2>/dev/null;then echo events;fi;\
         command -v python3 >/dev/null||{{ echo closed;exit 0; }};python3 -c \"import socket;s=socket.socket();s.settimeout(1);print('open' if s.connect_ex(('127.0.0.1',{port}))==0 else 'closed')\"",
        f = part.names.folder,
        port = part.names.port
    );
    super::git::script(&part.remote.clone(), script, move |said| {
        check(
            "stopping ends docker events and the page's server there",
            said.as_deref() == Some("closed"),
            format!("{said:?}"),
        );
        integrated(part);
    });
}

/// The CI panel reads the repository there and gets as far as its remote.
fn integrated(part: Part) {
    part.controller.sidebar().activate_panel(Panel::Ci);
    crate::ci_panel::shown(&part.controller);
    let probe = part.controller.clone();
    wait_within(
        CONNECT,
        move || read_remote(&ci_phase(&probe)),
        move |read| {
            let phase = ci_phase(&part.controller);
            check(
                "the CI panel reads the repository and its remote on the server",
                read,
                &phase,
            );
            let script = format!("rm -rf '{}'", part.names.folder);
            super::git::script(&part.remote.clone(), script, move |_| {
                part.remote.sync(ide_ui_remote::Trigger::Save);
                (part.then)();
            });
        },
    );
}

fn ci_phase(controller: &WindowController) -> String {
    ide_ui_ci::probe::seen(controller)
        .map(|seen| seen.phase)
        .unwrap_or_default()
}

/// Whether the CI panel's phase, by its name in the code, comes after git there named the repository's remote.
fn read_remote(phase: &str) -> bool {
    ["NoRemote", "Unknown", "SignIn", "Ready", "Failed"].contains(&phase)
}

/// Runs `script` there every second until `settled` takes its output or the limit passes; `then` gets the last one.
fn poll(
    remote: &Rc<Remote>,
    script: String,
    settled: impl Fn(&str) -> bool + 'static,
    then: impl FnOnce(String) + 'static,
) {
    let deadline = Instant::now() + CONNECT;
    again(remote.clone(), script, Rc::new(settled), deadline, Box::new(then));
}

fn again(
    remote: Rc<Remote>,
    script: String,
    settled: Rc<dyn Fn(&str) -> bool>,
    deadline: Instant,
    then: Box<dyn FnOnce(String)>,
) {
    super::git::script(&remote.clone(), script.clone(), move |said| {
        let said = said.unwrap_or_default();
        if settled(&said) || Instant::now() > deadline {
            return then(said);
        }
        let pause = Instant::now() + Duration::from_secs(1);
        wait_within(
            Duration::from_secs(5),
            move || Instant::now() > pause,
            move |_| again(remote, script, settled, deadline, then),
        );
    });
}
