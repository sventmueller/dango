use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ide_session::{Command, Prompt, Reply as SessionReply};
use ide_thread::Attachment;
use ide_wire::{Call, NewTab, Opening, Reply};

use super::super::kept;
use super::super::once::{Begun, Prompted};
use crate::cloud::snapshot::tests::claude_stand_in;
use crate::hub::Hub;
use crate::tabs::owned::{Remembered, Trust};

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
    let (tell, heard) = std::sync::mpsc::channel();
    let json = serde_json::to_string(command).expect("serializes");
    hub.agents().command_once(
        1,
        session,
        json,
        once,
        Box::new(move |reply| {
            let _ = tell.send(reply);
        }),
    );
    heard.recv_timeout(WAIT).expect("an answer")
}

fn sent(reply: &Reply) -> bool {
    let Reply::Answer(Some(json)) = reply else {
        return false;
    };
    matches!(serde_json::from_str(json), Ok(SessionReply::Sent(Ok(_))))
}

fn taken(reply: &Reply) -> bool {
    let Reply::Answer(Some(json)) = reply else {
        return false;
    };
    matches!(serde_json::from_str(json), Ok(SessionReply::Done))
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
    for file in std::fs::read_dir(from.join("server-prompts")).expect("the prompts' folder") {
        let file = file.expect("a file").path();
        std::fs::copy(&file, to.join("server-prompts").join(file.file_name().expect("a name"))).expect("copied");
    }
}

#[test]
fn a_prompt_answered_for_outlives_a_restart_and_waits_in_the_tab_started_again() {
    let dir = ide_core::testing::Scratch::new("server-prompts-restart");
    let folder = dir.path().join("app");
    std::fs::create_dir_all(&folder).expect("a folder");
    let state = dir.path().join("before");
    let before = restarted(&state.join("server-state.json"), &folder);
    let workspace = before.tabs().list_for_test(&folder, true);
    let opening = Opening::Agent {
        agent: "claude".into(),
        launch: Some(serde_json::to_string(&claude_stand_in(&folder)).expect("serializes")),
    };
    let new = NewTab {
        key: "k-1".into(),
        workspace,
        opening,
        title: None,
        at: None,
    };
    let Reply::Tab(tab) = crate::tabs::serve::answer(&before, Call::OpenTab(new)) else {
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
    assert!(!before.agents().holds_prompt("m-1"), "one its agent took is not kept");
    assert!(
        before.agents().holds_prompt("m-2"),
        "on the disk before its answer left (C1)"
    );
    assert!(before.agents().holds_prompt("m-3"));
    // The call of the third as if the server stopped before its end reached the disk.
    before.agents().once.drop_it("session:m-3");
    assert_eq!(
        before
            .agents()
            .once
            .begin("session:m-3", crate::cloud::bridge::now_ms()),
        Begun::New
    );
    let print = kept::print(&Prompt::new("third").message);
    before
        .agents()
        .once
        .note_prompt("session:m-3", Prompted { print, before: 0 });
    before.agents().once.flush();
    let crashed = dir.path().join("after");
    crash_copy(&state, &crashed);
    crate::tabs::serve::close(&before, &tab.id);
    assert!(
        !before.agents().holds_prompt("m-2"),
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
    let _ = crate::cloud::state::command(&after, resumed, &Command::Thread);
    let second = after.agents().prompt_queued_in("m-2");
    assert!(
        second.is_none_or(|queued| queued == resumed),
        "in the tab started again, or let go once it went out"
    );
    assert_eq!(
        after.agents().prompt_queued_in("m-3"),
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
        after.agents().prompt_queued_in("m-3"),
        Some(resumed),
        "and was not queued twice"
    );
    crate::tabs::serve::close(&after, &tab.id);
}

#[test]
fn a_prompt_the_server_cannot_keep_is_taken_back_and_may_come_again() {
    let dir = ide_core::testing::Scratch::new("server-prompts-unkept");
    let hub = Hub::new("9.9.9", |_| {});
    let locked = dir.path().join("server-prompts");
    std::fs::create_dir(&locked).expect("a folder");
    std::fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(0o500)).expect("read-only");
    hub.agents().keep_prompts_in(locked);
    let session = crate::cloud::snapshot::tests::start_launch(&hub, &claude_stand_in(dir.path()));
    let goes = Command::Send(Prompt::new("goes"));
    assert!(sent(&once(&hub, session, &goes, "u-0")), "the first goes out at once");
    let prompt = Command::Send(Prompt::new("waits"));
    let refused = once(&hub, session, &prompt, "u-1");
    assert_eq!(
        refused,
        Reply::Refused {
            reason: kept::UNKEPT.into()
        }
    );
    assert!(crate::agents::passing(kept::UNKEPT));
    assert!(!hub.agents().holds_prompt("u-1"));
    assert_eq!(
        once(&hub, session, &prompt, "u-1"),
        refused,
        "its id was not kept, so it ran again and was taken back again"
    );
    let Some(SessionReply::Thread(thread)) = crate::cloud::state::command(&hub, session, &Command::Thread) else {
        panic!("no thread");
    };
    assert_eq!(
        kept::count_prints(&thread, "waits"),
        0,
        "the taken-back prompt never went"
    );
    let (tell, ended) = std::sync::mpsc::channel();
    hub.agents().end(
        session,
        Box::new(move |reply| {
            let _ = tell.send(reply);
        }),
    );
    assert_eq!(ended.recv_timeout(WAIT), Ok(Reply::Done));
}
