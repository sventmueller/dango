use ide_core::testing::Scratch;

use super::*;
use crate::tests::{Server, WAIT, not_started, said, serve_in};

fn words(line: &str) -> Vec<String> {
    line.split(' ').map(ToString::to_string).collect()
}

#[test]
fn the_name_and_the_command_are_told_apart() {
    let args = words("--name t1 -- sh -c x");
    assert_eq!(named(&args), (Some("t1".into()), &args[3..]));
    let args = words("sh -c x");
    assert_eq!(named(&args), (None, &args[..]));
    let args = words("--name t1");
    assert_eq!(named(&args), (Some("t1".into()), &[][..]));
}

#[test]
fn a_named_terminal_is_opened_once_and_joined_after() {
    let server = Server::start("cli-run");
    let sleep = words("30");
    let command = ("/bin/sleep", &sleep[..]);
    let first = terminal(&server.endpoint, not_started, command, Some("t1".into()))
        .unwrap()
        .1;
    let again = terminal(&server.endpoint, not_started, command, Some("t1".into()))
        .unwrap()
        .1;
    assert_eq!(first, again);
    let unnamed = terminal(&server.endpoint, not_started, command, None).unwrap().1;
    assert_ne!(unnamed, first);
    assert_eq!(find(&server.client, "t1"), Some(first));

    close(&server.endpoint, &words("--name t1")).unwrap();
    assert_eq!(find(&server.client, "t1"), None);
    close(&server.endpoint, &words("--name t1")).unwrap();
    server.client.call(Call::CloseTerminal { id: unnamed }, WAIT).unwrap();
}

#[test]
fn closing_without_a_server_closes_nothing() {
    let dir = Scratch::new("cli-close-alone");
    let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    assert_eq!(said(close(&endpoint, &words("--name t1"))), Ok(()));
}

#[test]
fn the_server_is_started_where_none_answers() {
    let dir = Scratch::new("cli-run-start");
    let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    assert_eq!(
        said(connect_or_start(&endpoint, not_started)).err().as_deref(),
        Some("no server was to be started")
    );
    let client = connect_or_start(&endpoint, || serve_in(dir.path(), &endpoint)).unwrap();
    assert_eq!(said(crate::terminals_of(&client)), Ok("[]".to_string()));
}

#[test]
fn a_terminal_that_ends_is_told_apart_from_a_server_that_goes() {
    let server = Server::start("cli-run-ended");
    let sleep = words("30");
    let (client, id) = terminal(&server.endpoint, not_started, ("/bin/sleep", &sleep[..]), None).unwrap();
    let heard = watch(&client, id);
    server.client.call(Call::CloseTerminal { id }, WAIT).unwrap();
    assert_eq!(heard.recv_timeout(WAIT), Ok(Heard::Ended));

    let (sender, heard) = channel();
    let hear = listener(7, sender);
    hear(Some(Event::TerminalEnded { id: 8, code: Some(0) }));
    hear(None);
    assert_eq!(heard.try_recv(), Ok(Heard::ServerGone));
    assert!(heard.try_recv().is_err());
}

#[test]
fn a_terminal_is_joined_by_its_id_only_while_it_runs_and_none_is_opened_for_it() {
    assert_eq!(said(by_id(&words("--id 12"))), Ok(Some(12)));
    assert_eq!(said(by_id(&words("--name t1 -- sh"))), Ok(None));
    assert!(by_id(&words("--id x")).is_err());
    assert!(by_id(&words("--id 1 -- sh")).is_err());
    let server = Server::start("cli-run-id");
    let sleep = words("30");
    let (client, id) = terminal(&server.endpoint, not_started, ("/bin/sleep", &sleep[..]), None).unwrap();
    assert!(running(&server.endpoint, not_started, id).is_ok());
    let heard = watch(&client, id);
    let missing = said(running(&server.endpoint, not_started, id + 1000).map(|_| ()));
    assert!(missing.is_err_and(|why| why.contains(&format!("{}", id + 1000))));
    server.client.call(Call::CloseTerminal { id }, WAIT).unwrap();
    assert_eq!(heard.recv_timeout(WAIT), Ok(Heard::Ended));
    let ended = said(running(&server.endpoint, not_started, id).map(|_| ()));
    assert!(ended.is_err(), "an ended terminal is not joined");
    let count = match server.client.call(Call::Terminals, WAIT).unwrap() {
        Reply::Terminals(list) => list.terminals.iter().filter(|terminal| terminal.running).count(),
        _ => usize::MAX,
    };
    assert_eq!(count, 0, "joining by id opens no terminal");
}
