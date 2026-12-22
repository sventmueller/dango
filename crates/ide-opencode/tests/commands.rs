//! The calls behind the agent's own commands against the stand-in server: OpenCode's commands as turns, generated
//! text, compacting, renaming, archiving and deleting, and the lists of skills, plugins, saved permissions and
//! credentials; every request the client sends is checked against the schema.

#![expect(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

mod support;

use ide_agent_core::testing::{message, wait};
use ide_opencode::test_server::{COMMAND_ANSWER, COMMAND_MESSAGE, FORK, GENERATED, PLUGIN, SAVED_PERMISSION, SESSION};
use ide_opencode::{AgentSession, OpenCodeError, PluginSource, PluginState, ServerError, SessionError};
use ide_thread::{EntryKind, ErrorKind, Lane, Notice, Status, Thread};
use serde_json::json;
use support::run::{idle, kinds, launch, ready, start};

/// The user message entries with OpenCode's id of each.
fn user_messages(session: &ide_opencode::Session) -> Vec<(String, Option<String>)> {
    session.with_thread(|t| {
        t.entries(&Lane::Main)
            .iter()
            .filter_map(|e| match &e.kind {
                EntryKind::UserMessage(m) => Some((m.text.clone(), e.uuid.clone())),
                _ => None,
            })
            .collect()
    })
}

#[test]
fn a_command_runs_as_a_turn_and_its_message_learns_its_id_from_the_stream() {
    let run = ready("basic", "command");
    run.session.run_command("hello", "world").unwrap();
    wait("the answer", || {
        idle(&run.session)
            && kinds(&run.session)
                .iter()
                .any(|k| matches!(k, EntryKind::AgentMessage(m) if m.markdown == format!("{COMMAND_ANSWER} hello.")))
    });
    assert_eq!(
        run.last("POST", &format!("/api/session/{SESSION}/command"))["body"],
        json!({"name": "hello", "text": "world"})
    );
    wait("the id of the command's message", || {
        user_messages(&run.session) == [("/hello world".to_string(), Some(COMMAND_MESSAGE.to_string()))]
    });
    run.session.send(message("fail fast")).unwrap();
    wait("the prompt's turn", || {
        user_messages(&run.session).len() == 2 && idle(&run.session)
    });
    assert_eq!(
        user_messages(&run.session)[1].1.as_deref(),
        Some("msg_u1"),
        "a prompt still learns its id from the answer"
    );
    run.conforms();
}

#[test]
fn an_unknown_command_ends_its_turn_with_the_servers_error() {
    let run = ready("basic", "unknown-command");
    run.session.run_command("nope", "").unwrap();
    wait("the refusal", || {
        idle(&run.session)
            && kinds(&run.session).iter().any(|k| {
                matches!(k, EntryKind::Notice(Notice::Error { kind: ErrorKind::Api, message })
                    if message.contains("Command not found: nope"))
            })
    });
    assert_eq!(user_messages(&run.session), [("/nope".to_string(), None)]);
    let missing = run
        .session
        .request(
            "POST",
            &format!("/api/session/{SESSION}/command"),
            Some(json!({"name": "nope", "text": ""})),
        )
        .wait()
        .unwrap_err();
    assert!(
        matches!(&missing, SessionError::Own(OpenCodeError::Server(ServerError { status: 404, tag: Some(tag), .. }))
        if tag == "CommandNotFoundError")
    );
    assert!(!missing.is_unsupported(), "a missing command is no missing route");
    run.conforms();
}

#[test]
fn the_session_is_compacted_renamed_archived_forked_and_deleted() {
    let run = ready("basic", "session-actions");
    let s = &run.session;
    let aside = s.generate("what is left?").wait().unwrap();
    assert_eq!(aside, format!("{GENERATED} what is left?"));
    assert!(kinds(s).is_empty(), "generated text stays out of the thread");
    s.compact().wait().unwrap();
    wait("the compaction", || {
        kinds(s)
            .iter()
            .any(|k| matches!(k, EntryKind::Notice(Notice::Compaction { manual: true, .. })))
    });
    s.rename("Renamed").wait().unwrap();
    assert_eq!(s.with_thread(|t| t.title().to_string()), "Renamed");
    s.archive().wait().unwrap();
    assert_eq!(
        run.last("PATCH", &format!("/api/session/{SESSION}"))["body"],
        json!({"archived": true})
    );
    let fork = s.fork(None).wait().unwrap();
    assert_eq!(fork.id, FORK);
    s.remove().wait().unwrap();
    assert!(run.routes().contains(&format!("DELETE /api/session/{SESSION}")));
    run.conforms();
    let (mut resumed, log) = launch("basic", "resume-fork");
    resumed.resume = Some(fork.id);
    let resumed = start(resumed, log);
    wait("the fork opened", || resumed.session.is_ready());
    assert_eq!(resumed.session.session_id().as_deref(), Some(FORK));
    assert_eq!(resumed.session.with_thread(Thread::status), Status::Idle);
}

#[test]
fn skills_plugins_saved_permissions_and_credentials_list_and_go() {
    let run = ready("basic", "lists");
    let s = &run.session;
    let skills = s.skills().wait().unwrap();
    assert_eq!(skills.len(), 2);
    assert_eq!(skills[0].name, "review");
    assert!(skills[0].path.ends_with(".opencode/skill/review/SKILL.md"));
    let plugins = s.plugins().wait().unwrap();
    assert_eq!(plugins.len(), 4);
    assert!(
        matches!(&plugins[1].source, PluginSource::Package { outdated: true, version: Some(v), .. } if v == "1.2.0")
    );
    assert!(matches!(&plugins[2].state, PluginState::Failed(why) if why.starts_with("SyntaxError")));
    let checked = s.check_plugins(Some(PLUGIN)).wait().unwrap();
    assert_eq!(checked[1].target(), Some(PLUGIN));
    s.check_plugins(None).wait().unwrap();
    s.update_plugins(&[PLUGIN.to_string()]).wait().unwrap();
    assert_eq!(
        run.last("POST", "/api/plugin/update")["body"],
        json!({"targets": [PLUGIN]})
    );
    let saved = s.saved_permissions().wait().unwrap();
    assert_eq!(
        (
            saved[0].id.as_str(),
            saved[0].action.as_str(),
            saved[0].resource.as_str()
        ),
        (SAVED_PERMISSION, "shell", "git status *")
    );
    s.remove_permission(SAVED_PERMISSION).wait().unwrap();
    s.remove_credential("cred_1").wait().unwrap();
    assert!(run.routes().contains(&"DELETE /api/credential/cred_1".to_string()));
    let commands = s.commands().wait().unwrap();
    assert_eq!(commands[0].description.as_deref(), Some("create/update AGENTS.md"));
    assert_eq!(s.capabilities().commands, commands);
    run.conforms();
}
