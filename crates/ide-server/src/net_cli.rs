//! `ide-server pair`, `grant`, `devices`, `revoke` and `network`: the network listener from the command line, as a Linux server
//! without a settings window needs it.

use ide_core::clock::now_ms;
use ide_server::grant::Enroll;
use ide_wire::{Call, Endpoint, Listen, NetworkSettings, NetworkState, Reply};

use crate::cli_error::CliError;
use crate::reach::{ASK, connect, connect_or_start};
use crate::service;

const NETWORK_USAGE: &str = "usage: ide-server network [on|off] [--port <port>] [--local on|off]";

/// Opens a pairing code and prints it with the addresses the device can reach the server at, starting the server
/// first where none runs.
pub(crate) fn pair(endpoint: &Endpoint) -> Result<(), CliError> {
    let client = connect_or_start(endpoint, service::start)?;
    print!("{}", pairing(&client)?);
    Ok(())
}

/// What `pair` prints: a new code and the addresses the server at `client` listens at.
fn pairing(client: &ide_server::Client) -> Result<String, CliError> {
    let Reply::PairingCode(code) = ask(client, Call::PairingCode)? else {
        return Err(CliError::Unexpected);
    };
    let minutes = code.until_ms.saturating_sub(now_ms()) / 60_000;
    let (first, second) = code.code.split_at(code.code.len() / 2);
    let mut text = format!("Pairing code: {first} {second} (valid for {minutes} minutes)\n");
    if let Reply::Network(state) = ask(client, Call::Network)? {
        text.push_str(&state_text(&state));
    }
    Ok(text)
}

/// Registers the iPhones a Mac lets in, which standard input names as the JSON of an [`Enroll`], and prints what came
/// of it as JSON (E304), starting the server first where none runs; prints nothing when they could not reach the
/// server.
pub(crate) fn grant(endpoint: &Endpoint) -> Result<(), CliError> {
    let mut input = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut input)?;
    let wanted: Enroll = serde_json::from_str(&input)?;
    let client = connect_or_start(endpoint, service::start)?;
    if let Some(made) = ide_server::grant::enroll(&client, &wanted)? {
        println!("{}", ide_companion::to_json(&made));
    }
    Ok(())
}

pub(crate) fn devices(endpoint: &Endpoint) -> Result<(), CliError> {
    print!("{}", devices_text(&connect(endpoint)?)?);
    Ok(())
}

/// What `devices` prints of the server at `client`.
fn devices_text(client: &ide_server::Client) -> Result<String, CliError> {
    let Reply::Devices(list) = ask(client, Call::Devices)? else {
        return Err(CliError::Unexpected);
    };
    let devices = list.devices;
    if devices.is_empty() {
        return Ok("No device is paired.\n".to_string());
    }
    Ok(devices
        .into_iter()
        .map(|device| {
            let seen = device.seen_ms.map_or("never".to_string(), |seen| {
                format!("{}s ago", now_ms().saturating_sub(seen) / 1000)
            });
            let lapsed = if device.lapsed { ", access lapsed" } else { "" };
            format!("{}  {}  last connected {seen}{lapsed}\n", device.id, device.name)
        })
        .collect())
}

/// Forgets the device whose id `args` names.
pub(crate) fn revoke(endpoint: &Endpoint, args: &[String]) -> Result<(), CliError> {
    let id = args
        .first()
        .ok_or(CliError::Usage("usage: ide-server revoke <device id>"))?;
    ask(&connect(endpoint)?, Call::RevokeDevice { id: id.clone() }).map(drop)
}

/// Shows the listener, or turns it `on` (while a device is paired) or `off`, moves it with `--port <port>`, or
/// has it listen in the local network as well with `--local on`.
pub(crate) fn network(endpoint: &Endpoint, args: &[String]) -> Result<(), CliError> {
    print!("{}", network_at(&connect(endpoint)?, args)?);
    Ok(())
}

/// What `network` prints of the server at `client` once it carried out `args`.
fn network_at(client: &ide_server::Client, args: &[String]) -> Result<String, CliError> {
    let Reply::Network(mut state) = ask(client, Call::Network)? else {
        return Err(CliError::Unexpected);
    };
    let mut settings: NetworkSettings = state.settings.clone();
    let mut changed = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "on" => settings.listen = Listen::Automatic,
            "off" => settings.listen = Listen::Off,
            "--port" => {
                let port = args.next().and_then(|port| port.parse().ok());
                settings.port = port.ok_or(CliError::Usage(NETWORK_USAGE))?;
            }
            "--local" => {
                settings.local_network = match args.next().map(String::as_str) {
                    Some("on") => true,
                    Some("off") => false,
                    _ => return Err(CliError::Usage(NETWORK_USAGE)),
                };
            }
            _ => return Err(CliError::Usage(NETWORK_USAGE)),
        }
        changed = true;
    }
    if changed && let Reply::Network(after) = ask(client, Call::SetNetwork(settings))? {
        state = after;
    }
    Ok(state_text(&state))
}

fn state_text(state: &NetworkState) -> String {
    let listen = match state.settings.listen {
        Listen::Automatic => "on while a device is paired or a code is open",
        Listen::Off => "off",
        Listen::Unknown(_) => "as a newer version set it",
    };
    let local = if state.settings.local_network {
        ", also in the local network"
    } else {
        ""
    };
    let listening = if state.listening.is_empty() {
        "nothing now".to_string()
    } else {
        state.listening.join(", ")
    };
    format!(
        "Network: {listen}, port {}{local}\nListening at: {listening}\nCertificate: {}\n",
        state.settings.port, state.fingerprint
    )
}

fn ask(client: &ide_server::Client, call: Call) -> Result<Reply, CliError> {
    Ok(client.call(call, ASK)?)
}

#[cfg(test)]
mod tests;
