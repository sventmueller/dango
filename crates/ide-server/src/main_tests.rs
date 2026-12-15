use std::io::Cursor;
use std::path::Path;
use std::sync::mpsc;
use std::time::Instant;

use ide_core::testing::Scratch;
use ide_wire::{Listen, NetworkSettings};

use super::*;

pub(crate) const WAIT: Duration = Duration::from_secs(10);

/// A server in a scratch folder, never the user's, with its network files there too.
pub(crate) struct Server {
    _dir: Scratch,
    pub(crate) endpoint: Endpoint,
    pub(crate) client: Client,
}

impl Server {
    /// The server, listening at a free port once something wants it.
    pub(crate) fn start(name: &str) -> Server {
        let dir = Scratch::new(name);
        let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        serve_in(dir.path(), &endpoint).unwrap();
        let client = Client::connect(&endpoint, ClientKind::Cli, "1").unwrap();
        let free = NetworkSettings {
            listen: Listen::Automatic,
            port: 0,
        };
        client.call(Call::SetNetwork(free), WAIT).unwrap();
        Server {
            _dir: dir,
            endpoint,
            client,
        }
    }
}

/// Serves a new hub at `endpoint` with its network folder in `dir`, as a `start` of the commands does.
pub(crate) fn serve_in(dir: &Path, endpoint: &Endpoint) -> Result<(), CliError> {
    let hub = Hub::new("9.9.9", |_| {});
    hub.network().place(dir.join("net"));
    ide_server::serve(endpoint.listen()?, Arc::clone(&hub))?;
    hub.network().start(&hub);
    Ok(())
}

pub(crate) fn not_started() -> Result<(), CliError> {
    Err(CliError::Io(std::io::Error::other("no server was to be started")))
}

/// What a command printed on standard error where it failed.
pub(crate) fn said<T>(result: Result<T, CliError>) -> Result<T, String> {
    result.map_err(|error| error.to_string())
}

fn words(line: &str) -> Vec<String> {
    line.split_whitespace().map(ToString::to_string).collect()
}

/// An endpoint in `dir` where no server listens.
fn nowhere(dir: &Scratch) -> Endpoint {
    Endpoint::new(&dir.path().join("s"), &dir.path().join("f"))
}

#[test]
fn an_unknown_command_answers_with_the_usage() {
    let dir = Scratch::new("cli-usage");
    assert_eq!(said(dispatch("", &[], &nowhere(&dir))), Err(USAGE.to_string()));
    assert_eq!(
        said(dispatch("frobnicate", &words("a b"), &nowhere(&dir))),
        Err(USAGE.to_string())
    );
    assert_eq!(
        said(dispatch("version", &[], &nowhere(&dir))),
        Ok(None),
        "the app asks before an update"
    );
}

#[test]
fn a_command_without_its_words_says_how_to_use_it() {
    let dir = Scratch::new("cli-words");
    let revoke = dispatch("revoke", &[], &nowhere(&dir)).unwrap_err().to_string();
    assert!(revoke.starts_with("usage: ide-server revoke"), "{revoke}");
    let close = dispatch("close", &words("-- x"), &nowhere(&dir))
        .unwrap_err()
        .to_string();
    assert_eq!(close, "usage: ide-server close --name <name>");
    let run = dispatch("run", &words("--name t1"), &nowhere(&dir))
        .unwrap_err()
        .to_string();
    assert!(run.starts_with("usage: ide-server run"), "{run}");
}

#[test]
fn a_command_without_a_server_says_none_answers() {
    let dir = Scratch::new("cli-no-server");
    for command in ["status", "terminals", "stop", "devices", "network"] {
        let error = dispatch(command, &[], &nowhere(&dir)).unwrap_err().to_string();
        assert!(error.starts_with("no server answers"), "{command}: {error}");
    }
    let revoke = dispatch("revoke", &words("d1"), &nowhere(&dir))
        .unwrap_err()
        .to_string();
    assert!(revoke.starts_with("no server answers"), "{revoke}");
    assert_eq!(said(dispatch("close", &words("--name t1"), &nowhere(&dir))), Ok(None));
}

#[test]
fn the_commands_print_what_the_server_tells() {
    let server = Server::start("cli-commands");
    assert_eq!(
        said(dispatch("revoke", &words("nobody"), &server.endpoint)),
        Err("the server refused: there is no device nobody".into())
    );
    for (command, rest) in [
        ("status", ""),
        ("terminals", ""),
        ("devices", ""),
        ("pair", ""),
        ("network", "off"),
        ("network", ""),
        ("close", "--name t1"),
        ("stop", ""),
    ] {
        assert_eq!(
            said(dispatch(command, &words(rest), &server.endpoint)),
            Ok(None),
            "{command} {rest}"
        );
    }
}

#[test]
fn the_server_is_started_detached_as_serve_of_the_same_program() {
    let command = detached("/opt/ide-server".into());
    assert_eq!(command.get_program(), std::ffi::OsStr::new("/opt/ide-server"));
    assert_eq!(command.get_args().collect::<Vec<_>>(), [std::ffi::OsStr::new("serve")]);
}

#[test]
fn the_identity_is_the_products() {
    let identity = identity();
    assert_eq!(identity.name, ide_product::NAME);
    assert_eq!(identity.version, ide_product::VERSION);
    assert_eq!(identity.command, ide_product::COMMAND);
    assert_eq!(identity.url_scheme, ide_product::URL_SCHEME);
    assert_eq!(identity.project_dir, ide_product::PROJECT_DIR);
    assert_eq!(
        identity.previous_project_dirs.len(),
        ide_product::PREVIOUS_PROJECT_DIRS.len()
    );
    let bundle_id = std::env::var(ide_server::BUNDLE_ID_VAR).unwrap_or_else(|_| ide_product::BUNDLE_ID.to_string());
    assert_eq!(identity.bundle_id, bundle_id);
}

#[test]
fn status_and_terminals_are_printed_as_json() {
    let server = Server::start("cli-status");
    let status: serde_json::Value = serde_json::from_str(&status_of(&server.client).unwrap()).unwrap();
    assert_eq!(status["version"], "9.9.9");
    assert!(status["clients"].as_array().is_some_and(|clients| !clients.is_empty()));
    assert_eq!(terminals_of(&server.client).unwrap(), "[]");
}

/// Serves a hub in a thread of its own until it ends, and hands back how it ended once `ask` was called.
fn ending_after(name: &str, ask: impl FnOnce(&Client)) -> Result<Ending, String> {
    let dir = Scratch::new(name);
    let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let listening = endpoint.listen().unwrap();
    let (ended, end) = mpsc::channel();
    let hub = Hub::new("9.9.9", move |ending| {
        let _ = ended.send(ending);
    });
    hub.network().place(dir.path().join("net"));
    let serving = std::thread::spawn(move || serve_until_ended(listening, &hub, &end));
    let deadline = Instant::now() + WAIT;
    let client = loop {
        match Client::connect(&endpoint, ClientKind::Cli, "1") {
            Ok(client) => break client,
            Err(error) if Instant::now() >= deadline => panic!("no server answers: {error}"),
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    ask(&client);
    said(serving.join().unwrap())
}

#[test]
fn stop_ends_the_served_hub_for_good() {
    let ending = ending_after("cli-stop", |client| stop_at(client).unwrap());
    assert_eq!(ending, Ok(Ending::Quit));
}

#[test]
fn a_restart_ends_the_served_hub_to_start_again() {
    let ending = ending_after("cli-restart", |client| {
        assert_eq!(client.call(Call::Restart, WAIT).unwrap(), Reply::Done);
    });
    assert_eq!(ending, Ok(Ending::Restart));
}

#[test]
fn the_bridge_copies_both_ways_until_the_server_ends() {
    let (near, far) = UnixStream::pair().unwrap();
    let server = std::thread::spawn(move || {
        let mut heard = Vec::new();
        (&far).read_to_end(&mut heard).unwrap();
        (&far).write_all(b"welcome").unwrap();
        heard
    });
    let mut output = Vec::new();
    pipe(near, || Cursor::new(b"hello".to_vec()), &mut output).unwrap();
    assert_eq!(output, b"welcome");
    assert_eq!(server.join().unwrap(), b"hello");
}

#[test]
fn the_bridge_takes_the_socket_of_a_running_server() {
    let server = Server::start("cli-bridge-running");
    assert!(socket_or_start(&server.endpoint, not_started).is_ok());
}

#[test]
fn the_bridge_starts_the_server_where_none_answers() {
    let dir = Scratch::new("cli-bridge-start");
    let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    assert_eq!(
        said(socket_or_start(&endpoint, not_started)).err().as_deref(),
        Some("no server was to be started")
    );
    assert!(socket_or_start(&endpoint, || serve_in(dir.path(), &endpoint)).is_ok());
}

#[test]
fn a_restart_starts_the_server_where_none_runs_and_waits_for_it() {
    let dir = Scratch::new("cli-restart-start");
    let endpoint = nowhere(&dir);
    assert_eq!(
        said(restart_at(&endpoint, not_started)).err().as_deref(),
        Some("no server was to be started")
    );
    assert_eq!(said(restart_at(&endpoint, || serve_in(dir.path(), &endpoint))), Ok(()));
    assert!(Client::connect(&endpoint, ClientKind::Cli, "1").is_ok());
}
