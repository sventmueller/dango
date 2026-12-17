//! `ide-server run` and `ide-server close`: what a client on another machine runs over ssh for a terminal the server
//! there holds (docs/phase-22.md, E296), so the shell outlives the connection and a later connection joins it by name,
//! or by id for a terminal of one of the server's tabs (docs/phase-30.md, E440).

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use ide_server::Client;
use ide_wire::{Call, ClientKind, Endpoint, Event, Reply, TerminalProgram, TerminalSpec};

use crate::CliError;

const ASK: Duration = Duration::from_secs(5);
/// How long a server started here may take until it answers.
const STARTUP: Duration = Duration::from_secs(5);
/// How long the server's word that the terminal ended may trail the end of its output.
const SETTLE: Duration = Duration::from_secs(2);
/// How long a server that ended may take to come back by itself, as after `restart` or under systemd, before this
/// terminal starts one.
const COMEBACK: Duration = Duration::from_secs(10);

/// `run [--name <name>] -- <program> [<arguments>…]`: joins this terminal to the server's terminal of that name, or
/// to a new one running the program; the exit code. When the server ends under it, as in a restart after an update,
/// it opens the terminal again in the next server instead of ending.
pub(crate) fn run(endpoint: &Endpoint, args: &[String]) -> Result<i32, CliError> {
    if let Some(id) = by_id(args)? {
        return join(endpoint, id);
    }
    let (name, command) = named(args);
    let Some((program, arguments)) = command.split_first() else {
        return Err(CliError::Usage(
            "usage: ide-server run [--name <name>] -- <program> [<arguments>…]",
        ));
    };
    loop {
        let (client, id) = terminal(endpoint, crate::service::start, (program, arguments), name.clone())?;
        let heard = watch(&client, id);
        let code = ide_server::attach::run(endpoint, id);
        if heard.recv_timeout(SETTLE) != Ok(Heard::ServerGone) {
            return Ok(code);
        }
        drop(client);
        wait_for_comeback(endpoint);
    }
}

/// `run --id <id>`: joins this terminal to the server's terminal of that id while it runs, again in the next server
/// when the server ends under it; never opens one.
fn join(endpoint: &Endpoint, id: u64) -> Result<i32, CliError> {
    loop {
        let client = running(endpoint, crate::service::start, id)?;
        let heard = watch(&client, id);
        let code = ide_server::attach::run(endpoint, id);
        if heard.recv_timeout(SETTLE) != Ok(Heard::ServerGone) {
            return Ok(code);
        }
        drop(client);
        wait_for_comeback(endpoint);
    }
}

/// The terminal id after `--id`, where the words start with it.
fn by_id(args: &[String]) -> Result<Option<u64>, CliError> {
    match args {
        [flag, id] if flag == "--id" => id.parse().map(Some).map_err(|_| CliError::Usage(BY_ID)),
        [flag, ..] if flag == "--id" => Err(CliError::Usage(BY_ID)),
        _ => Ok(None),
    }
}

const BY_ID: &str = "usage: ide-server run --id <terminal id>";

/// The connection to the server at `endpoint`, started by `start` where none answers, when its terminal `id` runs.
fn running(endpoint: &Endpoint, start: impl FnOnce() -> Result<(), CliError>, id: u64) -> Result<Client, CliError> {
    let client = connect_or_start(endpoint, start)?;
    match client.call(Call::Terminals, ASK)? {
        Reply::Terminals(list) if list.iter().any(|terminal| terminal.id == id && terminal.running) => Ok(client),
        Reply::Terminals(_) => Err(CliError::Refused(format!("the server runs no terminal {id}"))),
        _ => Err(CliError::Unexpected),
    }
}

/// What the server's connection told about the terminal.
#[derive(Debug, PartialEq)]
enum Heard {
    Ended,
    ServerGone,
}

/// Tells on the returned channel whether terminal `id` ended or the server went away first.
fn watch(client: &Client, id: u64) -> Receiver<Heard> {
    let (sender, heard) = channel();
    client.on_event(listener(id, sender));
    heard
}

fn listener(id: u64, sender: Sender<Heard>) -> impl Fn(Option<Event>) + Send + Sync + 'static {
    let sender = std::sync::Mutex::new(sender);
    move |event| {
        let heard = match event {
            Some(Event::TerminalEnded { id: ended, .. }) if ended == id => Heard::Ended,
            Some(_) => return,
            None => Heard::ServerGone,
        };
        if let Ok(sender) = sender.lock() {
            let _ = sender.send(heard);
        }
    }
}

/// Waits until a server answers at `endpoint` again or `COMEBACK` passed.
fn wait_for_comeback(endpoint: &Endpoint) {
    let deadline = Instant::now() + COMEBACK;
    while endpoint.connect().is_err() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// The connection to the server at `endpoint`, started by `start` where none answers, and its terminal named `name`,
/// or a new one running `program` with its arguments.
fn terminal(
    endpoint: &Endpoint,
    start: impl FnOnce() -> Result<(), CliError>,
    (program, arguments): (&str, &[String]),
    name: Option<String>,
) -> Result<(Client, u64), CliError> {
    let client = connect_or_start(endpoint, start)?;
    let id = match name.as_deref().and_then(|name| find(&client, name)) {
        Some(id) => id,
        None => open(&client, program, arguments, name)?,
    };
    Ok((client, id))
}

/// `close --name <name>`: ends the server's terminal of that name, if there is one.
pub(crate) fn close(endpoint: &Endpoint, args: &[String]) -> Result<(), CliError> {
    let (Some(name), _) = named(args) else {
        return Err(CliError::Usage("usage: ide-server close --name <name>"));
    };
    let Ok(client) = Client::connect(endpoint, ClientKind::Cli, ide_product::VERSION) else {
        return Ok(());
    };
    if let Some(id) = find(&client, &name) {
        client.call(Call::CloseTerminal { id }, ASK)?;
    }
    Ok(())
}

/// The name after `--name` and the words after `--`.
fn named(args: &[String]) -> (Option<String>, &[String]) {
    let mut name = None;
    let mut rest = args;
    while let Some((first, tail)) = rest.split_first() {
        match first.as_str() {
            "--name" => {
                name = tail.first().cloned();
                rest = tail.get(1..).unwrap_or_default();
            }
            "--" => return (name, tail),
            _ => return (name, rest),
        }
    }
    (name, rest)
}

fn find(client: &Client, name: &str) -> Option<u64> {
    match client.call(Call::Terminals, ASK) {
        Ok(Reply::Terminals(list)) => list
            .into_iter()
            .find(|terminal| terminal.running && terminal.name.as_deref() == Some(name))
            .map(|terminal| terminal.id),
        _ => None,
    }
}

fn open(client: &Client, program: &str, arguments: &[String], name: Option<String>) -> Result<u64, CliError> {
    let (columns, rows) = ide_server::attach::terminal_size();
    let spec = TerminalSpec {
        program: TerminalProgram::Command {
            program: program.into(),
            args: arguments.to_vec(),
        },
        cwd: std::env::current_dir().unwrap_or_else(|_| ide_core::paths::home()),
        columns: if columns == 0 { 80 } else { columns },
        rows: if rows == 0 { 24 } else { rows },
        env: Vec::new(),
        shell_integration: false,
        ssh_integration: false,
        scrollback: 10_000,
        name,
    };
    match client.call(Call::OpenTerminal(spec), ASK) {
        Ok(Reply::Terminal { id, .. }) => Ok(id),
        Ok(_) => Err(CliError::Unexpected),
        Err(error) => Err(CliError::Call(error)),
    }
}

/// The server, started by `start` when none answers, as on a host without `systemd --user` (E296).
fn connect_or_start(endpoint: &Endpoint, start: impl FnOnce() -> Result<(), CliError>) -> Result<Client, CliError> {
    if let Ok(client) = Client::connect(endpoint, ClientKind::Cli, ide_product::VERSION) {
        return Ok(client);
    }
    start()?;
    let deadline = std::time::Instant::now() + STARTUP;
    loop {
        std::thread::sleep(Duration::from_millis(100));
        match Client::connect(endpoint, ClientKind::Cli, ide_product::VERSION) {
            Ok(client) => return Ok(client),
            Err(error) if std::time::Instant::now() >= deadline => return Err(CliError::NoServer(error)),
            Err(_) => {}
        }
    }
}

#[cfg(test)]
mod tests;
