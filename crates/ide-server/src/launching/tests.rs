use std::path::Path;

use ide_server_agents::testing::claude_stand_in;

use super::*;
use crate::{Hub, sessions};

#[test]
fn a_new_claude_session_gets_a_version_4_uuid() {
    let id = new_uuid();
    let parts: Vec<&str> = id.split('-').collect();
    assert_eq!(parts.iter().map(|p| p.len()).collect::<Vec<_>>(), [8, 4, 4, 4, 12]);
    assert!(parts[2].starts_with('4'));
    assert_ne!(new_uuid(), id);
}

#[test]
fn the_server_launches_claude_codex_and_opencode_in_the_folder() {
    let place = Place::unlisted("/w/app".into(), true);
    let hub = Hub::new("9.9.9", |_| {});
    let claude = launch(hub.work(), "claude", &place).expect("claude");
    assert!(matches!(claude.path, PortablePath::Claude { .. }));
    assert_eq!(claude.session_id.as_deref().map(str::len), Some(36));
    assert_eq!(claude.folder, Path::new("/w/app"));
    assert!(claude.trusted);
    assert_eq!(claude.there, Some(("/w/app".into(), "/w/app".into())));
    let codex = launch(hub.work(), "codex", &place).expect("codex");
    assert!(matches!(codex.path, PortablePath::Codex { shared: false, .. }));
    assert!(
        launch(hub.work(), "codex-acp", &place).is_some(),
        "the id the Mac offers Codex by"
    );
    assert_eq!(codex.session_id, None);
    assert_eq!((codex.model, codex.effort), (None, None), "set as options once it runs");
    let opencode = launch(hub.work(), "opencode", &place).expect("opencode");
    assert!(matches!(opencode.path, PortablePath::OpenCode { .. }));
    assert!(
        launch(hub.work(), "gemini", &place).is_none(),
        "an agent new tabs do not offer"
    );
}

/// Claude's adapter in `dir`, which starts in the mode that asks for nothing and writes each mode it is put into and
/// each prompt as a line into `pipe`.
fn adapter(dir: &Path, pipe: &Path) -> PortablePath {
    let body = r#"#!/bin/sh
while IFS= read -r frame; do
    id=$(printf '%s' "$frame" | sed -nE 's/.*"id":("[^"]*"|[0-9]+).*/\1/p')
    case "$frame" in
        *'"method":"initialize"'*) result='{"protocolVersion":1,"agentCapabilities":{}}' ;;
        *'"method":"session/new"'*) result='{"sessionId":"s-1","modes":{"currentModeId":"bypassPermissions","availableModes":[{"id":"default","name":"Manual"},{"id":"plan","name":"Plan"},{"id":"bypassPermissions","name":"Bypass"}]},"configOptions":[{"id":"mode","name":"Mode","category":"mode","type":"select","currentValue":"bypassPermissions","options":[{"value":"default","name":"Manual"},{"value":"plan","name":"Plan"},{"value":"bypassPermissions","name":"Bypass"}]}]}' ;;
        *'"method":"session/set_mode"'*)
            printf '%s\n' "$frame" | sed -nE 's/.*"modeId":"([^"]*)".*/\1/p' > "PIPE"
            result='{}' ;;
        *'"method":"session/prompt"'*)
            echo prompt > "PIPE"
            result='{"stopReason":"end_turn"}' ;;
        *) continue ;;
    esac
    printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$result"
done
"#;
    let program = ide_core::testing::script(
        dir,
        "claude-agent-acp",
        &body.replace("PIPE", &pipe.display().to_string()),
    );
    let env = vec![("PATH".to_owned(), "/usr/bin:/bin".to_owned())];
    let name = "Claude (ACP)";
    let mut launch = ide_acp::Launch::new(ide_session::agents::CLAUDE_ACP, name, program, Vec::new(), env, dir);
    launch.trusted = true;
    PortablePath::Acp(Box::new(launch.portable().expect("crosses")))
}

/// What the adapter does with a session the server starts while `mode` is remembered for Claude, and the mode the
/// session then shows.
fn over_acp(name: &str, mode: &str) -> ([String; 2], Option<String>) {
    let dir = ide_core::testing::Scratch::new(name);
    let hub = Hub::new("9.9.9", |_| {});
    hub.tabs().list_for_test(dir.path(), true);
    hub.tabs().remember_mode("claude", mode);
    let pipe = dir.path().join("did");
    ide_core::testing::named_pipe(&pipe);
    // Open for writing too, so that it does not end with the first line.
    let read = std::fs::File::options()
        .read(true)
        .write(true)
        .open(&pipe)
        .expect("the pipe opens");
    let (tell, heard) = mpsc::channel();
    std::thread::spawn(move || {
        let lines = std::io::BufRead::lines(std::io::BufReader::new(read));
        let _ = lines.map_while(Result::ok).take(2).try_for_each(|line| tell.send(line));
    });

    let place = Place::unlisted(dir.path().to_path_buf(), true);
    let claude = ("claude", ide_session::agents::Agent::Claude);
    let launch = launch_of(hub.work(), claude, &place, Some(adapter(dir.path(), &pipe))).expect("a launch");
    assert!(matches!(launch.path, PortablePath::Acp(_)));
    assert_eq!(launch.session_id, None, "the adapter names the session");
    let Launched::Started(session) = start(hub.agents(), launch) else {
        panic!("the adapter starts");
    };
    let prompt = ide_session::Prompt {
        message: ide_thread::UserMessage {
            text: "go".into(),
            ..ide_thread::UserMessage::default()
        },
        ..ide_session::Prompt::default()
    };
    sessions::command(hub.agents(), session, ide_session::Command::Send(prompt));
    let did = std::array::from_fn(|_| heard.recv_timeout(START).expect("the adapter tells"));
    let Some(ide_session::Reply::Thread(thread)) =
        sessions::command(hub.agents(), session, ide_session::Command::Thread)
    else {
        panic!("the session has a thread");
    };
    (did, thread.mode().map(str::to_owned))
}

#[test]
fn claude_over_acp_leaves_the_mode_that_asks_for_nothing_before_the_first_prompt() {
    for mode in ["default", "plan"] {
        let (did, shown) = over_acp(&format!("claude-acp-{mode}"), mode);
        assert_eq!(did, [mode, "prompt"]);
        assert_eq!(shown.as_deref(), Some(mode));
    }
}

#[test]
fn a_launch_starts_on_the_agents_thread_or_says_it_did_not() {
    let dir = ide_core::testing::Scratch::new("open-start");
    let hub = Hub::new("9.9.9", |_| {});
    hub.tabs().list_for_test(dir.path(), true);
    let mut missing = claude_stand_in(dir.path());
    missing.path = PortablePath::Claude {
        program: dir.path().join("nowhere"),
        remote_control: None,
        rewind: None,
    };
    assert!(matches!(start(hub.agents(), missing), Launched::NotStarted(_)));
    let Launched::Started(session) = start(hub.agents(), claude_stand_in(dir.path())) else {
        panic!("the stand-in starts");
    };
    assert_eq!(
        sessions::agents(hub.agents()).iter().map(|a| a.id).collect::<Vec<_>>(),
        [session]
    );
    let (tell, heard) = mpsc::channel();
    hub.agents().end(
        session,
        Box::new(move |reply| {
            let _ = tell.send(reply);
        }),
    );
    assert_eq!(heard.recv_timeout(START).ok(), Some(Ok(())));
}

#[test]
fn the_iphones_mode_without_a_client_wins_over_the_apps_and_the_rest_stays() {
    let picked = AgentChoice {
        model: Some("opus".into()),
        effort: Some("high".into()),
        mode: Some("plan".into()),
        remote: None,
    };
    let kept = with_mode(picked.clone(), None);
    assert_eq!(kept, picked);
    let switched = with_mode(picked, Some("auto".into()));
    assert_eq!(switched.mode.as_deref(), Some("auto"));
    assert_eq!(switched.model.as_deref(), Some("opus"));
    assert_eq!(
        with_mode(AgentChoice::default(), None),
        AgentChoice::default(),
        "Linux: the agent's defaults"
    );
}

#[test]
fn a_start_whose_answer_comes_late_is_unclear_and_its_session_ended() {
    let dir = ide_core::testing::Scratch::new("open-start-late");
    let hub = Hub::new("9.9.9", |_| {});
    hub.tabs().list_for_test(dir.path(), true);
    let held = hub.agents().hold();
    let (launched, late) = start_within(hub.agents(), claude_stand_in(dir.path()), Duration::from_millis(1));
    assert_eq!(launched, Launched::Unclear, "no answer in time is no refusal (C14)");
    drop(held);
    late.expect("a thread waits for the late answer")
        .join()
        .expect("joined");
    assert!(
        sessions::agents(hub.agents()).is_empty(),
        "what started after the caller gave up was ended"
    );
}

#[test]
fn a_mode_is_remembered_under_the_agent_the_iphone_starts() {
    let hub = Hub::new("9.9.9", |_| {});
    hub.tabs().remember_mode(&catalogue::key("codex"), "full-access");
    assert_eq!(
        remembered_mode(hub.tabs(), ide_session::agents::CODEX_PRESET).as_deref(),
        Some("full-access")
    );
    assert_eq!(remembered_mode(hub.tabs(), "claude"), None);
}
