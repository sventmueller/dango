//! `ide-server pair`, `grant`, `devices`, `revoke` and `network`: the network listener from the command line, as a Linux server
//! without a settings window needs it.

use std::time::Duration;

use ide_wire::{Call, Endpoint, Listen, NetworkSettings, NetworkState, Reply};

const ASK: Duration = Duration::from_secs(5);
/// How long `pair` waits for a server it started.
const STARTUP: Duration = Duration::from_secs(5);

/// Opens a pairing code and prints it with the addresses the device can reach the server at, starting the server
/// first where none runs.
pub(crate) fn pair(endpoint: &Endpoint) -> Result<(), String> {
    let client = match crate::connect(endpoint) {
        Ok(client) => client,
        Err(_) => {
            crate::service::start()?;
            wait_for_server(|| crate::connect(endpoint))?
        }
    };
    print!("{}", pairing(&client)?);
    Ok(())
}

/// What `pair` prints: a new code and the addresses the server at `client` listens at.
fn pairing(client: &ide_server::Client) -> Result<String, String> {
    let Reply::PairingCode(code) = ask(client, Call::PairingCode)? else {
        return Err("unexpected answer".to_string());
    };
    let minutes = code.until.saturating_sub(now()) / 60;
    let (first, second) = code.code.split_at(code.code.len() / 2);
    let mut text = format!("Pairing code: {first} {second} (valid for {minutes} minutes)\n");
    if let Reply::Network(state) = ask(client, Call::Network)? {
        text.push_str(&state_text(&state));
    }
    Ok(text)
}

/// Makes a device for the iPhone and prints it as JSON for the Mac to hand on (E304), starting the server first where
/// none runs; prints nothing when the iPhone holds one already or could not reach the server. Standard input lists, as
/// JSON, the fingerprints of the servers the iPhone holds devices for.
pub(crate) fn grant(endpoint: &Endpoint) -> Result<(), String> {
    let mut input = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut input).map_err(|error| error.to_string())?;
    let granted: Vec<String> = serde_json::from_str(&input).map_err(|error| error.to_string())?;
    let client = match crate::connect(endpoint) {
        Ok(client) => client,
        Err(_) => {
            crate::service::start()?;
            wait_for_server(|| crate::connect(endpoint))?
        }
    };
    let name = ide_server::bridge::Identity::here().name;
    if let Some(grant) = ide_server::grant::grant(&client, &name, &granted)? {
        println!("{}", ide_companion::to_json(&grant));
    }
    Ok(())
}

/// The server `connect` reaches within [`STARTUP`].
pub(crate) fn wait_for_server(
    connect: impl Fn() -> Result<ide_server::Client, String>,
) -> Result<ide_server::Client, String> {
    let deadline = std::time::Instant::now() + STARTUP;
    loop {
        std::thread::sleep(Duration::from_millis(200));
        match connect() {
            Ok(client) => return Ok(client),
            Err(error) if std::time::Instant::now() >= deadline => return Err(error),
            Err(_) => {}
        }
    }
}

/// Lists the paired devices.
pub(crate) fn devices(endpoint: &Endpoint) -> Result<(), String> {
    print!("{}", devices_text(&crate::connect(endpoint)?)?);
    Ok(())
}

/// What `devices` prints of the server at `client`.
fn devices_text(client: &ide_server::Client) -> Result<String, String> {
    let Reply::Devices(devices) = ask(client, Call::Devices)? else {
        return Err("unexpected answer".to_string());
    };
    if devices.is_empty() {
        return Ok("No device is paired.\n".to_string());
    }
    Ok(devices
        .into_iter()
        .map(|device| {
            let seen = device.seen.map_or("never".to_string(), |seen| {
                format!("{}s ago", now().saturating_sub(seen))
            });
            format!("{}  {}  last connected {seen}\n", device.id, device.name)
        })
        .collect())
}

/// Forgets the device whose id `args` names.
pub(crate) fn revoke(endpoint: &Endpoint, args: &[String]) -> Result<(), String> {
    let id = args.first().ok_or("usage: ide-server revoke <device id>")?;
    ask(&crate::connect(endpoint)?, Call::RevokeDevice { id: id.clone() }).map(drop)
}

/// Shows the listener, or turns it `on` (while a device is paired) or `off`, or moves it with `--port <port>`.
pub(crate) fn network(endpoint: &Endpoint, args: &[String]) -> Result<(), String> {
    print!("{}", network_at(&crate::connect(endpoint)?, args)?);
    Ok(())
}

/// What `network` prints of the server at `client` once it carried out `args`.
fn network_at(client: &ide_server::Client, args: &[String]) -> Result<String, String> {
    let Reply::Network(mut state) = ask(client, Call::Network)? else {
        return Err("unexpected answer".to_string());
    };
    let mut settings: NetworkSettings = state.settings;
    let mut changed = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "on" => settings.listen = Listen::Automatic,
            "off" => settings.listen = Listen::Off,
            "--port" => {
                let port = args.next().and_then(|port| port.parse().ok());
                settings.port = port.ok_or("usage: ide-server network [on|off] [--port <port>]")?;
            }
            _ => return Err("usage: ide-server network [on|off] [--port <port>]".to_string()),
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
    };
    let listening = if state.listening.is_empty() {
        "nothing now".to_string()
    } else {
        state.listening.join(", ")
    };
    format!(
        "Network: {listen}, port {}\nListening at: {listening}\nCertificate: {}\n",
        state.settings.port, state.fingerprint
    )
}

fn ask(client: &ide_server::Client, call: Call) -> Result<Reply, String> {
    client.call(call, ASK).map_err(|error| error.to_string())
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
mod tests;
