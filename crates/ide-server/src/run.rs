//! `ide-server run` and `ide-server close`: what a client on another machine runs over ssh for a terminal the server
//! there holds (docs/phase-22.md, E296), so the shell outlives the connection and a later connection joins it by name.

use std::time::Duration;

use ide_server::Client;
use ide_wire::{Call, ClientKind, Endpoint, Reply, TerminalProgram, TerminalSpec};

const ASK: Duration = Duration::from_secs(5);
/// How long a server started here may take until it answers.
const STARTUP: Duration = Duration::from_secs(5);

/// `run [--name <name>] -- <program> [<arguments>…]`: joins this terminal to the server's terminal of that name, or
/// to a new one running the program; the exit code.
pub(crate) fn run(endpoint: &Endpoint, args: &[String]) -> Result<i32, String> {
    let (name, command) = named(args);
    let Some((program, arguments)) = command.split_first() else {
        return Err("usage: ide-server run [--name <name>] -- <program> [<arguments>…]".into());
    };
    let id = terminal(endpoint, crate::service::start, (program, arguments), name)?;
    Ok(ide_server::attach::run(endpoint, id))
}

/// The terminal of the server at `endpoint` named `name`, or a new one running `program` with its arguments, the
/// server started by `start` where none answers.
fn terminal(
    endpoint: &Endpoint,
    start: impl FnOnce() -> Result<(), String>,
    (program, arguments): (&str, &[String]),
    name: Option<String>,
) -> Result<u64, String> {
    let client = connect_or_start(endpoint, start)?;
    match name.as_deref().and_then(|name| find(&client, name)) {
        Some(id) => Ok(id),
        None => open(&client, program, arguments, name),
    }
}

/// `close --name <name>`: ends the server's terminal of that name, if there is one.
pub(crate) fn close(endpoint: &Endpoint, args: &[String]) -> Result<(), String> {
    let (Some(name), _) = named(args) else {
        return Err("usage: ide-server close --name <name>".into());
    };
    let Ok(client) = Client::connect(endpoint, ClientKind::Cli, ide_product::VERSION) else {
        return Ok(());
    };
    if let Some(id) = find(&client, &name) {
        client
            .call(Call::CloseTerminal { id }, ASK)
            .map_err(|error| error.to_string())?;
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

fn open(client: &Client, program: &str, arguments: &[String], name: Option<String>) -> Result<u64, String> {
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
        Ok(_) => Err("unexpected answer".into()),
        Err(error) => Err(error.to_string()),
    }
}

/// The server, started by `start` when none answers, as on a host without `systemd --user` (E296).
fn connect_or_start(endpoint: &Endpoint, start: impl FnOnce() -> Result<(), String>) -> Result<Client, String> {
    if let Ok(client) = Client::connect(endpoint, ClientKind::Cli, ide_product::VERSION) {
        return Ok(client);
    }
    start()?;
    let deadline = std::time::Instant::now() + STARTUP;
    loop {
        std::thread::sleep(Duration::from_millis(100));
        match Client::connect(endpoint, ClientKind::Cli, ide_product::VERSION) {
            Ok(client) => return Ok(client),
            Err(error) if std::time::Instant::now() >= deadline => return Err(format!("no server answers: {error}")),
            Err(_) => {}
        }
    }
}

#[cfg(test)]
mod tests;
