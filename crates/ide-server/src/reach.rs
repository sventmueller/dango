//! How the commands reach the server at an endpoint: they connect, start one where none answers, and ask it.

use std::time::Duration;

use ide_server::{Client, handover};
use ide_wire::{Call, ClientKind, Endpoint, Reply, Status};

use crate::cli_error::CliError;

/// How long the server may take to answer.
pub(crate) const ASK: Duration = Duration::from_secs(5);
/// How long a server that was started may take to answer at first.
const STARTUP: Duration = Duration::from_secs(5);

pub(crate) fn connect(endpoint: &Endpoint) -> Result<Client, CliError> {
    Client::connect(endpoint, ClientKind::Cli, ide_product::VERSION).map_err(CliError::NoServer)
}

/// The server at `endpoint`, started by `start` where none answers, as on a host without `systemd --user` (E296).
pub(crate) fn connect_or_start(
    endpoint: &Endpoint,
    start: impl FnOnce() -> Result<(), CliError>,
) -> Result<Client, CliError> {
    match connect(endpoint) {
        Err(error) if !error.is_of_another_version() => {
            start()?;
            wait_for_server(|| connect(endpoint))
        }
        connected => connected,
    }
}

/// The server `connect` reaches within [`STARTUP`]; one of another version stays that, so it is not waited for.
pub(crate) fn wait_for_server(connect: impl Fn() -> Result<Client, CliError>) -> Result<Client, CliError> {
    let deadline = std::time::Instant::now() + STARTUP;
    loop {
        std::thread::sleep(Duration::from_millis(200));
        match connect() {
            Ok(client) => return Ok(client),
            Err(error) if error.is_of_another_version() || std::time::Instant::now() >= deadline => return Err(error),
            Err(_) => {}
        }
    }
}

/// What the server `client` talks to says of itself.
pub(crate) fn status_of(client: &Client) -> Result<Status, CliError> {
    match client.call(Call::Status, ASK)? {
        Reply::Status(status) => Ok(status),
        _ => Err(CliError::Unexpected),
    }
}

/// Has the server of 1.0.48 at `endpoint` carry out `ask`; what it says of itself where it answers with that.
pub(crate) fn ask_older(endpoint: &Endpoint, ask: &handover::Ask) -> Result<Option<Status>, CliError> {
    let stream = endpoint.connect()?;
    Ok(handover::ask(stream, ClientKind::Cli, ide_product::VERSION, ask)?)
}
