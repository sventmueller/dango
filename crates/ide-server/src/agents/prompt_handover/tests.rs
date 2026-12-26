use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ide_core::testing::Scratch;
use ide_session::{Command, Prompt, Reply as SessionReply};
use ide_thread::{Attachment, EntryKind, Notice};
use ide_wire::{Content, NewTab, Opening, Reply, refusal};

use super::super::run_once::{Begun, Prompted};
use super::super::{Caller, kept_prompts};
use crate::cloud::snapshot::tests::claude_stand_in;
use crate::hub::Hub;
use crate::origin::local;
use crate::tabs::workspace_list::{Remembered, Trust};

mod handed_back;

const WAIT: Duration = Duration::from_secs(30);

/// A hub that keeps its state in `file` and trusts `folder`, as a server started again.
fn restarted(file: &Path, folder: &Path) -> Arc<Hub> {
    let hub = Hub::new("9.9.9", |_| {});
    let trust = Arc::new(Remembered::default());
    trust.trust(folder).expect("trusted");
    hub.tabs().use_trust(trust);
    hub.keep_tabs(file.to_path_buf());
    hub
}

/// Sends `command` to session `session` under the client's id `once` and waits for the answer.
fn once(hub: &Hub, session: u64, command: &Command, once: &str) -> Reply {
    once_by(hub, 1, session, command, once)
}

/// Client `client` of this machine.
fn caller(client: u64) -> Caller {
    Caller {
        client,
        actor: local(),
        here: true,
    }
}

/// [`once`] as client `client`.
fn once_by(hub: &Hub, client: u64, session: u64, command: &Command, once: &str) -> Reply {
    let (tell, heard) = std::sync::mpsc::channel();
    hub.agents().command_once(
        (caller(client), session),
        &Content::of(command).expect("serializes"),
        (once, crate::agents::Clock::UNKNOWN),
        Box::new(move |reply| {
            let _ = tell.send(reply);
        }),
    );
    heard.recv_timeout(WAIT).expect("an answer")
}

/// Lets the agents' thread work until `done` holds.
fn until(hub: &Hub, session: u64, what: &str, done: impl Fn(&Hub) -> bool) {
    ide_core::testing::eventually(WAIT, what, || {
        done(hub) || {
            let _ = crate::sessions::command(hub.agents(), session, Command::State);
            false
        }
    });
}

fn thread(hub: &Hub, session: u64) -> ide_thread::Thread {
    match crate::sessions::command(hub.agents(), session, Command::Thread) {
        Some(SessionReply::Thread(thread)) => *thread,
        other => panic!("no thread: {other:?}"),
    }
}

/// Whether the thread of `session` warns with words that hold `text`.
fn warns(hub: &Hub, session: u64, text: &str) -> bool {
    let thread = thread(hub, session);
    (thread.entries(&ide_thread::Lane::Main).iter())
        .any(|entry| matches!(&entry.kind, EntryKind::Notice(Notice::Info { text: told, .. }) if told.contains(text)))
}

fn sent(reply: &Reply) -> bool {
    let Reply::Answer(Some(json)) = reply else {
        return false;
    };
    matches!(json.read(), Ok(SessionReply::Sent(Ok(_))))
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
    assert!(sent(&once(&before, session, &first, "m-1")));
    assert!(sent(&once(
        &before,
        session,
        &Command::Send(with_image("second")),
        "m-2"
    )));
    assert!(sent(&once(
        &before,
        session,
        &Command::Send(Prompt::new("third")),
        "m-3"
    )));
    until(&before, session, "its agent took the first", |hub| {
        !hub.agents().holds_prompt("session:m-1")
    });
    assert!(
        before.agents().holds_prompt("session:m-2"),
        "on the disk before its answer left (C1)"
    );
    assert!(before.agents().holds_prompt("session:m-3"));
    // The call of the third as if the server stopped before its end reached the disk.
    before.agents().once.drop_it("session:m-3");
    assert_eq!(
        before.agents().once.begin(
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
    before.agents().once.note_prompt("session:m-3", prompted);
    before.agents().once.flush();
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
        sent(&once(&after, resumed, &first, "m-1")),
        "a repeat under the id on the new session hears the first answer and does not run (C5, F2)"
    );
    assert!(
        taken(&once(&after, resumed, &Command::Send(Prompt::new("third")), "m-3")),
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
        assert!(sent(&once(&before, session, &Command::Send(Prompt::new(text)), key)));
    }
    before.agents().once.flush();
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
fn a_prompt_asked_after_while_the_agents_are_busy_is_put_off_and_stays_unclear() {
    let dir = Scratch::new("server-prompts-asked-busy");
    let hub = Hub::new("9.9.9", |_| {});
    let session = crate::cloud::snapshot::tests::start_launch(&hub, &claude_stand_in(dir.path()));
    let prompt = Command::Send(Prompt::new("which"));
    assert!(sent(&once(&hub, session, &prompt, "b-1")));
    let unclear = Reply::Refused(ide_wire::Refusal::coded(
        ide_wire::refusal::UNCLEAR,
        super::super::run_once::STOPPED,
    ));
    hub.agents().once.end("session:b-1", &unclear);
    until(&hub, session, "the prompt shows", |hub| {
        kept_prompts::count_prints(&thread(hub, session), "which") == 1
    });
    let held = hub.agents().hold();
    for _ in 0..super::super::queue::REQUESTS {
        hub.agents().command(caller(1), session, Command::State, Box::new(drop));
    }
    assert_eq!(
        once(&hub, session, &prompt, "b-1"),
        Reply::Refused(ide_wire::Refusal::of(ide_wire::refusal::BUSY)),
        "answered at once, as the question never reached the agents"
    );
    drop(held);
    let busy = Reply::Refused(ide_wire::Refusal::of(ide_wire::refusal::BUSY));
    let answered = std::cell::RefCell::new(None);
    until(&hub, session, "the agents take questions again", |hub| {
        let reply = once(hub, session, &prompt, "b-1");
        let over = reply != busy;
        answered.replace(Some(reply));
        over
    });
    let answered = answered.take().expect("an answer");
    assert!(taken(&answered), "and answered in full on another try: {answered:?}");
    end(&hub, session);
}

#[test]
fn a_prompt_taken_before_is_taken_for_the_client_too_by_whichever_method_it_comes_again() {
    let dir = Scratch::new("server-prompts-recovered-wire");
    let hub = Hub::new("9.9.9", |_| {});
    let session = crate::cloud::snapshot::tests::start_launch(&hub, &claude_stand_in(dir.path()));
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
    until(&hub, session, "the prompt shows", |hub| {
        kept_prompts::count_prints(&thread(hub, session), "which") == 1
    });
    let unclear = || {
        let why = ide_wire::Refusal::coded(refusal::UNCLEAR, super::super::run_once::STOPPED);
        hub.agents().once.end("session:w-1", &Reply::Refused(why));
    };
    unclear();
    assert!(
        matches!(ask(&send, "w-1"), SessionReply::Done),
        "it went out, not refused"
    );
    unclear();
    assert!(matches!(ask(&steer, "w-1"), SessionReply::Steered(Ok(None))));
    drop(client);
    end(&hub, session);
}

/// Ends session `session`.
fn end(hub: &Hub, session: u64) {
    let (tell, ended) = std::sync::mpsc::channel();
    let answer = move |reply| {
        let _ = tell.send(reply);
    };
    hub.agents().end(session, Box::new(answer));
    assert_eq!(ended.recv_timeout(WAIT), Ok(Ok(())));
}

#[test]
fn a_prompt_the_server_cannot_keep_is_taken_back_and_may_come_again() {
    let dir = Scratch::new("server-prompts-unkept");
    let hub = Hub::new("9.9.9", |_| {});
    let locked = dir.path().join("server-prompts");
    std::fs::create_dir(&locked).expect("a folder");
    std::fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(0o500)).expect("read-only");
    hub.agents().keep_prompts_in(locked.clone(), hub.gate());
    let session = crate::cloud::snapshot::tests::start_launch(&hub, &claude_stand_in(dir.path()));
    let unkept = |reply: Reply| matches!(reply, Reply::Refused(why) if why.is(refusal::PROMPTS_UNKEPT) && why.passing);
    let goes = Command::Send(Prompt::new("goes"));
    assert!(
        unkept(once(&hub, session, &goes, "u-0")),
        "nor does one that would go at once, as nobody could tell of it after a crash (E477)"
    );
    let allow = |mode| {
        std::fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(mode)).expect("set");
    };
    allow(0o700);
    assert!(
        sent(&once(&hub, session, &goes, "u-0")),
        "it did not run, so it may come again"
    );
    until(&hub, session, "it went to the agent, which took it", |hub| {
        kept_prompts::count_prints(&thread(hub, session), "goes") == 1 && !hub.agents().holds_prompt("session:u-0")
    });
    allow(0o500);
    let prompt = Command::Send(Prompt::new("waits"));
    assert!(unkept(once(&hub, session, &prompt, "u-1")), "behind the running turn");
    assert!(!hub.agents().holds_prompt("session:u-1"));
    assert!(
        unkept(once(&hub, session, &prompt, "u-1")),
        "its id was not kept, so it ran again and was taken back again"
    );
    let shown = thread(&hub, session);
    assert_eq!(
        kept_prompts::count_prints(&shown, "waits"),
        0,
        "the taken-back prompt never went"
    );
    assert_eq!(kept_prompts::count_prints(&shown, "goes"), 1);
    allow(0o700);
    let (tell, ended) = std::sync::mpsc::channel();
    hub.agents().end(
        session,
        Box::new(move |reply| {
            let _ = tell.send(reply);
        }),
    );
    assert_eq!(ended.recv_timeout(WAIT), Ok(Ok(())));
}

/// The conversation the stand-in's launch begins.
const CONVERSATION: &str = "0b7d3a52-3c1e-4f8f-9c53-6a1f1d1f6a12";

/// The login environment whose Claude keeps its records in `config`.
fn login(config: &Path) -> Vec<(String, String)> {
    vec![
        ("PATH".into(), "/usr/bin:/bin".into()),
        ("CLAUDE_CONFIG_DIR".into(), config.display().to_string()),
    ]
}

/// The record Claude keeps in `config` of [`CONVERSATION`] in `folder`, holding `text`.
fn record(config: &Path, folder: &Path, text: &str) {
    for folder in [folder.to_path_buf(), folder.canonicalize().expect("a folder")] {
        let project: String = (folder.to_string_lossy().chars())
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let project = config.join("projects").join(project);
        std::fs::create_dir_all(&project).expect("a folder for the record");
        std::fs::write(project.join(format!("{CONVERSATION}.jsonl")), text).expect("recorded");
    }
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
        &before,
        session,
        &Command::Send(Prompt::new("handed")),
        "h-1"
    )));
    until(&before, session, "it went to the agent", |hub| {
        kept_prompts::count_prints(&thread(hub, session), "handed") == 1
    });
    assert!(
        before.agents().holds_prompt("session:h-1"),
        "handed over is not taken (E474)"
    );
    before.agents().once.flush();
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
        kept_prompts::count_prints(&thread(&hub, session), "handed"),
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
    until(&hub, session, "its agent took it", |hub| {
        !hub.agents().holds_prompt("session:h-1")
    });
    assert_eq!(kept_prompts::count_prints(&thread(&hub, session), "handed"), 1);
    crate::tab_calls::close(hub.work(), &tab, &local());
}

#[test]
fn a_prompt_without_a_record_after_the_crash_is_told_as_unclear_until_the_user_goes_on() {
    let dir = Scratch::new("server-handed-unclear");
    let (hub, session, tab) = crashed_after_the_handover(&dir, |_, _, _| {});
    assert!(
        warns(&hub, session, "ist unklar") && warns(&hub, session, "handed"),
        "with its text"
    );
    assert_eq!(
        kept_prompts::count_prints(&thread(&hub, session), "handed"),
        0,
        "never sent on suspicion"
    );
    assert!(hub.agents().holds_prompt("session:h-1"));
    assert!(sent(&once(&hub, session, &Command::Send(Prompt::new("go on")), "h-2")));
    until(&hub, session, "the user went on", |hub| {
        !hub.agents().holds_prompt("session:h-1")
    });
    crate::tab_calls::close(hub.work(), &tab, &local());
}

#[test]
fn a_prompt_whose_agent_died_waits_for_its_conversation_and_goes_again_where_the_record_lacks_it() {
    let dir = Scratch::new("server-agent-died");
    let hub = Hub::new("9.9.9", |_| {});
    hub.agents()
        .keep_prompts_in(dir.path().join("server-prompts"), hub.gate());
    let config = dir.path().join("config");
    let mut launch = claude_stand_in(dir.path());
    launch.env = login(&config);
    launch.session_id = Some(CONVERSATION.into());
    std::fs::write(dir.path().join("dies"), "").expect("it dies at its prompt");
    let first = crate::cloud::snapshot::tests::start_launch(&hub, &launch);
    assert!(sent(&once(
        &hub,
        first,
        &Command::Send(Prompt::new("last words")),
        "d-1"
    )));
    until(&hub, first, "the thread tells that it is open", |hub| {
        warns(hub, first, "bevor er die letzte Nachricht bestätigte")
    });
    assert!(
        hub.agents().holds_prompt("session:d-1"),
        "neither delivered nor dropped"
    );
    assert_eq!(hub.agents().prompt_queued_in("session:d-1"), None);

    record(&config, dir.path(), "{}");
    std::fs::remove_file(dir.path().join("dies")).expect("the next one lives");
    launch.session_id = None;
    launch.resume = Some(CONVERSATION.into());
    let second = crate::cloud::snapshot::tests::start_launch(&hub, &launch);
    until(&hub, second, "the next agent took it", |hub| {
        !hub.agents().holds_prompt("session:d-1")
    });
    assert_eq!(kept_prompts::count_prints(&thread(&hub, second), "last words"), 1);
    for session in [first, second] {
        let (tell, ended) = std::sync::mpsc::channel();
        let answer = move |reply| {
            let _ = tell.send(reply);
        };
        hub.agents().end(session, Box::new(answer));
        assert_eq!(ended.recv_timeout(WAIT), Ok(Ok(())));
    }
}

#[test]
fn a_prompt_with_an_attachment_the_server_cannot_read_is_refused_before_it_runs() {
    let dir = Scratch::new("server-unknown-attachment");
    let hub = Hub::new("9.9.9", |_| {});
    let session = crate::cloud::snapshot::tests::start_launch(&hub, &claude_stand_in(dir.path()));
    let mut prompt = Prompt::new("look");
    prompt.message.attachments = vec![serde_json::from_str(r#"{"hologram":{"depth":3}}"#).expect("kept")];
    let is_refused = |reply: &Reply| matches!(reply, Reply::Refused(why) if why.is(refusal::MALFORMED));
    for command in [
        Command::Send(prompt.clone()),
        Command::Join(prompt.clone()),
        Command::Steer(prompt.message.clone()),
    ] {
        assert!(is_refused(&once(&hub, session, &command, "u-1")), "{command:?}");
        let (tell, heard) = std::sync::mpsc::channel();
        let answer = move |reply| {
            let _ = tell.send(reply);
        };
        let content = Content::of(&command).expect("serializes");
        hub.agents()
            .command_told(caller(1), session, &content, Box::new(answer));
        assert!(is_refused(&heard.recv_timeout(WAIT).expect("an answer")));
    }
    assert!(thread(&hub, session).entries(&ide_thread::Lane::Main).is_empty());
    prompt.message.attachments.clear();
    assert!(
        sent(&once(&hub, session, &Command::Send(prompt), "u-1")),
        "its id is not used up"
    );
    end(&hub, session);
}
