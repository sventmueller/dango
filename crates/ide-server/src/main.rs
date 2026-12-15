//! `ide-server`: `serve` runs the server in the foreground (Linux, tests), `status` and `stop` ask a running one, and
//! `bridge` joins standard input and output to its socket for a client on another machine, as ssh starts it.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use ide_server::{Client, Ending, Hub};
use ide_wire::{Call, ClientKind, Endpoint, Listening, Reply};

mod cli_error;
mod net_cli;
mod run;
mod service;

use cli_error::CliError;

const USAGE: &str = "usage: ide-server serve | status | terminals | stop | restart | bridge | run [--name <name>] -- <program> … | close --name <name> | pair | grant | devices | revoke <device> | network [on|off] [--port <port>] | hold | setup | uninstall | version";
const ASK: Duration = Duration::from_secs(5);

fn main() -> ExitCode {
    ide_core::identity::set_identity(identity());
    if let Some(home) = std::env::var_os(ide_server::HOME_VAR) {
        ide_core::paths::set_home(home.into());
    }
    let args: Vec<String> = std::env::args().collect();
    let command = args.get(1).cloned().unwrap_or_default();
    let rest = args.get(2..).unwrap_or_default();
    match dispatch(&command, rest, &ide_server::endpoint()) {
        Ok(Some(code)) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Ok(None) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("ide-server: {message}");
            ExitCode::FAILURE
        }
    }
}

/// Runs `command` with the words after it against the server at `endpoint`; the exit code where the command has its
/// own, as `run` passes on its program's.
fn dispatch(command: &str, rest: &[String], endpoint: &Endpoint) -> Result<Option<i32>, CliError> {
    let done = match command {
        "run" => return run::run(endpoint, rest).map(Some),
        "close" => run::close(endpoint, rest),
        "serve" => serve(endpoint),
        "status" => status(endpoint),
        "terminals" => terminals(endpoint),
        "stop" => stop(endpoint),
        "restart" => restart_at(endpoint, service::start),
        "bridge" => bridge(endpoint),
        "pair" => net_cli::pair(endpoint),
        "grant" => net_cli::grant(endpoint),
        "devices" => net_cli::devices(endpoint),
        "revoke" => net_cli::revoke(endpoint, rest),
        "network" => net_cli::network(endpoint, rest),
        "hold" => hold(endpoint),
        "setup" => service::setup(),
        "uninstall" => service::uninstall(),
        "version" => {
            println!("{}", ide_product::VERSION);
            Ok(())
        }
        _ => Err(CliError::Usage(USAGE)),
    };
    done.map(|()| None)
}

fn identity() -> ide_core::identity::Identity {
    ide_core::identity::Identity {
        name: ide_product::NAME.to_string(),
        version: ide_product::VERSION.to_string(),
        bundle_id: std::env::var(ide_server::BUNDLE_ID_VAR).unwrap_or_else(|_| ide_product::BUNDLE_ID.to_string()),
        project_dir: ide_product::PROJECT_DIR.to_string(),
        previous_project_dirs: ide_product::PREVIOUS_PROJECT_DIRS
            .iter()
            .map(ToString::to_string)
            .collect(),
        command: ide_product::COMMAND.to_string(),
        url_scheme: ide_product::URL_SCHEME.to_string(),
    }
}

fn serve(endpoint: &Endpoint) -> Result<(), CliError> {
    let listening = endpoint.listen()?;
    let (ended, end) = std::sync::mpsc::channel();
    let hub = Hub::new(ide_product::VERSION, move |ending| {
        let _ = ended.send(ending);
    });
    ide_server::end_when_idle_in_selftests(&hub);
    ide_server::cloud::start(&hub);
    // The Mac's server app runs the factory itself; this program serves alone only off the Mac (E303).
    let factory = cfg!(not(target_vendor = "apple")).then(|| ide_server::factory::here::start(&hub));
    let ending = serve_until_ended(listening, &hub, &end);
    if let Some(factory) = factory {
        factory.quit();
    }
    match ending? {
        Ending::Restart => restart(),
        Ending::Quit => Ok(()),
    }
}

/// Serves `hub` at `listening` until `end` tells how it ends; an end that can no longer come counts as quitting.
fn serve_until_ended(listening: Listening, hub: &Arc<Hub>, end: &Receiver<Ending>) -> Result<Ending, CliError> {
    ide_server::serve(listening, Arc::clone(hub))?;
    hub.network().start(hub);
    Ok(end.recv().unwrap_or(Ending::Quit))
}

/// Starts the same program again once this one let go of the socket: systemd does that for its service, else it
/// starts detached.
fn restart() -> Result<(), CliError> {
    if service::managed() {
        std::process::exit(i32::from(service::RESTART_CODE));
    }
    start_detached()
}

/// Starts `serve` in a session of its own, so it outlives the terminal and the ssh connection that started it.
fn start_detached() -> Result<(), CliError> {
    let program = std::env::current_exe()?;
    Ok(detached(program).spawn().map(drop)?)
}

/// `program serve` in a process group of its own, without the terminal's input and output.
fn detached(program: std::path::PathBuf) -> std::process::Command {
    use std::os::unix::process::CommandExt as _;
    let mut command = std::process::Command::new(program);
    command
        .arg("serve")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0);
    command
}

fn connect(endpoint: &Endpoint) -> Result<Client, CliError> {
    Client::connect(endpoint, ClientKind::Cli, ide_product::VERSION).map_err(CliError::NoServer)
}

/// `ide-server hold`: keeps the remote workspaces a Mac writes to standard input as
/// `{"by": …, "workspaces": [{"folder": …, "name": …, "trusted": …}]}`, starting the server where none runs.
fn hold(endpoint: &Endpoint) -> Result<(), CliError> {
    let mut input = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut input)?;
    let held: Held = serde_json::from_str(&input).map_err(CliError::NotWorkspaces)?;
    let client = match connect(endpoint) {
        Ok(client) => client,
        Err(_) => {
            service::start()?;
            net_cli::wait_for_server(|| connect(endpoint))?
        }
    };
    let ids: Vec<String> = (held.workspaces.iter())
        .map(|workspace| ide_server::cloud::held_id(&workspace.folder))
        .collect();
    let call = Call::HoldWorkspaces {
        by: held.by,
        workspaces: held.workspaces,
    };
    match client.call(call, ASK)? {
        Reply::Done => {
            for id in ids {
                println!("{id}");
            }
            Ok(())
        }
        Reply::Refused { reason } => Err(CliError::Refused(reason)),
        _ => Err(CliError::Unexpected),
    }
}

#[derive(serde::Deserialize)]
struct Held {
    by: String,
    workspaces: Vec<ide_wire::HeldWorkspace>,
}

fn status(endpoint: &Endpoint) -> Result<(), CliError> {
    println!("{}", status_of(&connect(endpoint)?)?);
    Ok(())
}

/// What `status` prints of the server `client` talks to.
fn status_of(client: &Client) -> Result<String, CliError> {
    match client.call(Call::Status, ASK)? {
        Reply::Status(status) => Ok(serde_json::to_string_pretty(&status).unwrap_or_default()),
        _ => Err(CliError::Unexpected),
    }
}

fn terminals(endpoint: &Endpoint) -> Result<(), CliError> {
    println!("{}", terminals_of(&connect(endpoint)?)?);
    Ok(())
}

/// What `terminals` prints of the server `client` talks to.
fn terminals_of(client: &Client) -> Result<String, CliError> {
    match client.call(Call::Terminals, ASK)? {
        Reply::Terminals(list) => Ok(serde_json::to_string_pretty(&list).unwrap_or_default()),
        _ => Err(CliError::Unexpected),
    }
}

fn stop(endpoint: &Endpoint) -> Result<(), CliError> {
    stop_at(&connect(endpoint)?)
}

fn stop_at(client: &Client) -> Result<(), CliError> {
    Ok(client.call(Call::Shutdown, ASK).map(drop)?)
}

/// `restart`: ends the server running at `endpoint` and lets `start` start this program in its place, so an installed
/// update takes effect; a server's own restart would start the program it was started from, which the update replaced.
fn restart_at(endpoint: &Endpoint, start: impl FnOnce() -> Result<(), CliError>) -> Result<(), CliError> {
    if let Ok(client) = connect(endpoint) {
        stop_at(&client)?;
        drop(client);
        let deadline = std::time::Instant::now() + ASK;
        while endpoint.connect().is_ok() {
            if std::time::Instant::now() >= deadline {
                return Err(CliError::NotEnded);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    start()?;
    net_cli::wait_for_server(|| connect(endpoint)).map(drop)
}

/// The socket of the server at `endpoint`, after `start` where none answers, as an agent session of a remote workspace
/// needs it on a host without `systemd --user`, where `start` starts the server detached (E296).
fn socket_or_start(endpoint: &Endpoint, start: impl FnOnce() -> Result<(), CliError>) -> Result<UnixStream, CliError> {
    if let Ok(socket) = endpoint.connect() {
        return Ok(socket);
    }
    start()?;
    let deadline = std::time::Instant::now() + ASK;
    loop {
        std::thread::sleep(Duration::from_millis(100));
        match endpoint.connect() {
            Ok(socket) => return Ok(socket),
            Err(error) if std::time::Instant::now() >= deadline => return Err(CliError::NoSocket(error)),
            Err(_) => {}
        }
    }
}

/// Copies bytes both ways until either side ends; the client on the other end speaks the protocol itself.
fn bridge(endpoint: &Endpoint) -> Result<(), CliError> {
    pipe(
        socket_or_start(endpoint, service::start)?,
        || std::io::stdin().lock(),
        &mut std::io::stdout().lock(),
    )
}

/// Copies what `input` opens into `socket` and what comes back into `output`, until either side ends.
fn pipe<R: Read>(
    socket: UnixStream,
    input: impl FnOnce() -> R + Send + 'static,
    output: &mut impl Write,
) -> Result<(), CliError> {
    let mut up = socket.try_clone()?;
    let mut down = socket;
    let upward = std::thread::spawn(move || {
        let _ = std::io::copy(&mut input(), &mut up);
        let _ = up.shutdown(std::net::Shutdown::Write);
    });
    let mut buffer = [0u8; 64 * 1024];
    loop {
        match down.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(read) => {
                let Some(bytes) = buffer.get(..read) else { break };
                if output.write_all(bytes).and_then(|()| output.flush()).is_err() {
                    break;
                }
            }
        }
    }
    drop(upward);
    Ok(())
}

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;
