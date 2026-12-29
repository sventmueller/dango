//! What the server carries out by itself beside threads: terminals, automations, earlier threads and notifications.

use std::io::{BufRead, BufReader, Write};

use ide_server_agents::testing::{CONVERSATION, record};

use super::*;

/// A named pipe in `folder`, whose ends open together.
fn pipe(folder: &std::path::Path, name: &str) -> PathBuf {
    let path = folder.join(name);
    let made = std::process::Command::new("/usr/bin/mkfifo").arg(&path).status();
    assert!(made.expect("runs").success());
    path
}

#[test]
fn a_terminal_takes_what_the_user_agreed_to_and_no_other_is_typed_into() {
    let served = Served::new("tools-typing");
    let (ready, typed) = (pipe(&served.folder, "ready"), pipe(&served.folder, "typed"));
    let (told, _) = served.asked("run_in_terminal", json!({"command": "cat ready - > typed"}), ONCE);
    told.expect("runs");
    let typed = std::fs::File::open(typed).expect("the shell writes into it");
    // Only a cat that runs opens the other end.
    let mut ready = std::fs::OpenOptions::new()
        .write(true)
        .open(ready)
        .expect("cat reads it");
    ready.write_all(b"ready\n").expect("written");
    let mut lines = BufReader::new(typed).lines();
    assert_eq!(lines.next().expect("a line").expect("read"), "ready");
    // Not before cat read from it, as macOS may lose the end of a pipe that is closed as soon as it opened.
    drop(ready);

    let id = served.hub.terminals().list().pop().expect("it runs").id;
    let id = served.hub.companion().identity().ids().terminal(id);
    let hello = || json!({"terminal": id, "text": "hello"});
    let (told, card) = served.asked("type_in_terminal", hello(), refuse());
    assert!(told.is_err(), "{told:?}");
    assert_eq!(card.input["command"], "hello ⏎", "the user reads the whole text");
    let (told, _) = served.asked("type_in_terminal", json!({"terminal": id, "text": "after"}), ONCE);
    told.expect("typed");
    assert_eq!(
        lines.next().expect("a line").expect("read"),
        "after",
        "nothing refused came"
    );

    let own = || served.inside(&served.thread);
    let why = served.unasked(own(), "type_in_terminal", json!({"terminal": "elsewhere", "text": "x"}));
    assert!(why.is_err(), "{why:?}");
    let (told, _) = served.asked("close_terminal", json!({"terminal": id}), ONCE);
    told.expect("closed");
}

#[test]
fn an_automation_is_made_shown_and_removed_with_the_users_word_where_the_server_keeps_them() {
    let served = Served::new("tools-automations");
    let own = || served.inside(&served.thread);
    let nightly = || json!({"name": "Nightly", "script": "make test", "at": "03:00", "days": ["mon"]});
    let why = served
        .unasked(own(), "set_automation", nightly())
        .expect_err("the server read none yet");
    assert!(why.contains("could not read"), "{why}");

    crate::automations::start(&served.hub, served.dir.path().join("server-automations.json"));
    let listed = || served.unasked(own(), "automations", json!({})).expect("listed");
    let (told, _) = served.asked("set_automation", nightly(), refuse());
    assert!(told.is_err() && !listed().contains("Nightly"));
    let (told, card) = served.asked("set_automation", nightly(), ONCE);
    told.expect("kept");
    assert_eq!(card.input["command"], "make test", "the user reads the whole script");
    assert!(listed().contains("Nightly"));

    let kept = || served.hub.automations().state().book.listed(0).automations;
    let id = kept().pop().expect("kept").automation.id;
    let (told, _) = served.asked("set_automation", json!({"id": id, "on": false}), ONCE);
    told.expect("changed");
    let changed = kept().pop().expect("kept").automation;
    assert!(
        !changed.on && changed.work.text() == "make test",
        "the rest stays: {changed:?}"
    );
    let freer = json!({"name": "Free", "prompt": "Go", "agent": "claude", "mode": "bypassPermissions", "at": "03:00"});
    let why = served
        .unasked(own(), "set_automation", freer)
        .expect_err("freer than its author");
    assert!(why.contains("more than you may"), "{why}");
    let (told, _) = served.asked("remove_automation", json!({"id": id}), ONCE);
    told.expect("removed");
    assert!(kept().is_empty());
}

#[test]
fn an_earlier_thread_is_found_by_what_was_said_and_read() {
    let served = Served::new("tools-past");
    let said = |kind: &str, content: Value| {
        json!({
            "type": kind, "uuid": format!("{kind}-1"), "sessionId": CONVERSATION, "cwd": served.folder,
            "timestamp": "2026-12-01T10:00:00.000Z",
            "message": {"role": kind, "id": "m-1", "content": content},
        })
        .to_string()
    };
    let lines = [
        said("user", json!("Why does the Zebra test fail?")),
        said("assistant", json!([{"type": "text", "text": "The clock is wrong."}])),
    ];
    record(
        &served.dir.path().join("config"),
        &served.folder,
        &(lines.join("\n") + "\n"),
    );
    let own = || served.inside(&served.thread);
    let search = |query: &str| {
        served
            .unasked(own(), "past_threads", json!({"query": query}))
            .expect("searched")
    };
    let found = search("zebra TEST");
    assert!(
        found.contains(CONVERSATION) && found.contains("Why does the Zebra test fail?"),
        "{found}"
    );
    assert!(!search("giraffe").contains(CONVERSATION));
    let read = served
        .unasked(own(), "read_thread", json!({"thread": CONVERSATION}))
        .expect("read");
    assert!(
        read.contains("no longer open") && read.contains("The clock is wrong."),
        "{read}"
    );
}

#[test]
fn a_notification_needs_no_app_and_an_untrusted_folder_is_not_even_asked_about() {
    let served = Served::new("tools-notify");
    let own = || served.inside(&served.thread);
    let told = served.unasked(own(), "notify_user", json!({"text": "Tests are green."}));
    assert_eq!(told.is_ok(), cfg!(target_os = "macos"), "{told:?}");
    let long = served.unasked(own(), "notify_user", json!({"text": "x".repeat(301)}));
    assert!(long.is_err());
    let elsewhere = served.dir.path().display().to_string();
    let why = served
        .unasked(own(), "open_workspace", json!({"folder": elsewhere}))
        .expect_err("not trusted");
    assert!(why.contains("does not trust"), "{why}");
}

#[test]
fn an_agent_in_the_servers_own_folder_belongs_to_no_project_also_inside_a_trusted_one() {
    let served = Served::new("tools-apart");
    let own = served.folder.join("own");
    std::fs::create_dir_all(own.join("notes")).expect("a folder");
    let known = |folder: &std::path::Path| {
        let hello = Hello {
            folder: folder.to_path_buf(),
            ..served.outside()
        };
        super::super::calls::who(&served.hub, &hello, "7.7", &[]).is_ok()
    };
    assert!(known(&own), "it is a folder of the project");
    served.hub.tabs().keep_apart(&own);
    assert!(!known(&own) && !known(&own.join("notes")));
    assert!(known(&served.folder));
}
