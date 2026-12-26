use ide_core::testing::Scratch;
use ide_session::{Command, Prompt, Reply as SessionReply};
use ide_wire::{Content, Reply, refusal};

use super::super::kept_prompts;
use crate::testing::{
    CONVERSATION, Server, WAIT, caller, claude_stand_in, end, login, once, once_by, record, sent, start_launch, thread,
    until, warns,
};

mod handed_back;

fn taken(reply: &Reply) -> bool {
    let Reply::Answer(Some(json)) = reply else {
        return false;
    };
    matches!(json.read(), Ok(SessionReply::Done))
}

#[test]
fn a_prompt_asked_after_while_the_agents_are_busy_is_put_off_and_stays_unclear() {
    let dir = Scratch::new("server-prompts-asked-busy");
    let hub = Server::new();
    let session = start_launch(hub.agents(), &claude_stand_in(dir.path()));
    let prompt = Command::Send(Prompt::new("which"));
    assert!(sent(&once(hub.agents(), session, &prompt, "b-1")));
    let unclear = Reply::Refused(ide_wire::Refusal::coded(
        ide_wire::refusal::UNCLEAR,
        super::super::run_once::STOPPED,
    ));
    hub.agents().once.end("session:b-1", &unclear);
    until(hub.agents(), session, "the prompt shows", || {
        kept_prompts::count_prints(&thread(hub.agents(), session), "which") == 1
    });
    let held = hub.agents().hold();
    for _ in 0..super::super::queue::REQUESTS {
        hub.agents().command(caller(1), session, Command::State, Box::new(drop));
    }
    assert_eq!(
        once(hub.agents(), session, &prompt, "b-1"),
        Reply::Refused(ide_wire::Refusal::of(ide_wire::refusal::BUSY)),
        "answered at once, as the question never reached the agents"
    );
    drop(held);
    let busy = Reply::Refused(ide_wire::Refusal::of(ide_wire::refusal::BUSY));
    let answered = std::cell::RefCell::new(None);
    until(hub.agents(), session, "the agents take questions again", || {
        let reply = once(hub.agents(), session, &prompt, "b-1");
        let over = reply != busy;
        answered.replace(Some(reply));
        over
    });
    let answered = answered.take().expect("an answer");
    assert!(taken(&answered), "and answered in full on another try: {answered:?}");
    end(hub.agents(), session);
}

#[test]
fn a_prompt_the_server_cannot_keep_is_taken_back_and_may_come_again() {
    let dir = Scratch::new("server-prompts-unkept");
    let hub = Server::new();
    let locked = dir.path().join("server-prompts");
    std::fs::create_dir(&locked).expect("a folder");
    std::fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(0o500)).expect("read-only");
    hub.agents().keep_prompts_in(locked.clone(), || ());
    let session = start_launch(hub.agents(), &claude_stand_in(dir.path()));
    let unkept = |reply: Reply| matches!(reply, Reply::Refused(why) if why.is(refusal::PROMPTS_UNKEPT) && why.passing);
    let goes = Command::Send(Prompt::new("goes"));
    assert!(
        unkept(once(hub.agents(), session, &goes, "u-0")),
        "nor does one that would go at once, as nobody could tell of it after a crash (E477)"
    );
    let allow = |mode| {
        std::fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(mode)).expect("set");
    };
    allow(0o700);
    assert!(
        sent(&once(hub.agents(), session, &goes, "u-0")),
        "it did not run, so it may come again"
    );
    until(hub.agents(), session, "it went to the agent, which took it", || {
        kept_prompts::count_prints(&thread(hub.agents(), session), "goes") == 1
            && !hub.agents().holds_prompt("session:u-0")
    });
    allow(0o500);
    let prompt = Command::Send(Prompt::new("waits"));
    assert!(
        unkept(once(hub.agents(), session, &prompt, "u-1")),
        "behind the running turn"
    );
    assert!(!hub.agents().holds_prompt("session:u-1"));
    assert!(
        unkept(once(hub.agents(), session, &prompt, "u-1")),
        "its id was not kept, so it ran again and was taken back again"
    );
    let shown = thread(hub.agents(), session);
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

#[test]
fn a_prompt_whose_agent_died_waits_for_its_conversation_and_goes_again_where_the_record_lacks_it() {
    let dir = Scratch::new("server-agent-died");
    let hub = Server::new();
    hub.agents().keep_prompts_in(dir.path().join("server-prompts"), || ());
    let config = dir.path().join("config");
    let mut launch = claude_stand_in(dir.path());
    launch.env = login(&config);
    launch.session_id = Some(CONVERSATION.into());
    std::fs::write(dir.path().join("dies"), "").expect("it dies at its prompt");
    let first = start_launch(hub.agents(), &launch);
    assert!(sent(&once(
        hub.agents(),
        first,
        &Command::Send(Prompt::new("last words")),
        "d-1"
    )));
    until(hub.agents(), first, "the thread tells that it is open", || {
        warns(hub.agents(), first, "bevor er die letzte Nachricht bestätigte")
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
    let second = start_launch(hub.agents(), &launch);
    until(hub.agents(), second, "the next agent took it", || {
        !hub.agents().holds_prompt("session:d-1")
    });
    assert_eq!(
        kept_prompts::count_prints(&thread(hub.agents(), second), "last words"),
        1
    );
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
    let hub = Server::new();
    let session = start_launch(hub.agents(), &claude_stand_in(dir.path()));
    let mut prompt = Prompt::new("look");
    prompt.message.attachments = vec![serde_json::from_str(r#"{"hologram":{"depth":3}}"#).expect("kept")];
    let is_refused = |reply: &Reply| matches!(reply, Reply::Refused(why) if why.is(refusal::MALFORMED));
    for command in [
        Command::Send(prompt.clone()),
        Command::Join(prompt.clone()),
        Command::Steer(prompt.message.clone()),
    ] {
        assert!(is_refused(&once(hub.agents(), session, &command, "u-1")), "{command:?}");
        let (tell, heard) = std::sync::mpsc::channel();
        let answer = move |reply| {
            let _ = tell.send(reply);
        };
        let content = Content::of(&command).expect("serializes");
        hub.agents()
            .command_told(caller(1), session, &content, Box::new(answer));
        assert!(is_refused(&heard.recv_timeout(WAIT).expect("an answer")));
    }
    assert!(
        thread(hub.agents(), session)
            .entries(&ide_thread::Lane::Main)
            .is_empty()
    );
    prompt.message.attachments.clear();
    assert!(
        sent(&once(hub.agents(), session, &Command::Send(prompt), "u-1")),
        "its id is not used up"
    );
    end(hub.agents(), session);
}
