use ide_core::testing::{Scratch, eventually, scratch, script};

use super::*;

/// A program that greets, lists one tool and then does what `then` says with a call.
fn server(folder: &Scratch, then: &str) -> Program {
    let text = format!(
        r#"#!/bin/sh
while read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*) printf '{{"jsonrpc":"2.0","id":%s,"result":{{"protocolVersion":"2024-11-05"}}}}\n' "$id" ;;
    *notifications/initialized*) {then} ;;
  esac
done"#
    );
    Program {
        command: script(folder.path(), "server", &text).display().to_string(),
        args: Vec::new(),
    }
}

fn programs(silence: Duration) -> Programs {
    let mut programs = Programs::new(Box::new(|| std::env::vars().collect()));
    programs.silence = silence;
    programs
}

fn tool() -> Listed {
    Listed {
        name: "say".into(),
        title: None,
        description: String::new(),
        schema: json!({}),
        says_it_reads: false,
    }
}

fn has_ended(running: &Running) -> bool {
    Supervisor::global().wait(running.id, Duration::from_secs(10)).is_some()
}

#[test]
fn a_program_that_reads_nothing_any_more_is_given_up_and_started_anew() {
    let folder = scratch("program-stalled");
    let program = server(&folder, "exec sleep 60");
    let programs = programs(Duration::from_secs(5));
    let first = programs.of("c", &program, &BTreeMap::new()).unwrap();
    first.ready().unwrap();
    // More than any pipe holds.
    let long = json!({"text": "x".repeat(4 * 1024 * 1024)});
    let began = Instant::now();
    assert!(matches!(first.call(&tool(), &long), Err(Failure::Unclear(_))));
    assert!(began.elapsed() < Duration::from_secs(30));
    assert!(has_ended(&first));
    let next = programs.of("c", &program, &BTreeMap::new()).unwrap();
    assert!(!Arc::ptr_eq(&first, &next));
    next.ready().unwrap();
}

#[test]
fn a_program_that_never_answers_is_ended() {
    let folder = scratch("program-silent");
    let programs = programs(Duration::from_secs(5));
    let running = programs.of("c", &server(&folder, ":"), &BTreeMap::new()).unwrap();
    assert!(matches!(running.call(&tool(), &json!({})), Err(Failure::Unclear(_))));
    assert!(running.ended.load(Ordering::Acquire) && has_ended(&running));
}

#[test]
fn a_program_that_talks_without_being_asked_is_ended() {
    let folder = scratch("program-flood");
    let flood = r#"while :; do echo '{"jsonrpc":"2.0","id":"x","method":"ping"}'; done"#;
    let programs = programs(SILENCE);
    let running = programs.of("c", &server(&folder, flood), &BTreeMap::new()).unwrap();
    running.ready().unwrap();
    eventually(Duration::from_secs(20), "it is given up", || {
        running.ended.load(Ordering::Acquire)
    });
    assert!(has_ended(&running));
}

#[test]
fn no_more_waits_to_be_read_than_there_is_room_for() {
    let heard = |line: &str, count: usize| {
        let (send, lines) = sync_channel(WAITING);
        let heard = listen(line.repeat(count).as_bytes(), &send, &AtomicUsize::new(0));
        (heard, lines.try_iter().count())
    };
    let (asks, tells) = ("{\"id\":1}\n", "{\"method\":\"x\"}\n");
    assert_eq!(heard(asks, WAITING), (Heard::End, WAITING));
    assert_eq!(heard(asks, WAITING + 1), (Heard::TooMuch, WAITING));
    assert_eq!(heard(tells, 10 * WAITING), (Heard::End, 0));
    let long = format!("{{\"id\":1,\"x\":\"{}\"}}\n", "x".repeat(WAITING_BYTES / 4));
    assert_eq!(heard(&long, 4), (Heard::TooMuch, 3));
}
