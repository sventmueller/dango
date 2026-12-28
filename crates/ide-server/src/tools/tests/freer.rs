//! An agent over ACP whose modes are all freer than that of the agent that starts it.

use super::*;

/// An agent over ACP that knows one mode, `mode`.
fn over_acp(dir: &std::path::Path, mode: &str) -> PortableLaunch {
    let body = r#"#!/bin/sh
while IFS= read -r frame; do
    id=$(printf '%s' "$frame" | sed -nE 's/.*"id":("[^"]*"|[0-9]+).*/\1/p')
    case "$frame" in
        *'"method":"initialize"'*) result='{"protocolVersion":1,"agentCapabilities":{}}' ;;
        *'"method":"session/new"'*) result='{"sessionId":"s-1","modes":{"currentModeId":"MODE","availableModes":[{"id":"MODE","name":"MODE"}]}}' ;;
        *'"method":"session/prompt"'*) result='{"stopReason":"end_turn"}' ;;
        *) continue ;;
    esac
    printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$result"
done
"#;
    let program = ide_core::testing::script(dir, "agy", &body.replace("MODE", mode));
    let environment = vec![("PATH".to_owned(), "/usr/bin:/bin".to_owned())];
    let mut agent = ide_acp::Launch::new(
        "antigravity-acp",
        "Antigravity",
        program,
        Vec::new(),
        environment.clone(),
        dir,
    );
    agent.trusted = true;
    let path = ide_session::AgentPath::Acp(Box::new(agent));
    let mut launch = ide_session::Launch::new(path, dir, environment, ide_session::UserChoices::default());
    launch.trusted = true;
    launch.portable().expect("crosses")
}

#[test]
fn an_agent_without_a_mode_as_careful_starts_only_with_the_users_word_each_time() {
    let _alone = alone_with_what_is_allowed();
    let served = Served::new("tools-freer");
    served.hub.work().use_stand_in(over_acp(served.dir.path(), "yolo"));
    let since = super::super::taken_back(&served.hub);
    super::super::allow(&served.hub, since, |permits| {
        permits.allow(&served.folder, Permit::Agents)
    });
    let start = || json!({"agent": "antigravity-acp", "prompt": "go"});
    let tabs = || -> usize {
        let kept = served.hub.tabs().kept();
        kept.workspaces.iter().map(|workspace| workspace.tabs.len()).sum()
    };

    let (told, card) = served.asked("start_thread", start(), refuse());
    let why = told.expect_err("refused");
    assert!(why.contains("not today") && why.contains("no mode as careful"), "{why}");
    assert!(card.title.is_some_and(|title| title.contains("Antigravity")));
    assert_eq!(tabs(), 1, "its tab is gone");
    for _ in 0..2 {
        let (told, _) = served.asked("start_thread", start(), ONCE);
        told.expect("allowed this time");
    }

    served.hub.work().use_stand_in(over_acp(served.dir.path(), "default"));
    served
        .unasked(served.inside(&served.thread), "start_thread", start())
        .expect("one that asks starts at once");
}

#[test]
fn a_restart_before_the_users_word_does_not_let_the_agent_begin() {
    let _alone = alone_with_what_is_allowed();
    let served = Served::new("tools-again");
    served.hub.work().use_stand_in(over_acp(served.dir.path(), "yolo"));
    let since = super::super::taken_back(&served.hub);
    super::super::allow(&served.hub, since, |permits| {
        permits.allow(&served.folder, Permit::Agents)
    });
    let own = || served.inside(&served.thread);
    let (heard, _) = served.calls(
        own(),
        "start_thread",
        json!({"agent": "antigravity-acp", "prompt": "go"}),
    );
    let card = served.card();
    // The server keeps this in memory only.
    served.hub.tool_server().on_hold.lock().expect("free").clear();
    let started = served.others().pop().expect("it runs").thread.id().to_string();
    let (told, _) = served.calls(own(), "send_prompt", json!({"thread": started, "text": "go"}));
    let why = words(told.recv_timeout(WAIT).expect("an answer")).expect_err("refused");
    assert!(why.contains("never got a task"), "{why}");
    let answer = Command::AnswerPermission {
        request: card.request_id,
        answer: refuse(),
    };
    sessions::command(served.hub.agents(), served.session, answer);
    words(heard.recv_timeout(WAIT).expect("an answer")).expect_err("refused");
}
