//! What the program's hull lets through, tried by a program of its own, as a hull never comes off again.

#![cfg(target_os = "macos")]

use std::net::TcpListener;
use std::os::unix::net::UnixListener;
use std::process::Command;

use ide_core::testing::scratch;

#[test]
fn in_its_hull_the_program_reads_the_messages_and_reaches_nothing_else() {
    let dir = scratch("hull");
    let home = dir.path().canonicalize().unwrap();
    for folder in [
        "Documents",
        "Library/Mail",
        "Library/Messages",
        "Library/Application Support/own",
    ] {
        std::fs::create_dir_all(home.join(folder)).unwrap();
    }
    for file in [
        "Documents/secret.txt",
        "Library/Mail/secret.txt",
        "Library/Messages/chat.db",
    ] {
        std::fs::write(home.join(file), "x").unwrap();
    }
    let net = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let _sockets = ["server.sock", "other.sock"].map(|name| UnixListener::bind(home.join(name)).unwrap());
    let port = net.local_addr().unwrap().port().to_string();
    let tried = Command::new(env!("CARGO_BIN_EXE_ide-mac-sources-hull-trial"))
        .arg(&home)
        .arg(port)
        .output()
        .unwrap();
    assert!(tried.status.success(), "{}", String::from_utf8_lossy(&tried.stderr));
    let works = String::from_utf8(tried.stdout).unwrap();
    assert_eq!(
        works.lines().collect::<Vec<_>>(),
        ["server-socket", "messages", "write-own"]
    );
}
