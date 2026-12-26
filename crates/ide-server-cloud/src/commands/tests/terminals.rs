use std::io::Read as _;
use std::os::unix::net::UnixStream;

use ide_server_common::seats::Seats;
use ide_server_terminals::Asked;

use super::*;
use crate::testing::Server;

/// What a terminal writes, read as it comes.
struct Watched {
    output: UnixStream,
    seen: Vec<u8>,
}

impl Watched {
    fn terminal(hub: &Server, id: u64) -> Watched {
        let (server, output) = UnixStream::pair().unwrap();
        output.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        let asked = Asked {
            terminal: id,
            size: (80, 24),
            frames: None,
        };
        let seat = Seats::new(1).take().unwrap();
        hub.terminals().attach(1, &asked, (server, seat), Vec::new()).unwrap();
        Watched {
            output,
            seen: Vec::new(),
        }
    }

    fn sees(&mut self, text: &str) {
        let mut buffer = [0; 1024];
        while !String::from_utf8_lossy(&self.seen).contains(text) {
            let read = self.output.read(&mut buffer).unwrap();
            assert!(read > 0, "the terminal ended before {text}");
            self.seen.extend(&buffer[..read]);
        }
    }
}

/// A terminal in which `cat -v` runs in front and alone shows what is typed.
fn terminal_of_cat(hub: &Server, folder: &Path) -> (u64, Watched) {
    let id = open_terminal(hub.terminals(), folder, "stty -echo; echo ready; exec cat -v");
    let mut watched = Watched::terminal(hub, id);
    watched.sees("ready");
    assert!(hub.terminals().type_bytes(id, b"first\n"));
    watched.sees("first");
    (id, watched)
}

#[test]
fn the_servers_own_terminal_takes_lines_and_ctrl_c_and_shows_its_tail() {
    let dir = ide_core::testing::Scratch::new("carry-terminal");
    let hub = Server::new();
    let (id, _watched) = terminal_of_cat(&hub, dir.path());
    let ids = mac().ids();
    let session = ids.terminal(id);
    let hello = Action::TypeLine {
        session: session.clone(),
        text: "hello".into(),
        running: tail(&hub, &ids, &session).and_then(|tail| tail.running),
    };
    assert_eq!(carry(&hub, &mac(), &[], &hello), Handled::Done);
    let mut lines = Vec::new();
    eventually(Duration::from_secs(30), "the typed line shows", || {
        lines = tail(&hub, &ids, &session).map(|tail| tail.lines).unwrap_or_default();
        lines.iter().any(|line| line.contains("hello"))
    });
    assert!(
        !lines.last().is_some_and(|line| line.trim().is_empty()),
        "no blank lines at the end"
    );
    let elsewhere = Action::TypeLine {
        session: session.clone(),
        text: "ls".into(),
        running: Some("no-such-program-runs".into()),
    };
    assert_eq!(
        carry(&hub, &mac(), &[], &elsewhere),
        refused(t("Im Terminal läuft inzwischen etwas anderes."))
    );
    let fetched = carry(
        &hub,
        &mac(),
        &[],
        &Action::Fetch(Want::Terminal {
            session: session.clone(),
        }),
    );
    assert!(matches!(fetched, Handled::Detail(Detail::Text(_))), "{fetched:?}");
    let interrupt = Action::Interrupt {
        session: session.clone(),
    };
    assert_eq!(carry(&hub, &mac(), &[], &interrupt), Handled::Done);
    hub.tabs().opened(
        dir.path(),
        ide_server_tabs::Tab::new(Kind::Terminal, "sh", Backing::Terminal(id), None, None),
    );
    let close = Action::Close {
        session: session.clone(),
    };
    assert_eq!(carry(&hub, &mac(), &[], &close), Handled::Done);
    assert!(tail(&hub, &ids, &session).is_none(), "closed");
    assert!(hub.tabs().kept().workspaces.is_empty(), "its tab went with it");
}

#[test]
fn the_servers_own_terminal_takes_keys_and_a_text_of_several_lines() {
    let dir = ide_core::testing::Scratch::new("carry-typing");
    let hub = Server::new();
    let (id, mut watched) = terminal_of_cat(&hub, dir.path());
    let ids = mac().ids();
    let session = ids.terminal(id);
    let running = || tail(&hub, &ids, &session).and_then(|tail| tail.running);
    let text = |text: &str, running| Action::TypeText {
        session: session.clone(),
        text: text.into(),
        enter: true,
        running,
    };
    let keys = |keys: Vec<TypedKey>, running| Action::TypeKeys {
        session: session.clone(),
        keys,
        running,
    };
    let did = |action: &Action| carry(&hub, &mac(), &[], action);
    assert_eq!(did(&text("red\ngreen", running())), Handled::Done);
    watched.sees("green");
    assert_eq!(
        did(&keys(vec![TypedKey::Up, TypedKey::Enter], running())),
        Handled::Done
    );
    watched.sees("^[[A");
    let elsewhere = refused(t("Im Terminal läuft inzwischen etwas anderes."));
    let other = || Some("no-such-program-runs".to_owned());
    assert_eq!(did(&text("rm", other())), elsewhere);
    assert_eq!(
        did(&text("a\u{1b}[A", running())),
        refused(t("Der Text darf keine Steuerzeichen enthalten."))
    );
    assert_eq!(
        did(&keys(vec![TypedKey::Up; ide_companion::MOST_KEYS + 1], running())),
        refused(t("Das sind zu viele Tasten auf einmal."))
    );
    hub.terminals().close(id);
}
