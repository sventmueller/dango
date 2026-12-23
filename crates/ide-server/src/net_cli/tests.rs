use ide_server::Client;
use ide_wire::ClientKind;

use super::*;
use crate::tests::{Server, not_started, said};

const AUTOMATIC: &str = "on while a device is paired or a code is open";

fn words(line: &str) -> Vec<String> {
    line.split_whitespace().map(ToString::to_string).collect()
}

#[test]
fn the_state_tells_the_listener_its_addresses_and_certificate() {
    let mut state = NetworkState {
        settings: NetworkSettings {
            listen: Listen::Off,
            port: 7,
            local_network: false,
        },
        listening: Vec::new(),
        fingerprint: "ab12".into(),
        pairing: None,
        revoked: Vec::new(),
    };
    assert_eq!(
        state_text(&state),
        "Network: off, port 7\nListening at: nothing now\nCertificate: ab12\n"
    );
    state.settings.listen = Listen::Automatic;
    state.listening = vec!["127.0.0.1:7".into(), "[::1]:7".into()];
    assert_eq!(
        state_text(&state),
        format!("Network: {AUTOMATIC}, port 7\nListening at: 127.0.0.1:7, [::1]:7\nCertificate: ab12\n")
    );
}

#[test]
fn a_pairing_code_is_shown_in_halves_with_the_addresses_it_opened() {
    let server = Server::start("cli-pair");
    let text = pairing(&server.client).unwrap();
    let mut lines = text.lines();
    let first = lines.next().unwrap();
    let code = first.strip_prefix("Pairing code: ").unwrap();
    let (code, validity) = code.split_once(" (").unwrap();
    let halves: Vec<&str> = code.split(' ').collect();
    assert_eq!(halves.len(), 2, "{first}");
    assert!(halves.iter().all(|half| !half.is_empty()), "{first}");
    assert!(
        validity.starts_with("valid for ") && validity.ends_with(" minutes)"),
        "{first}"
    );
    assert_eq!(lines.next(), Some(format!("Network: {AUTOMATIC}, port 0").as_str()));
    let listening = lines.next().unwrap();
    assert!(listening.contains("127.0.0.1:"), "an open code listens: {listening}");
    assert!(lines.next().unwrap().starts_with("Certificate: "));
}

#[test]
fn devices_are_listed_until_revoked() {
    let server = Server::start("cli-devices");
    assert_eq!(devices_text(&server.client).unwrap(), "No device is paired.\n");
    let (credentials, _) = ide_server::net::paired_over(&server.client, "Test iPhone").unwrap();
    assert_eq!(
        devices_text(&server.client).unwrap(),
        format!("{}  Test iPhone  last connected never\n", credentials.device)
    );
    let revoked = ask(
        &server.client,
        Call::RevokeDevice {
            id: credentials.device.clone(),
        },
    )
    .unwrap();
    assert_eq!(revoked, Reply::Done);
    assert_eq!(devices_text(&server.client).unwrap(), "No device is paired.\n");
}

#[test]
fn an_iphones_key_is_registered_and_where_it_reaches_the_server_is_printed() {
    let server = Server::start("cli-enroll");
    let public = ide_wire_net::KeyPair::new().unwrap().public().to_text();
    let wanted = ide_server::grant::Enroll {
        enroll: vec![public.clone()],
        ..Default::default()
    };
    let Some(made) = ide_server::grant::enroll(&server.client, &wanted).unwrap() else {
        assert!(
            !ide_wire::listen_addresses(false)
                .iter()
                .any(|address| ide_wire::is_tailnet(*address)),
            "only a machine in no tailnet is not handed on"
        );
        return;
    };
    assert_eq!(made.enrolled, [public]);
    assert_eq!(devices_text(&server.client).unwrap().lines().count(), 1);
}

#[test]
fn the_network_is_shown_turned_and_moved_by_its_words() {
    let server = Server::start("cli-network");
    let shown = network_at(&server.client, &[]).unwrap();
    assert!(shown.starts_with(&format!("Network: {AUTOMATIC}, port 0\n")), "{shown}");
    assert!(shown.contains("Listening at: nothing now\n"), "{shown}");
    let off = network_at(&server.client, &words("off")).unwrap();
    assert!(off.starts_with("Network: off, port 0\n"), "{off}");
    let on = network_at(&server.client, &words("on --port 0")).unwrap();
    assert!(on.starts_with(&format!("Network: {AUTOMATIC}, port 0\n")), "{on}");
    let local = network_at(&server.client, &words("--local on")).unwrap();
    let on = format!("Network: {AUTOMATIC}, port 0, also in the local network\n");
    assert!(local.starts_with(&on), "{local}");
    let kept = network_at(&server.client, &words("off")).unwrap();
    assert!(
        kept.starts_with("Network: off, port 0, also in the local network\n"),
        "{kept}"
    );
    let gone = network_at(&server.client, &words("on --local off")).unwrap();
    assert!(gone.starts_with(&format!("Network: {AUTOMATIC}, port 0\n")), "{gone}");
    let usage = "usage: ide-server network [on|off] [--port <port>] [--local on|off]";
    for wrong in [
        "--port",
        "--port eighty",
        "sideways",
        "off up",
        "--local",
        "--local maybe",
    ] {
        assert_eq!(
            said(network_at(&server.client, &words(wrong))),
            Err(usage.to_string()),
            "{wrong}"
        );
    }
}

#[test]
fn a_started_server_is_waited_for() {
    let server = Server::start("cli-wait");
    let client = crate::reach::wait_for_server(|| {
        Client::connect(&server.endpoint, ClientKind::Cli, "1").map_err(CliError::NoServer)
    })
    .unwrap();
    assert!(client.is_open());
    assert!(not_started().is_err());
}
