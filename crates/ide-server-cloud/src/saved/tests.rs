use std::path::Path;

use ide_companion::{Status, ThreadView, from_json};
use ide_core::testing::scratch;
use ide_server_tabs::{ClientTab, Live};

use super::*;

fn ids() -> Ids {
    Ids {
        prefix: "abc.def.0".into(),
    }
}

fn tab(client: &str, conversation: &str, agent: &str) -> Tab {
    Tab {
        id: String::new(),
        stopped: false,
        start: None,
        key: None,
        opened_by: None,
        changed_by: None,
        kind: Kind::Agent,
        title: "Fix the parser".into(),
        backing: Backing::Agent(conversation.into()),
        agent: Some(agent.into()),
        session: None,
        pending: false,
        client: Some(ClientTab {
            client: client.into(),
            detail: String::new(),
            status: Status::Idle,
            finished: 0,
            thread: None,
            modes: Vec::new(),
            sandboxed: false,
            command: None,
        }),
        more: serde_json::Map::new(),
    }
}

fn workspace(folder: &Path, tabs: Vec<Tab>) -> Workspace {
    Workspace {
        folder: folder.to_path_buf(),
        tabs,
        live: Some(Live::default()),
        ..Workspace::default()
    }
}

/// Writes Claude's transcript of `conversation` in `folder` below the configuration folder `config`.
fn transcript(config: &Path, folder: &Path, conversation: &str, answer: &str) {
    let project: String = (folder.to_string_lossy().chars())
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let dir = config.join("projects").join(project);
    std::fs::create_dir_all(&dir).unwrap();
    let lines = [
        r#"{"type":"user","uuid":"u1","message":{"role":"user","content":[{"type":"text","text":"Fix the parser"}]}}"#
            .to_owned(),
        format!(
            r#"{{"type":"assistant","uuid":"a1","message":{{"id":"m1","role":"assistant","content":[{{"type":"text","text":"{answer}"}}]}}}}"#
        ),
    ];
    std::fs::write(dir.join(format!("{conversation}.jsonl")), lines.join("\n")).unwrap();
}

fn env(config: &Path) -> Vec<(String, String)> {
    vec![("CLAUDE_CONFIG_DIR".into(), config.display().to_string())]
}

/// The records of `waiting` while an iPhone looks at every one of them.
fn read(saved: &Saved, env: &[(String, String)], ids: &Ids, waiting: &[Waiting<'_>]) -> Vec<(String, String)> {
    let unwatched = all(saved, env, ids, waiting, &Want::Nothing);
    assert!(
        unwatched.len() == waiting.len() && unwatched.iter().all(|(_, json)| json.is_none()),
        "a tab nobody watches is known but not read"
    );
    (all(saved, env, ids, waiting, &Want::All).into_iter())
        .filter_map(|(session, json)| Some((session, json?)))
        .collect()
}

fn texts(json: &str) -> Vec<String> {
    let view: ThreadView = from_json(json).unwrap();
    view.lines.into_iter().map(|line| line.text).collect()
}

#[test]
fn a_claude_tab_without_a_session_shows_its_transcript_and_reads_it_again_once_it_changed() {
    let config = scratch("saved-config");
    let folder = scratch("saved-folder");
    transcript(config.path(), folder.path(), "c1", "Done.");
    let workspaces = [workspace(folder.path(), vec![tab("local-7.1-2", "c1", "claude")])];
    let ids = ids();
    let hub = crate::testing::Server::new();
    let waiting: Vec<Waiting<'_>> = waiting(&hub, &workspaces, &ids, &[]).collect();
    let saved = Saved::default();
    let found = read(&saved, &env(config.path()), &ids, &waiting);
    assert_eq!(found.len(), 1);
    let (session, json) = &found[0];
    assert_eq!(*session, ids.client("local-7.1-2"), "the id the snapshot lists it by");
    let view: ThreadView = from_json(json).unwrap();
    assert_eq!(view.session, *session);
    assert_eq!(view.workspace, ids.workspace(folder.path()));
    assert_eq!(view.title, "Fix the parser");
    assert_eq!(texts(json), ["Fix the parser", "Done."]);

    transcript(config.path(), folder.path(), "c1", "Done, and tested.");
    let again = read(&saved, &env(config.path()), &ids, &waiting);
    assert_eq!(texts(&again[0].1), ["Fix the parser", "Done, and tested."]);
}

#[test]
fn only_a_shown_local_claude_tab_without_a_session_and_with_a_transcript_counts() {
    let config = scratch("saved-others-config");
    let folder = scratch("saved-others-folder");
    for conversation in ["running", "codex", "remote", "hidden"] {
        transcript(config.path(), folder.path(), conversation, "Done.");
    }
    let mut running = tab("c-running", "running", "claude");
    running.session = Some(4);
    let mut hidden = tab("c-hidden", "hidden", "claude");
    hidden.client = None;
    let mut remote = workspace(folder.path(), vec![tab("c-remote", "remote", "claude")]);
    remote.remote = Some("evo-1".into());
    let workspaces = [
        workspace(
            folder.path(),
            vec![
                running,
                tab("c-codex", "codex", "codex"),
                hidden,
                tab("c-missing", "missing", "claude"),
            ],
        ),
        remote,
    ];
    let agents = [Agent {
        id: 4,
        thread: Thread::new(ThreadId::from("t4"), "claude", folder.path()),
        finished: 0,
    }];
    let ids = ids();
    let hub = crate::testing::Server::new();
    let waiting: Vec<Waiting<'_>> = waiting(&hub, &workspaces, &ids, &agents).collect();
    let sessions: Vec<&str> = waiting.iter().map(|waiting| waiting.conversation).collect();
    assert_eq!(
        sessions,
        ["missing"],
        "the server runs one, Codex keeps no such transcript, one is remote"
    );
    assert!(
        read(&Saved::default(), &env(config.path()), &ids, &waiting).is_empty(),
        "a tab whose transcript is gone has no thread"
    );
}

#[test]
fn a_kept_claude_tab_with_nothing_running_shows_its_transcript_under_its_tab_id() {
    let config = scratch("saved-kept-config");
    let folder = scratch("saved-kept-folder");
    transcript(config.path(), folder.path(), "c9", "Done.");
    let mut kept = tab("unused", "c9", "claude");
    kept.id = "t9".into();
    kept.client = None;
    kept.stopped = true;
    let mut alone = workspace(folder.path(), vec![kept]);
    alone.live = None;
    let workspaces = [alone];
    let ids = ids();
    let hub = crate::testing::Server::new();
    let waiting: Vec<Waiting<'_>> = waiting(&hub, &workspaces, &ids, &[]).collect();
    let found = read(&Saved::default(), &env(config.path()), &ids, &waiting);
    assert_eq!(found.len(), 1, "no client needs to show it (docs/phase-30.md, E442)");
    assert_eq!(found[0].0, ids.tab("t9"));
    assert_eq!(texts(&found[0].1), ["Fix the parser", "Done."]);
}
