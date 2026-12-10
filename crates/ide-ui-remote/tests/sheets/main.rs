//! Remote workspaces ask in sheets of their window: for the machine, for what ssh asks while it connects, whether they
//! may run programs there, and to connect again once the connection ended. AppKit makes sheets on the main thread
//! alone, which the test harness never runs a test on, so this test has a `main` of its own. ssh never reaches a
//! server: its proxy ends or waits, and a stand-in answers at the control socket for the master.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

mod mux;
mod stub;

use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use ide_core::LockIgnoringPoison;
use ide_remote::{State, Target};
use ide_ui_remote::{Passwords, Remote, Trigger};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSComboBox, NSWindow};
use stub::{REMOTES, click, fields, sheet, spin, type_in};

fn target(host: &str) -> Target {
    Target {
        host: host.to_string(),
        port: None,
        user: Some("me".to_string()),
        folder: "app".to_string(),
    }
}

type Answer = Rc<RefCell<Option<(Target, String)>>>;

/// Asks for a machine in a sheet of `window`, filled with `current`; what the sheet gives comes into the answer.
fn ask_machine(window: &NSWindow, current: Option<&Target>) -> Answer {
    let answer = Answer::default();
    let keep = answer.clone();
    REMOTES.with(|remotes| {
        remotes.ask(window, current, move |target, password| {
            *keep.borrow_mut() = Some((target, password));
        });
    });
    answer
}

fn new_machine(window: &Retained<NSWindow>) {
    let answer = ask_machine(window, None);
    let shown = sheet(window, "Entfernter Arbeitsbereich");
    let typed = fields(&shown);
    assert_eq!(typed.len(), 5, "host, port, user, password and folder");
    let hosts: Retained<NSComboBox> = typed[0].clone().downcast().expect("the host offers ssh's hosts");
    assert_eq!(hosts.numberOfItems(), 2);
    let placeholder = typed[3].placeholderString().map(|text| text.to_string());
    assert_eq!(placeholder.as_deref(), Some("Passwort (optional, im Schlüsselbund)"));
    for (field, text) in typed.iter().zip([" box ", "2222", "", "pw", "~/app"]) {
        type_in(field, text);
    }
    click(window, &shown, "Verbinden");
    assert!(spin(|| answer.borrow().is_some()));
    let wanted = Target {
        host: "box".into(),
        port: Some(2222),
        user: None,
        folder: "~/app".into(),
    };
    assert_eq!(answer.take(), Some((wanted, "pw".to_string())));

    let answer = ask_machine(window, None);
    let shown = sheet(window, "Entfernter Arbeitsbereich");
    click(window, &shown, "Abbrechen");
    assert!(answer.borrow().is_none(), "cancelled");
}

fn edited_machine(window: &Retained<NSWindow>) {
    let current = Target {
        host: "box".into(),
        port: Some(22),
        user: Some("me".into()),
        folder: "/srv".into(),
    };
    let answer = ask_machine(window, Some(&current));
    let shown = sheet(window, "Verbindung bearbeiten");
    let typed = fields(&shown);
    let values: Vec<String> = typed.iter().map(|field| field.stringValue().to_string()).collect();
    assert_eq!(values, ["box", "22", "me", "", "/srv"]);
    let placeholder = typed[3].placeholderString().map(|text| text.to_string());
    assert_eq!(placeholder.as_deref(), Some("Passwort (leer: unverändert)"));
    type_in(&typed[0], "-oProxyCommand=x");
    click(window, &shown, "Sichern");
    let refused = sheet(window, "Host oder Benutzer ungültig");
    click(window, &refused, "OK");
    let again = sheet(window, "Verbindung bearbeiten");
    let typed = fields(&again);
    assert_eq!(
        typed[0].stringValue().to_string(),
        "-oProxyCommand=x",
        "asked again as typed"
    );
    assert_eq!(typed[2].stringValue().to_string(), "me");
    type_in(&typed[0], "box2");
    click(window, &again, "Sichern");
    assert!(spin(|| answer.borrow().is_some()));
    let wanted = Target {
        host: "box2".into(),
        ..current
    };
    assert_eq!(answer.take(), Some((wanted, String::new())));

    let answer = ask_machine(window, None);
    let shown = sheet(window, "Entfernter Arbeitsbereich");
    click(window, &shown, "Verbinden");
    let refused = sheet(window, "Host oder Benutzer ungültig");
    click(window, &refused, "OK");
    let again = sheet(window, "Entfernter Arbeitsbereich");
    assert!(
        fields(&again).iter().all(|field| field.stringValue().is_empty()),
        "a new one asks anew"
    );
    click(window, &again, "Abbrechen");
    assert!(answer.borrow().is_none());
}

/// The token the questions of `remote`'s connection come with.
fn token(remote: &Remote) -> String {
    let command = remote.connection().command("true");
    command
        .get_envs()
        .find(|(name, _)| *name == ide_remote::askpass::TOKEN_VAR)
        .and_then(|(_, value)| value)
        .map(|value| value.to_string_lossy().into_owned())
        .expect("ssh gets the token")
}

/// Asks `prompt` for the connection with `token` as ssh's helper does; its answer comes on the receiver.
fn ssh_asks(token: &str, prompt: &str) -> Receiver<Option<String>> {
    let socket = ide_remote::askpass::socket_path(&ide_core::cache_dir());
    let mut stream = UnixStream::connect(socket).expect("the app listens for ssh's questions");
    writeln!(stream, "{{\"token\":\"{token}\",\"prompt\":\"{prompt}\"}}").expect("the question goes out");
    let (came, answer) = channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = BufReader::new(stream).read_line(&mut line);
        let said = line
            .split_once("\"answer\":\"")
            .map(|(_, rest)| rest.trim_end().trim_end_matches("\"}").to_string());
        let _ = came.send(said);
    });
    answer
}

/// What ssh hears for its question, once the main thread answered it.
fn heard(answer: &Receiver<Option<String>>) -> Option<String> {
    let got = RefCell::new(None);
    let came = spin(|| {
        if let Ok(said) = answer.try_recv() {
            *got.borrow_mut() = Some(said);
        }
        got.borrow().is_some()
    });
    assert!(came, "ssh hears an answer");
    got.take().flatten()
}

const PASSWORD: &str = "me@box's password: ";
const HOST_KEY: &str = "Are you sure you want to continue connecting (yes/no/[fingerprint])? ";

fn passwords(window: &Retained<NSWindow>) {
    let remote = REMOTES.with(|remotes| remotes.create(target("box")));
    let token = token(&remote);
    stub::KEYCHAIN.set("ssh:me@box", "kept").expect("kept");
    assert_eq!(heard(&ssh_asks(&token, PASSWORD)).as_deref(), Some("kept"));

    let answer = ssh_asks(&token, PASSWORD);
    let shown = sheet(window, "Passwort für me@box");
    let typed = fields(&shown);
    assert_eq!(typed.len(), 1);
    type_in(&typed[0], "typed");
    stub::press(&shown, "Im Schlüsselbund sichern");
    click(window, &shown, "Verbinden");
    assert_eq!(heard(&answer).as_deref(), Some("typed"));
    assert!(spin(
        || stub::KEYCHAIN.get("ssh:me@box") == Ok(Some("typed".to_string()))
    ));

    let answer = ssh_asks(&token, PASSWORD);
    let shown = sheet(window, "Passwort für me@box");
    type_in(&fields(&shown)[0], "once");
    click(window, &shown, "Verbinden");
    assert_eq!(heard(&answer).as_deref(), Some("once"));
    assert_eq!(
        stub::KEYCHAIN.get("ssh:me@box"),
        Ok(Some("typed".to_string())),
        "not kept"
    );

    REMOTES.with(|remotes| remotes.keep_password(&remote.target(), ""));
    assert!(spin(|| stub::KEYCHAIN.get("ssh:me@box") == Ok(None)));
    assert_eq!(heard(&ssh_asks("gone", PASSWORD)), None, "a workspace that is gone");
    stub::set_window(None);
    assert_eq!(heard(&ssh_asks(&token, PASSWORD)), None, "no window to ask in");
    stub::set_window(Some(window));
}

fn other_questions(window: &Retained<NSWindow>) {
    let remote = REMOTES.with(|remotes| remotes.create(target("box")));
    let token = token(&remote);
    let answer = ssh_asks(&token, HOST_KEY);
    let shown = sheet(window, "Unbekannter Host-Schlüssel bei me@box");
    assert!(fields(&shown).is_empty(), "a host key is taken or not");
    click(window, &shown, "Verbinden");
    assert_eq!(heard(&answer).as_deref(), Some("yes"));
    let answer = ssh_asks(&token, HOST_KEY);
    let shown = sheet(window, "Unbekannter Host-Schlüssel bei me@box");
    click(window, &shown, "Abbrechen");
    assert_eq!(heard(&answer).as_deref(), Some("no"));

    let answer = ssh_asks(&token, "Verification code: ");
    let shown = sheet(window, "Frage von me@box");
    type_in(&fields(&shown)[0], "123456");
    click(window, &shown, "Verbinden");
    assert_eq!(heard(&answer).as_deref(), Some("123456"));
    let answer = ssh_asks(&token, "Verification code: ");
    let shown = sheet(window, "Frage von me@box");
    click(window, &shown, "Abbrechen");
    assert_eq!(heard(&answer), None);
}

fn run_there(window: &Retained<NSWindow>) {
    let remote = REMOTES.with(|remotes| remotes.create(target("box")));
    ide_ui_remote::ask_run_there(&remote.base.join("src"));
    let shown = sheet(window, "Auf dem Server ausführen?");
    click(window, &shown, "Abbrechen");
    remote.ask_run_there();
    let shown = sheet(window, "Auf dem Server ausführen?");
    click(window, &shown, "Auf dem Server ausführen");
    assert_eq!(
        remote.mirror().runs_there(),
        None,
        "the yes waits until the server is known"
    );
    ide_ui_remote::ask_run_there(Path::new("/elsewhere"));
    assert!(window.attachedSheet().is_none(), "a folder of this Mac asks nothing");
}

/// The folders of this Mac find their workspace, also by a path with its links resolved the other way round.
fn folders() {
    let remote = REMOTES.with(|remotes| remotes.create(target("box")));
    assert!(spin(|| remote.base.is_dir()));
    let found = ide_ui_remote::remote_of(&remote.base.join("src/a.rs")).expect("its folder");
    assert!(Rc::ptr_eq(&found, &remote));
    let linked = remote
        .base
        .strip_prefix("/private")
        .map(|path| Path::new("/").join(path));
    if let Ok(linked) = linked {
        let found = ide_ui_remote::remote_of(&linked).expect("its folder by the link");
        assert!(Rc::ptr_eq(&found, &remote));
    }
    assert!(ide_ui_remote::remote_of(Path::new("/elsewhere")).is_none());
    assert!(ide_ui_remote::store_of(Path::new("/elsewhere")).is_none());
    assert!(ide_ui_remote::store_of(&remote.base).is_some());
    assert_eq!(ide_ui_remote::copy_of(&remote.base), Some((remote.base.clone(), None)));
    assert!(ide_ui_remote::copy_of(Path::new("/elsewhere")).is_none());
    assert!(matches!(ide_ui_remote::git_place(&remote.base), ide_git::Where::Waits));
    assert!(matches!(
        ide_ui_remote::git_place(Path::new("/elsewhere")),
        ide_git::Where::Here
    ));
    assert!(ide_ui_remote::git_server_of(&remote.base).is_some());
    assert!(ide_ui_remote::git_server_of(Path::new("/elsewhere")).is_none());
    ide_ui_remote::sync_in(&remote.base, Trigger::Focus);
    let token = token(&remote);
    assert!(REMOTES.with(|remotes| remotes.by_token(&token)).is_some());
}

type Heard = Arc<Mutex<Vec<Result<u16, String>>>>;

/// A connection that opens, through the stand-in at its control socket, and ends when `stop` appears; while it is
/// open, the agents there are looked for, a file comes from the server and a port is asked for.
fn connection(window: &Retained<NSWindow>, stop: &Path) {
    stub::use_proxy(&format!(
        "/bin/sh -c 'while [ ! -e {} ]; do sleep 0.05; done'",
        stop.display()
    ));
    let remote = REMOTES.with(|remotes| remotes.create(target("live")));
    remote.connect();
    assert_eq!(remote.state(), State::Connecting);
    mux::serve(&remote.connection().forward().control);
    assert!(spin(|| remote.state() == State::Connected), "{:?}", remote.state());
    assert!(spin(|| stub::calls().contains(&"resume live".to_string())));

    let opened: Rc<RefCell<Option<PathBuf>>> = Rc::default();
    let keep = opened.clone();
    let missing = remote.base.join("ignored.log");
    assert!(remote.open_in_copy(&missing, move |path| *keep.borrow_mut() = Some(path)));
    assert!(spin(|| opened.borrow().is_some()), "it opens once the fetch failed");
    assert_eq!(opened.take(), Some(missing));

    let ports = Heard::default();
    let keep = ports.clone();
    remote.forward(8080, move |result| {
        keep.lock_ignoring_poison().push(result.map_err(|error| error.0));
    });
    assert!(spin(|| !ports.lock_ignoring_poison().is_empty()));
    assert!(ports.lock_ignoring_poison()[0].is_err(), "not without the user's yes");
    assert_eq!(remote.forwarded_to(8080), None);
    remote.sync(Trigger::Focus);

    std::fs::write(stop, "").expect("the proxy is told to end");
    let ended = sheet(window, "Verbindung zu me@live getrennt");
    assert!(matches!(remote.state(), State::Disconnected(_)), "{:?}", remote.state());
    click(window, &ended, "Neu verbinden");
    let failed = sheet(window, "Verbindung zu me@live fehlgeschlagen");
    assert!(matches!(remote.state(), State::Failed(_)), "{:?}", remote.state());
    click(window, &failed, "Schließen");
    remote.disconnect();
    assert_eq!(remote.state(), State::Closed);
}

fn main() {
    let mtm = MainThreadMarker::new().expect("a test without the harness runs on the main thread");
    let _ = NSApplication::sharedApplication(mtm);
    let home = ide_core::testing::scratch("remote-sheets");
    ide_core::set_home(home.to_path_buf());
    stub::use_proxy("/usr/bin/false");
    ide_ui_remote::install(&stub::STUB);
    let window = stub::window(mtm);
    stub::set_window(Some(&window));
    REMOTES.with(|remotes| remotes.start());

    new_machine(&window);
    edited_machine(&window);
    passwords(&window);
    other_questions(&window);
    run_there(&window);
    folders();
    connection(&window, &home.join("stop"));
    println!("sheets: the machine, ssh's questions, running there and a connection that ends ask in the window");
}
