//! The program that reads a project for work nobody watches, in the hull it really runs in.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::Stdio;

use ide_process::sandbox::{Hull, launcher, probe};

#[test]
fn the_files_program_reads_its_project_in_the_hull_and_nothing_else() {
    let path = std::env::var_os("PATH");
    let Some(shell) = launcher(path.as_deref()) else { return };
    // A container without namespaces starts no hull.
    if !probe(&shell).unwrap().status().unwrap().success() {
        return;
    }
    let dir = ide_core::testing::scratch("limited-files");
    for folder in ["project", "home", "temp"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
    }
    std::fs::write(dir.join("project/a.txt"), "hello\n").unwrap();
    std::fs::write(dir.join("other.txt"), "hush\n").unwrap();
    let program = Path::new(env!("CARGO_BIN_EXE_ide-server"));
    let project = dir.join("project");
    let hull = Hull::new(&[program.to_owned()], &dir.join("home"), &dir.join("temp"))
        .reads(std::slice::from_ref(&project))
        .launcher(&shell);
    let mut command = hull.command(program, &project).unwrap();
    command.arg(ide_server::LIMITED_FILES);
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut asks = child.stdin.take().unwrap();
    let mut answers = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut ask = |tool: &str, input: serde_json::Value| {
        writeln!(asks, "{}", serde_json::json!({"tool": tool, "input": input})).unwrap();
        let line = answers.next().expect("answers").unwrap();
        serde_json::from_str::<serde_json::Value>(&line).unwrap()
    };
    let read = ask("read_file", serde_json::json!({"path": "a.txt"}));
    assert!(read["text"].as_str().unwrap().contains("hello"), "{read}");
    let found = ask("grep", serde_json::json!({"pattern": "hel+o"}));
    assert!(found["text"].as_str().unwrap().contains("a.txt"), "{found}");
    let other = ask("read_file", serde_json::json!({"path": "../other.txt"}));
    assert!(
        other["failed"] == true && !other.to_string().contains("hush"),
        "{other}"
    );
    drop(asks);
    assert!(child.wait().unwrap().success());
}
