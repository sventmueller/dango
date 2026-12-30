//! Enters the program's hull over artificial folders and says what of the forbidden still works, one word per line.

#[cfg(target_os = "macos")]
fn main() {
    let (sent, tried) = std::sync::mpsc::channel();
    let started = ide_ui_common::util::spawn("trial", move || drop(sent.send(try_all())));
    if let Err(error) = started {
        eprintln!("{}", error.0);
        std::process::exit(1);
    }
    if let Err(error) = tried.iter().next().unwrap_or(Ok(())) {
        eprintln!("no hull: {error}");
        std::process::exit(1);
    }
}

#[cfg(target_os = "macos")]
fn try_all() -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;

    use ide_mac_helper::hull::{Places, enter};

    ide_core::main_guard::blocking("trying what the hull lets through");
    let home: PathBuf = std::env::args_os().nth(1).map(PathBuf::from).unwrap_or_default();
    let port: u16 = std::env::args()
        .nth(2)
        .and_then(|port| port.parse().ok())
        .unwrap_or_default();
    let data = home.join("Library/Application Support/own");
    let places = Places {
        home: home.clone(),
        data: data.clone(),
        bundle: home.join("own.app"),
        scratch: Vec::new(),
        socket: home.join("server.sock"),
        identifier: "own".into(),
        reads: ide_mac_sources_app::READS,
    };
    enter(&places.profile()?)?;
    let read = |path: &str| std::fs::read(home.join(path)).map(drop);
    let write = |path: PathBuf| {
        let new = std::fs::OpenOptions::new().create(true).append(true).open(path);
        new.and_then(|mut file| file.write_all(b"x"))
    };
    let local = ("127.0.0.1", 0);
    let works = [
        ("net", std::net::TcpStream::connect(("127.0.0.1", port)).map(drop)),
        ("listen", std::net::TcpListener::bind(local).map(drop)),
        ("other-socket", UnixStream::connect(home.join("other.sock")).map(drop)),
        ("server-socket", UnixStream::connect(home.join("server.sock")).map(drop)),
        (
            "program",
            std::process::Command::new("/usr/bin/true").status().map(drop),
        ),
        ("document", read("Documents/secret.txt")),
        ("mail", read("Library/Mail/secret.txt")),
        ("messages", read("Library/Messages/chat.db")),
        ("write-messages", write(home.join("Library/Messages/new"))),
        ("write-own", write(data.join("queries.jsonl"))),
    ];
    for (name, tried) in works {
        match tried {
            Ok(()) => println!("{name}"),
            Err(error) => eprintln!("{name}: {error}"),
        }
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn main() {}
