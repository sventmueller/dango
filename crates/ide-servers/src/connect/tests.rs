use std::io::Read;
use std::time::Duration;

use ide_remote::Target;
use ide_wire::{Call, NewWorkspace, Reply};

use super::*;

const WAIT: Duration = Duration::from_secs(10);

/// A served hub with nothing kept on disk, and a client of it as the bridge would give one.
fn served(name: &str) -> (ide_core::testing::Scratch, Client) {
    let dir = ide_core::testing::Scratch::new(name);
    let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let hub = ide_server::Hub::new("9.9.9", |_| {});
    ide_server::serve(endpoint.listen().unwrap(), hub).unwrap();
    let client = Client::connect(&endpoint, ClientKind::Bridge, "1").unwrap();
    (dir, client)
}

/// A connection to a port of this Mac nothing listens on, with none of the user's ssh configuration.
fn refused(dir: &std::path::Path) -> Arc<Connection> {
    let target = Target {
        host: "127.0.0.1".into(),
        port: Some(1),
        user: Some("dev".into()),
        folder: String::new(),
    };
    let options = ["-F", "/dev/null", "-o", "BatchMode=yes"].map(String::from).to_vec();
    Connection::with_options(target, dir.join("c"), Vec::new(), options, None)
}

#[test]
fn a_machine_without_a_server_for_it_is_told_apart_from_one_the_app_carries_none_for() {
    assert_eq!(
        carried(None, |_| None).unwrap_err().0,
        t("Für diesen Rechner gibt es keinen Server.")
    );
    assert_eq!(
        carried(Some("x86_64"), |_| None).unwrap_err().0,
        t("Diese App bringt keinen Server für den Rechner mit."),
        "the app brings one for another processor only"
    );
    let carries = |arch: &str| (arch == "aarch64").then(|| PathBuf::from("/s/aarch64"));
    assert_eq!(carried(Some("aarch64"), carries).unwrap(), PathBuf::from("/s/aarch64"));
}

#[test]
fn a_failed_install_says_why() {
    assert!(
        not_installed(ide_remote::server::Failed::CannotRun)
            .0
            .contains("noexec")
    );
    assert_eq!(
        not_installed(ide_remote::server::Failed::Other("disk full".into())).0,
        "disk full"
    );
    assert_eq!(said("x").0, "x");
}

#[test]
fn a_machine_that_refuses_ssh_is_not_reached() {
    let dir = ide_core::testing::Scratch::new("srv-refused");
    let connection = refused(dir.path());
    assert!(opened(&connection).is_err());
    assert!(
        reach(&connection, |_| None, "1").is_err(),
        "it gives up before it probes"
    );
}

#[test]
fn a_server_that_lists_no_workspaces_counts_as_too_old_and_one_that_is_away_does_not() {
    let (_dir, client) = served("srv-usable");
    assert!(usable(Ok(client)).is_ok());
    let dir = ide_core::testing::Scratch::new("srv-without");
    let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let listener = endpoint.listen().unwrap();
    let serving = std::thread::spawn(move || {
        let (mut stream, _) = listener.listener.accept().unwrap();
        let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
        let _ = ide_process::framing::read(&mut reader);
        let welcome = ide_wire::Welcome::new("1", "9.9.9", ide_wire::PROTOCOL, ide_wire::Capabilities::default());
        let reply = Reply::Welcome(welcome);
        std::io::Write::write_all(
            &mut stream,
            &ide_wire::Message::Reply { id: 1, reply }.to_frame().unwrap(),
        )
        .unwrap();
    });
    let client = Client::connect(&endpoint, ClientKind::Bridge, "1").unwrap();
    assert!(matches!(usable(Ok(client)), Err(Lost::Mismatch(_))));
    serving.join().unwrap();
    let away = ConnectError::Unreachable(std::io::ErrorKind::NotFound.into());
    assert!(matches!(usable(Err(away)), Err(Lost::Away(_))));
}

#[test]
fn a_bridge_without_a_connection_ends_at_once() {
    let dir = ide_core::testing::Scratch::new("srv-bridge");
    let connection = refused(dir.path());
    let mut ours = bridge(&connection).unwrap();
    ours.set_read_timeout(Some(WAIT)).unwrap();
    let mut read = Vec::new();
    assert!(
        ours.read_to_end(&mut read).is_ok(),
        "ssh ends, and with it the bridge's end"
    );
}

#[test]
fn the_app_names_the_central_workspace_and_hears_its_news() {
    let news = Event::Addon {
        addon: capability::CENTRAL.into(),
        event: ide_wire::Content::of(&serde_json::json!({"method": "news", "params": {}})).unwrap(),
    };
    let (ours, mut theirs) = UnixStream::pair().unwrap();
    let (heeds, waits) = mpsc::channel::<()>();
    let told = news.clone();
    let serving = std::thread::spawn(move || {
        let mut reader = std::io::BufReader::new(theirs.try_clone().unwrap());
        let hello = ide_process::framing::read(&mut reader).unwrap().unwrap();
        let mut say = |message: ide_wire::Message| {
            std::io::Write::write_all(&mut theirs, &message.to_frame().unwrap()).unwrap();
        };
        let welcome = ide_wire::Welcome::new("1", "9.9.9", ide_wire::PROTOCOL, ide_wire::Capabilities::default());
        let reply = Reply::Welcome(welcome);
        say(ide_wire::Message::Reply { id: 1, reply });
        waits.recv().unwrap();
        say(ide_wire::Message::Event(told));
        hello
    });
    let open = || ours.try_clone();
    let client = Client::reach_for(open, ClientKind::Bridge, "1", &[capability::CENTRAL]).unwrap();
    let (tx, rx) = mpsc::channel();
    listen(&client, move |heard| {
        let _ = tx.send(heard);
    });
    heeds.send(()).unwrap();
    assert_eq!(rx.recv_timeout(WAIT), Ok(Heard::Addon(Box::new(news))));
    let hello = String::from_utf8_lossy(&serving.join().unwrap()).into_owned();
    assert!(hello.contains(&format!("\"{}\"", capability::CENTRAL)), "{hello}");
}

#[test]
fn the_app_hears_a_changed_list_and_the_end_of_the_connection() {
    let (dir, client) = served("srv-hear");
    let (tx, rx) = mpsc::channel();
    listen(&client, move |heard| {
        let _ = tx.send(heard);
    });
    let new = NewWorkspace {
        folder: dir.path().to_path_buf(),
        name: None,
        make_folder: false,
        trust: false,
    };
    assert!(matches!(
        client.call(Call::CreateWorkspace(new), WAIT),
        Ok(Reply::Workspace(_))
    ));
    assert_eq!(rx.recv_timeout(WAIT), Ok(Heard::ListChanged));
    drop(client);
    let ended = std::iter::from_fn(|| rx.recv_timeout(WAIT).ok()).find(|heard| *heard == Heard::Ended);
    assert_eq!(ended, Some(Heard::Ended));
}

#[test]
fn the_list_is_read_from_the_server() {
    let (dir, client) = served("srv-listed");
    let empty = listed(&client).expect("a list");
    assert!(empty.workspaces.is_empty());
    let new = NewWorkspace {
        folder: dir.path().to_path_buf(),
        name: Some("Here".into()),
        make_folder: false,
        trust: false,
    };
    let made = client.call(Call::CreateWorkspace(new), WAIT);
    let Ok(Reply::Workspace(made)) = made else {
        panic!("not made: {made:?}");
    };
    let read = listed(&client).expect("a list");
    let ids: Vec<String> = read.workspaces.into_iter().map(|listed| listed.id).collect();
    assert_eq!(ids, [made.id]);
}
