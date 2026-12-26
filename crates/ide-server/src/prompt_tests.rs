//! What becomes over a restart of the prompts the server answered for (C1, F2), with the tabs it starts again.

use std::path::Path;
use std::sync::Arc;

use ide_core::testing::Scratch;
use ide_server_agents::kept_prompts;
use ide_server_agents::run_once::{Begun, Prompted, STOPPED};
use ide_server_agents::testing::{
    CONVERSATION, WAIT, claude_stand_in, end, login, once, record, sent, start_launch, thread, until, warns,
};
use ide_session::{Command, Prompt, Reply as SessionReply};
use ide_thread::Attachment;
use ide_wire::{Content, NewTab, Opening, Reply, refusal};

use crate::hub::Hub;
use crate::origin::local;
use crate::tabs::workspace_list::{Remembered, Trust};

/// A hub that keeps its state in `file` and trusts `folder`, as a server started again.
fn restarted(file: &Path, folder: &Path) -> Arc<Hub> {
    let hub = Hub::new("9.9.9", |_| {});
    let trust = Arc::new(Remembered::default());
    trust.trust(folder).expect("trusted");
    hub.tabs().use_trust(trust);
    hub.keep_tabs(file.to_path_buf());
    hub
}

fn taken(reply: &Reply) -> bool {
    let Reply::Answer(Some(json)) = reply else {
        return false;
    };
    matches!(json.read(), Ok(SessionReply::Done))
}

fn with_image(text: &str) -> Prompt {
    let mut prompt = Prompt::new(text);
    prompt.message.attachments.push(Attachment::Image {
        name: None,
        media_type: "image/png".into(),
        data: Arc::from(b"png".to_vec()),
    });
    prompt
}

/// Copies what the server keeps on its disk aside, as it stands when the server stops at once.
fn crash_copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to.join("server-prompts")).expect("a folder");
    for name in ["server-session-calls.json", "server-state.json"] {
        std::fs::copy(from.join(name), to.join(name)).expect("copied");
    }
    let logs = |state: &Path| crate::journal::logs_of(&state.join("server-session-calls.json"));
    for (log, copy) in logs(from).iter().zip(logs(to)) {
        if log.exists() {
            std::fs::copy(log, copy).expect("copied");
        }
    }
    for file in std::fs::read_dir(from.join("server-prompts")).expect("the prompts' folder") {
        let file = file.expect("a file").path();
        std::fs::copy(&file, to.join("server-prompts").join(file.file_name().expect("a name"))).expect("copied");
    }
}

#[test]
fn a_prompt_answered_for_outlives_a_restart_and_waits_in_the_tab_started_again() {
    let dir = Scratch::new("server-prompts-restart");
    let folder = dir.path().join("app");
    std::fs::create_dir_all(&folder).expect("a folder");
    let state = dir.path().join("before");
    let before = restarted(&state.join("server-state.json"), &folder);
    let workspace = before.tabs().list_for_test(&folder, true);
    let opening = Opening::Agent {
        agent: "claude".into(),
        launch: Some(Content::of(&claude_stand_in(&folder)).expect("serializes")),
    };
    let new = NewTab {
        once: "k-1".into(),
        workspace,
        opening,
        title: None,
        at: None,
    };
    let Reply::Tab(tab) = crate::tab_calls::answer(before.work(), crate::calls::TabCall::Open(new), &local()) else {
        panic!("no tab");
    };
    let session = tab.session.expect("runs");
    // The stand-in never ends a turn: the first prompt goes out, those after it wait.
    let first = Command::Send(Prompt::new("first"));
    assert!(sent(&once(before.agents(), session, &first, "m-1")));
    for (prompt, id) in [(with_image("second"), "m-2"), (Prompt::new("third"), "m-3")] {
        assert!(sent(&once(before.agents(), session, &Command::Send(prompt), id)));
    }
    until(before.agents(), session, "its agent took the first", || {
        !before.agents().holds_prompt("session:m-1")
    });
    assert!(
        before.agents().holds_prompt("session:m-2"),
        "on the disk before its answer left (C1)"
    );
    assert!(before.agents().holds_prompt("session:m-3"));
    // The call of the third as if the server stopped before its end reached the disk.
    before.agents().sent_once().drop_it("session:m-3");
    assert_eq!(
        before.agents().sent_once().begin(
            "session:m-3",
            ide_core::clock::now_ms_f64(),
            crate::agents::Clock::UNKNOWN,
            None
        ),
        Begun::New
    );
    let print = kept_prompts::print(&Prompt::new("third").message);
    let prompted = Prompted {
        print,
        before: 0,
        session: Some(session),
    };
    before.agents().sent_once().note_prompt("session:m-3", prompted);
    before.agents().sent_once().flush();
    let crashed = dir.path().join("after");
    crash_copy(&state, &crashed);
    crate::tab_calls::close(before.work(), &tab.id, &local());
    assert!(
        !before.agents().holds_prompt("session:m-2"),
        "a closed tab's prompts go with it"
    );
    drop(before);

    let after = restarted(&crashed.join("server-state.json"), &folder);
    after.agents().resumed();
    let again = after.tabs().tab(&tab.id).expect("the tab is kept").1;
    let resumed = again
        .session
        .expect("the server started the tab with waiting prompts itself");
    // A question to the agents' thread runs after the jobs that put the prompts back in.
    let _ = crate::sessions::command(after.agents(), resumed, Command::Thread);
    let second = after.agents().prompt_queued_in("session:m-2");
    assert!(
        second.is_none_or(|queued| queued == resumed),
        "in the tab started again, or let go once it went out"
    );
    assert_eq!(
        after.agents().prompt_queued_in("session:m-3"),
        Some(resumed),
        "behind it, in its order"
    );
    assert!(
        sent(&once(after.agents(), resumed, &first, "m-1")),
        "a repeat under the id on the new session hears the first answer and does not run (C5, F2)"
    );
    assert!(
        taken(&once(
            after.agents(),
            resumed,
            &Command::Send(Prompt::new("third")),
            "m-3"
        )),
        "one that ran at the stop counts as taken, as it waits on the server, in the answer a prompt gets (F2)"
    );
    assert_eq!(
        after.agents().prompt_queued_in("session:m-3"),
        Some(resumed),
        "and was not queued twice"
    );
    crate::tab_calls::close(after.work(), &tab.id, &local());
}

#[test]
fn a_prompt_left_waiting_by_a_restart_goes_with_its_workspace() {
    let dir = Scratch::new("server-prompts-removed");
    let folder = dir.path().join("app");
    std::fs::create_dir_all(&folder).expect("a folder");
    let state = dir.path().join("before");
    let before = restarted(&state.join("server-state.json"), &folder);
    let workspace = before.tabs().list_for_test(&folder, true);
    let opening = Opening::Agent {
        agent: "claude".into(),
        launch: Some(Content::of(&claude_stand_in(&folder)).expect("serializes")),
    };
    let new = NewTab {
        once: "k-1".into(),
        workspace: workspace.clone(),
        opening,
        title: None,
        at: None,
    };
    let Reply::Tab(tab) = crate::tab_calls::answer(before.work(), crate::calls::TabCall::Open(new), &local()) else {
        panic!("no tab");
    };
    let session = tab.session.expect("runs");
    for (text, key) in [("first", "m-1"), ("second", "m-2")] {
        assert!(sent(&once(
            before.agents(),
            session,
            &Command::Send(Prompt::new(text)),
            key
        )));
    }
    before.agents().sent_once().flush();
    let crashed = dir.path().join("after");
    crash_copy(&state, &crashed);
    crate::tab_calls::close(before.work(), &tab.id, &local());
    drop(before);

    let after = restarted(&crashed.join("server-state.json"), &folder);
    assert!(after.agents().holds_prompt("session:m-2"), "it waits without a session");
    let remove = crate::calls::WorkspaceCall::Remove {
        id: workspace,
        stop: true,
    };
    let removed = crate::workspaces::answer(after.work(), after.factory(), remove, &crate::origin::client());
    assert_eq!(removed, Reply::Done);
    assert!(!after.agents().holds_prompt("session:m-2"));
}

#[test]
fn a_prompt_taken_before_is_taken_for_the_client_too_by_whichever_method_it_comes_again() {
    let dir = Scratch::new("server-prompts-recovered-wire");
    let hub = Hub::new("9.9.9", |_| {});
    let session = start_launch(hub.agents(), &claude_stand_in(dir.path()));
    let (ours, theirs) = std::os::unix::net::UnixStream::pair().expect("a pair");
    let serving = Arc::clone(&hub);
    std::thread::spawn(move || {
        crate::serve::accept(&serving, theirs, crate::origin::Origin::Local, crate::serve::seat())
    });
    let client = crate::Client::over(ours, ide_wire::ClientKind::Mac, "1").expect("protocol 6");
    let ask = |command: &Command, once: &str| match client.command_once(session, once, command, WAIT) {
        crate::SessionOutcome::Answered(reply) => reply,
        other => panic!("not taken: {other:?}"),
    };
    let prompt = Prompt::new("which");
    let (send, steer) = (Command::Send(prompt.clone()), Command::Steer(prompt.message));
    let SessionReply::Sent(Ok(turn)) = ask(&send, "w-1") else {
        panic!("the prompt begins a turn");
    };
    assert!(
        matches!(ask(&steer, "w-1"), SessionReply::Sent(Ok(again)) if again == turn),
        "what it got the first time (E457)"
    );
    until(hub.agents(), session, "the prompt shows", || {
        kept_prompts::count_prints(&thread(hub.agents(), session), "which") == 1
    });
    let unclear = || {
        let why = ide_wire::Refusal::coded(refusal::UNCLEAR, STOPPED);
        hub.agents().sent_once().end("session:w-1", &Reply::Refused(why));
    };
    unclear();
    assert!(
        matches!(ask(&send, "w-1"), SessionReply::Done),
        "it went out, not refused"
    );
    unclear();
    assert!(matches!(ask(&steer, "w-1"), SessionReply::Steered(Ok(None))));
    drop(client);
    end(hub.agents(), session);
}

/// The id the one prompt kept in `state` went to its agent under, and whether it is noted as handed over.
fn kept_on_disk(state: &Path) -> (String, bool) {
    let files = ide_core::atomic_write::json_files(&state.join("server-prompts")).expect("the prompts");
    let [file] = files.as_slice() else {
        panic!("one prompt: {files:?}");
    };
    let head: serde_json::Value = serde_json::from_slice(&std::fs::read(file).expect("read")).expect("a head");
    let message: ide_thread::UserMessage =
        serde_json::from_str(&head["prompt"]["message"].to_string()).expect("a message");
    let id = message.goes_as().expect("an id").to_owned();
    (id, !head["handed"].is_null())
}

/// What becomes of a prompt that was handed to a Claude which showed nothing of it before the server was killed, with
/// the record `record` makes of its id in the folder for records; the server that started again and the tab's session.
/// Everything lies in `dir`.
fn crashed_after_the_handover(dir: &Scratch, record: impl Fn(&Path, &Path, &str)) -> (Arc<Hub>, u64, String) {
    let folder = dir.path().join("app");
    std::fs::create_dir_all(&folder).expect("a folder");
    let config = dir.path().join("config");
    let state = dir.path().join("before");
    let before = restarted(&state.join("server-state.json"), &folder);
    let workspace = before.tabs().list_for_test(&folder, true);
    let mut launch = claude_stand_in(&folder);
    std::fs::write(folder.join("silent"), "").expect("it shows nothing");
    launch.session_id = Some(CONVERSATION.into());
    let new = NewTab {
        once: "k-1".into(),
        workspace,
        opening: Opening::Agent {
            agent: "claude".into(),
            launch: Some(Content::of(&launch).expect("serializes")),
        },
        title: None,
        at: None,
    };
    let Reply::Tab(tab) = crate::tab_calls::answer(before.work(), crate::calls::TabCall::Open(new), &local()) else {
        panic!("no tab");
    };
    let session = tab.session.expect("runs");
    assert!(sent(&once(
        before.agents(),
        session,
        &Command::Send(Prompt::new("handed")),
        "h-1"
    )));
    until(before.agents(), session, "it went to the agent", || {
        kept_prompts::count_prints(&thread(before.agents(), session), "handed") == 1
    });
    assert!(
        before.agents().holds_prompt("session:h-1"),
        "handed over is not taken (E474)"
    );
    before.agents().sent_once().flush();
    let crashed = dir.path().join("after");
    crash_copy(&state, &crashed);
    let (id, handed) = kept_on_disk(&crashed);
    assert!(handed, "noted before it went");
    crate::tab_calls::close(before.work(), &tab.id, &local());
    drop(before);
    record(&config, &folder, &id);
    std::fs::remove_file(folder.join("silent")).expect("it shows what it takes from now on");

    let after = Hub::new("9.9.9", |_| {});
    let trust = Arc::new(Remembered::default());
    trust.trust(&folder).expect("trusted");
    after.tabs().use_trust(trust);
    after.agents().assume_login_environment(login(&config));
    after.keep_tabs(crashed.join("server-state.json"));
    after.agents().resumed();
    let again = after.tabs().tab(&tab.id).expect("the tab is kept").1;
    let session = again.session.expect("the server started it to find out");
    (after, session, tab.id)
}

#[test]
fn a_prompt_claude_recorded_before_the_crash_does_not_go_again() {
    let recorded = |config: &Path, folder: &Path, id: &str| record(config, folder, &format!("{{\"uuid\":\"{id}\"}}"));
    let dir = Scratch::new("server-handed-recorded");
    let (hub, session, tab) = crashed_after_the_handover(&dir, recorded);
    assert!(!hub.agents().holds_prompt("session:h-1"));
    assert_eq!(
        kept_prompts::count_prints(&thread(hub.agents(), session), "handed"),
        0,
        "not sent again"
    );
    crate::tab_calls::close(hub.work(), &tab, &local());
}

#[test]
fn a_prompt_claudes_record_lacks_after_the_crash_goes_again() {
    let recorded = |config: &Path, folder: &Path, _: &str| record(config, folder, "{\"uuid\":\"another\"}");
    let dir = Scratch::new("server-handed-lost");
    let (hub, session, tab) = crashed_after_the_handover(&dir, recorded);
    until(hub.agents(), session, "its agent took it", || {
        !hub.agents().holds_prompt("session:h-1")
    });
    assert_eq!(kept_prompts::count_prints(&thread(hub.agents(), session), "handed"), 1);
    crate::tab_calls::close(hub.work(), &tab, &local());
}

#[test]
fn a_prompt_without_a_record_after_the_crash_is_told_as_unclear_until_the_user_goes_on() {
    let dir = Scratch::new("server-handed-unclear");
    let (hub, session, tab) = crashed_after_the_handover(&dir, |_, _, _| {});
    assert!(
        warns(hub.agents(), session, "ist unklar") && warns(hub.agents(), session, "handed"),
        "with its text"
    );
    assert_eq!(
        kept_prompts::count_prints(&thread(hub.agents(), session), "handed"),
        0,
        "never sent on suspicion"
    );
    assert!(hub.agents().holds_prompt("session:h-1"));
    assert!(sent(&once(
        hub.agents(),
        session,
        &Command::Send(Prompt::new("go on")),
        "h-2"
    )));
    until(hub.agents(), session, "the user went on", || {
        !hub.agents().holds_prompt("session:h-1")
    });
    crate::tab_calls::close(hub.work(), &tab, &local());
}
