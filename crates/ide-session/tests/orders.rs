//! What only Dango builds (phase 15 G5), with the features `orders` and `own-agent`: a work order's session in its
//! worktree after a checkpoint with the order's rule, the order's bounds on the wire of each path and the paths that
//! take no role (C48, C72), steering an order's session, stopping while a checkpoint is taken, the checkpoint a
//! user's prompt went out after, and the own agent on an order and continuing a stored conversation.

#![cfg(feature = "orders")]
#![expect(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

mod support;

use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_session::order::{NO_PLANS, OUTSIDE_ORDER};
use ide_session::{
    AgentPath, End, Launch, LaunchError, Order, Outcome, PathKind, Prompt, Registry, RequestKind, Role, Script,
    ScriptTurn, SendError, SessionId, Signal, Step, UserChoices, UserRule, Verdict,
};
#[cfg(feature = "own-agent")]
use ide_session::{Command, Reply};
use ide_thread::{Answer, Decision, EntryKind, Lane, Notice, RequestState, Status, UserMessage};
use serde_json::{Value, json};
use support::{Harness, claude, claude_read, folder, git_env, logged, recorded, stand_in, stand_in_env, waiting};
#[cfg(feature = "own-agent")]
use support::{own_answer, own_config};

fn order(worktree: &Path, build: Option<PathBuf>) -> Order {
    Order {
        order: "o-1".into(),
        role: Role::Builder,
        worktree: worktree.to_path_buf(),
        build_dir: build,
        read_roots: Vec::new(),
        allowed_domains: Vec::new(),
        refuse_outside: true,
        frozen: None,
        repository: None,
        mcp_servers: Vec::new(),
    }
}

/// git for the checkpoints of a repository it makes in `worktree`, with a home folder of its own in `scratch`.
fn repository(scratch: &std::path::Path, worktree: &std::path::Path) -> ide_git::Git {
    std::fs::create_dir_all(worktree).unwrap();
    std::fs::create_dir_all(scratch.join("home")).unwrap();
    let git = ide_git::Git::new(&ide_process::Supervisor::new(), git_env(&scratch.join("home")));
    git.init(worktree, ide_git::Policy::Trusted).unwrap();
    git
}

#[test]
fn an_order_runs_in_its_worktree_after_a_checkpoint_and_its_rule_answers_what_lies_outside() {
    let scratch = folder("order");
    let worktree = scratch.join("wt");
    let git = repository(&scratch, &worktree);
    let turn = ScriptTurn::new(
        vec![
            Step::Say("Reading.".into()),
            Step::Write {
                path: "src/lib.rs".into(),
                contents: "pub fn f() {}\n".into(),
            },
            Step::Ask {
                tool: "Bash".into(),
                input: json!({"command": "git push origin main"}),
            },
            Step::Question("Which name?".into()),
            Step::Plan("1. Rename it".into()),
            Step::Say("Done.".into()),
        ],
        End::Succeed,
    );
    let mut harness = Harness::new();
    let script = Script {
        turns: vec![turn],
        pace: Duration::ZERO,
    };
    let mut launch = Launch::new(
        AgentPath::Scripted(script),
        &worktree,
        Vec::new(),
        UserChoices::default(),
    );
    launch.order = Some(order7(&worktree));
    launch.git = Some(git.clone());
    let rule = launch.rule();
    let session = harness.registry.start(launch, rule).unwrap();
    let watcher = harness.follow(session);
    let driver = harness.registry.get_mut(session).unwrap();
    let first = driver.send(Prompt::new("Build it")).unwrap();
    harness.until(watcher, "the question", |s| waiting(s).is_some());
    let question = waiting(&harness.signals(watcher)).unwrap();
    let driver = harness.registry.get_mut(session).unwrap();
    assert!(driver.waits_for_user());
    assert!(
        driver.answer_permission(&question, true, None).is_err(),
        "a question takes no permission"
    );
    let answer = Answer {
        question: "Which name?".into(),
        answer: "f".into(),
    };
    driver.answer_questions(&question, vec![answer]).unwrap();
    let end = harness.end_of(watcher, first);
    assert_eq!(end.outcome, Outcome::Succeeded);
    let checkpoint = end.checkpoint.expect("a checkpoint before the prompt");
    assert_eq!(checkpoint.thread.as_str(), "o-7-builder");
    assert_eq!(
        std::fs::read_to_string(worktree.join("src/lib.rs")).unwrap(),
        "pub fn f() {}\n"
    );
    let signals = harness.signals(watcher);
    let decided: Vec<&Verdict> = signals
        .iter()
        .filter_map(|s| match s {
            Signal::Decided { verdict, .. } => Some(verdict),
            _ => None,
        })
        .collect();
    assert_eq!(
        decided,
        [&Verdict::Deny(OUTSIDE_ORDER.into()), &Verdict::Deny(NO_PLANS.into())]
    );
    let waited: Vec<RequestKind> = signals
        .iter()
        .filter_map(|s| match s {
            Signal::Waiting { kind, .. } => Some(*kind),
            _ => None,
        })
        .collect();
    assert_eq!(waited, [RequestKind::Question]);
    let started = signals.iter().position(|s| *s == Signal::TurnStarted(first)).unwrap();
    let ended = signals.iter().position(|s| matches!(s, Signal::TurnEnded(_))).unwrap();
    assert!(started < ended);
    let thread = harness.registry.get(session).unwrap().thread().clone();
    let denied = thread.entries(&Lane::Main).iter().any(|e| {
        matches!(&e.kind, EntryKind::PermissionRequest(r)
            if matches!(&r.state, RequestState::Decided(Decision::Denied { message: Some(m) }) if m == OUTSIDE_ORDER))
    });
    assert!(denied, "the agent hears why");
    let second = harness
        .registry
        .get_mut(session)
        .unwrap()
        .send(Prompt::new("Again"))
        .unwrap();
    assert_eq!(harness.end_of(watcher, second).outcome, Outcome::Succeeded);
    let checkpoints = ide_git::Checkpoints::open(&git, &worktree).unwrap();
    let thread = ide_git::CheckpointThread::new("o-7-builder").unwrap();
    assert_eq!(checkpoints.list(Some(&thread)).unwrap().len(), 2);
}

#[test]
fn steering_reaches_the_user_s_agent_at_once_and_waits_for_the_turn_in_an_order() {
    let scratch = folder("steer");
    let mut harness = Harness::new();
    let answer = ScriptTurn::new(vec![Step::Say("Steered.".into())], End::Succeed);
    let users = scripted(&mut harness, &scratch, vec![answer], None);
    let watcher = harness.follow(users);
    harness.until(watcher, "the open session", |s| s.contains(&Signal::Ready));
    let driver = harness.registry.get_mut(users).unwrap();
    assert_eq!(driver.steer(message("Look at the tests")), Ok(None));
    assert_eq!(driver.queued(), 0, "it went to the agent, not into the queue");
    harness.until_state("the steered answer", |r| says(r, users, "Steered."));
    assert!(
        !(harness.signals(watcher).iter()).any(|s| matches!(s, Signal::TurnStarted(_))),
        "no turn of the driver"
    );

    let worktree = scratch.join("wt");
    std::fs::create_dir_all(&worktree).unwrap();
    let hanging = ScriptTurn::new(Vec::new(), End::Hang);
    let orders = scripted(&mut harness, &worktree, vec![hanging], Some(order7(&worktree)));
    let runtime = harness.follow(orders);
    let first = harness
        .registry
        .get_mut(orders)
        .unwrap()
        .send(Prompt::new("Build it"))
        .unwrap();
    harness.until(runtime, "the hanging turn", |s| s.contains(&Signal::TurnStarted(first)));
    let driver = harness.registry.get_mut(orders).unwrap();
    assert_eq!(driver.steer(message("And the docs")), Ok(None));
    assert_eq!(driver.queued(), 1, "an order's session holds it for the turn's end");
    driver.stop_turn();
    assert_eq!(harness.end_of(runtime, first).outcome, Outcome::Cancelled);
    harness.until(runtime, "the steered prompt's turn", |s| {
        s.iter().filter(|s| matches!(s, Signal::TurnEnded(_))).count() == 2
    });
    let last = (harness.signals(runtime).into_iter()).rev().find_map(|s| match s {
        Signal::TurnEnded(end) => Some(end.outcome),
        _ => None,
    });
    assert_eq!(last, Some(Outcome::Succeeded));
    let driver = harness.registry.get_mut(orders).unwrap();
    driver.stop();
    assert_eq!(driver.steer(message("Still there?")), Err(SendError::Ended));
}

#[test]
fn stopping_while_the_checkpoint_is_taken_also_stops_a_turn_the_agent_began_by_itself() {
    let scratch = folder("stop-checkpointing");
    let worktree = scratch.join("wt");
    let git = repository(&scratch, &worktree);
    let own = ScriptTurn::new(vec![Step::Say("On my own.".into())], End::Hang);
    let script = Script {
        turns: vec![own],
        pace: Duration::ZERO,
    };
    let mut launch = Launch::new(
        AgentPath::Scripted(script),
        &worktree,
        Vec::new(),
        UserChoices::default(),
    );
    launch.git = Some(git);
    let mut harness = Harness::new();
    let session = harness.registry.start(launch, Box::new(UserRule)).unwrap();
    let watcher = harness.follow(session);
    harness.until(watcher, "the open session", |s| s.contains(&Signal::Ready));
    let driver = harness.registry.get_mut(session).unwrap();
    driver.steer(message("Carry on")).unwrap();
    let turn = driver.send(Prompt::new("Then this")).unwrap();
    driver.stop_turn();
    assert_eq!(harness.end_of(watcher, turn).outcome, Outcome::Cancelled);
    harness.until_state("the agent's own turn to stop", |r| {
        let thread = r.get(session).unwrap().thread();
        thread.status() == Status::Idle
            && (thread.entries(&Lane::Main).iter()).any(|e| matches!(e.kind, EntryKind::Notice(Notice::Interrupted)))
    });
    let thread = harness.registry.get(session).unwrap().thread().clone();
    let prompts = (thread.entries(&Lane::Main).iter())
        .filter(|e| matches!(e.kind, EntryKind::UserMessage(_)))
        .count();
    assert_eq!(prompts, 1, "the stopped prompt never went out");
    assert!(!harness.signals(watcher).contains(&Signal::TurnStarted(turn)));
}

#[test]
fn the_checkpoint_of_a_prompt_stopped_while_it_was_taken_is_finished() {
    let scratch = folder("stop-finishes");
    let worktree = scratch.join("wt");
    let script = Script {
        turns: Vec::new(),
        pace: Duration::ZERO,
    };
    let mut launch = Launch::new(
        AgentPath::Scripted(script),
        &worktree,
        Vec::new(),
        UserChoices::default(),
    );
    launch.git = Some(repository(&scratch, &worktree));
    let mut harness = Harness::new();
    let session = harness.registry.start(launch, Box::new(UserRule)).unwrap();
    let watcher = harness.follow(session);
    harness.until(watcher, "the open session", |s| s.contains(&Signal::Ready));
    let driver = harness.registry.get_mut(session).unwrap();
    let turn = driver.send(Prompt::new("Never mind")).unwrap();
    driver.stop_turn();
    assert_eq!(harness.end_of(watcher, turn).outcome, Outcome::Cancelled);
    harness.until(watcher, "the end in the stopped prompt's checkpoint", |s| {
        s.iter().any(
            |s| matches!(s, Signal::CheckpointFinished { turn: t, finished, .. } if *t == turn && finished.finished),
        )
    });
}

fn message(text: &str) -> UserMessage {
    UserMessage {
        text: text.into(),
        ..UserMessage::default()
    }
}

fn says(registry: &Registry, session: SessionId, text: &str) -> bool {
    let thread = registry.get(session).unwrap().thread();
    (thread.entries(&Lane::Main).iter()).any(|e| matches!(&e.kind, EntryKind::AgentMessage(m) if m.markdown == text))
}

fn start(harness: &mut Harness, launch: Launch) -> SessionId {
    let rule = launch.rule();
    harness.registry.start(launch, rule).unwrap()
}

/// A scripted session in `folder` that plays `turns`, for `order` or else the user.
fn scripted(harness: &mut Harness, folder: &Path, turns: Vec<ScriptTurn>, order: Option<Order>) -> SessionId {
    let script = Script {
        turns,
        pace: Duration::ZERO,
    };
    let mut launch = Launch::new(AgentPath::Scripted(script), folder, Vec::new(), UserChoices::default());
    launch.order = order;
    start(harness, launch)
}

/// The order of the scripted tests, `o-7`, in `worktree`.
fn order7(worktree: &Path) -> Order {
    let mut order = order(worktree, None);
    order.order = "o-7".into();
    order
}

/// Starts the user's session `launch` and follows it.
fn follow(harness: &mut Harness, launch: Launch) -> (SessionId, ide_session::SubscriberId) {
    let session = harness.registry.start(launch, Box::new(UserRule)).unwrap();
    (session, harness.follow(session))
}

fn say(harness: &mut Harness, session: SessionId, text: &str) -> ide_session::TurnId {
    send(harness, session, Prompt::new(text))
}

fn send(harness: &mut Harness, session: SessionId, prompt: Prompt) -> ide_session::TurnId {
    harness.registry.get_mut(session).unwrap().send(prompt).unwrap()
}

#[test]
fn a_codex_order_runs_on_a_server_of_its_own_with_no_approvals_and_its_rule_refuses_what_asks() {
    let scratch = folder("codex-order");
    let log = scratch.join("sent.ndjson");
    let build = scratch.join("build");
    let path = AgentPath::Codex {
        program: stand_in(),
        version: None,
        shared: false,
    };
    let mut harness = Harness::new();
    let order = order(&scratch, Some(build.clone()));
    let session = start(
        &mut harness,
        Launch::ordered(path, &scratch, stand_in_env("codex", &log), order),
    );
    let watcher = harness.follow(session);
    let first = send(&mut harness, session, Prompt::new("list the files"));
    assert_eq!(harness.end_of(watcher, first).outcome, Outcome::Succeeded);
    let denied = harness
        .signals(watcher)
        .iter()
        .filter(|s| {
            matches!(
                s,
                Signal::Decided {
                    verdict: Verdict::Deny(_),
                    ..
                }
            )
        })
        .count();
    assert_eq!(denied, 2, "the command and the edit asked, and the order refused both");
    let mut prompt = Prompt::new("answer as JSON");
    prompt.schema = Some(json!({"type": "object", "properties": {"verdict": {"type": "string"}}}));
    let second = send(&mut harness, session, prompt);
    harness.end_of(watcher, second);
    let sent = logged(&log);
    let opened = sent.iter().find(|l| l["method"] == "thread/start").unwrap();
    assert_eq!(opened["params"]["approvalPolicy"], "never");
    assert_eq!(opened["params"]["sandbox"], "workspace-write");
    let turns: Vec<&Value> = sent.iter().filter(|l| l["method"] == "turn/start").collect();
    assert_eq!(turns.len(), 2);
    for turn in &turns {
        assert_eq!(turn["params"]["approvalPolicy"], "never");
        assert_eq!(
            turn["params"]["sandboxPolicy"],
            json!({"type": "workspaceWrite", "writableRoots": [build.to_string_lossy()], "networkAccess": false,
                   "excludeTmpdirEnvVar": true, "excludeSlashTmp": true})
        );
    }
    assert!(turns[0]["params"].get("outputSchema").is_none());
    assert_eq!(turns[1]["params"]["outputSchema"]["type"], "object");
}

#[test]
fn opencode_acp_and_paths_without_an_allow_list_take_no_order_and_start_nothing() {
    let scratch = folder("refused");
    let mut registry = Harness::new().registry;
    let refused = |registry: &mut Registry, path: AgentPath, order: Order| {
        let launch = Launch::ordered(path, &scratch, Vec::new(), order);
        let rule = launch.rule();
        registry.start(launch, rule).err()
    };
    let missing = PathBuf::from("/nonexistent/agent");
    let opencode = AgentPath::OpenCode {
        program: missing.clone(),
        version: None,
    };
    assert_eq!(
        refused(&mut registry, opencode, order(&scratch, None)),
        Some(LaunchError::NoRole {
            path: PathKind::OpenCode
        })
    );
    let acp = ide_acp::Launch::new("gemini", "Gemini CLI", &missing, Vec::new(), Vec::new(), &*scratch);
    assert_eq!(
        refused(&mut registry, AgentPath::Acp(Box::new(acp)), order(&scratch, None)),
        Some(LaunchError::NoRole { path: PathKind::Acp })
    );
    let mut online = order(&scratch, None);
    online.allowed_domains = vec!["crates.io".into()];
    let codex = AgentPath::Codex {
        program: missing.clone(),
        version: None,
        shared: false,
    };
    assert!(matches!(
        refused(&mut registry, codex, online),
        Some(LaunchError::Unsupported {
            path: PathKind::Codex,
            ..
        })
    ));
    let elsewhere = order(&scratch.join("other"), None);
    let claude = AgentPath::claude(missing);
    assert!(matches!(
        refused(&mut registry, claude, elsewhere),
        Some(LaunchError::Folder { .. })
    ));
    assert!(registry.is_empty());
}

#[test]
fn a_claude_order_starts_without_questions_mcp_or_bypass_and_with_its_sandbox() {
    let scratch = folder("claude-order");
    let frames = recorded("api_retry.ndjson", None);
    let (path, env) = claude(&scratch, &frames, &[], false);
    let mut harness = Harness::new();
    let order = order(&scratch, Some(scratch.join("build")));
    let session = start(&mut harness, Launch::ordered(path, &scratch, env, order));
    let watcher = harness.follow(session);
    let turn = send(&mut harness, session, Prompt::new("Build it"));
    assert_eq!(harness.end_of(watcher, turn).outcome, Outcome::Succeeded);
    let args = std::fs::read_to_string(scratch.join("args.txt")).unwrap();
    let args: Vec<&str> = args.lines().collect();
    assert!(args.contains(&"--permission-mode=dontAsk"), "{args:?}");
    assert!(args.contains(&"--strict-mcp-config"));
    assert!(!args.iter().any(|a| a.contains("dangerously")));
    let settings = args.iter().find_map(|a| a.strip_prefix("--settings=")).unwrap();
    let settings: Value = serde_json::from_str(settings).unwrap();
    assert_eq!(settings["sandbox"]["allowUnsandboxedCommands"], false);
    assert!(
        args.iter()
            .any(|a| a.starts_with("--disallowedTools=") && a.contains("Bash(git push:*)"))
    );
}

#[test]
#[cfg(feature = "own-agent")]
fn the_own_agent_works_on_an_order_under_the_orders_policy_and_ends_its_turns_typed() {
    use ide_agent::stub::{Answer, Stub};
    let scratch = folder("own");
    let project = scratch.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let project = project.canonicalize().unwrap();
    let refused = json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}});
    let stub = Stub::script(vec![Answer::events(&own_answer("Done.")), Answer::json(401, &refused)]).unwrap();
    let config = own_config(&project, &stub.url(), None);
    let mut elsewhere = order(&scratch, None);
    elsewhere.order = "o-2".into();
    let mut harness = Harness::new();
    let launch = Launch::ordered(
        AgentPath::Own(Box::new(config.clone())),
        &scratch,
        Vec::new(),
        elsewhere,
    );
    let rule = launch.rule();
    assert!(matches!(
        harness.registry.start(launch, rule),
        Err(LaunchError::Folder { .. })
    ));
    let order = order(&project, Some(scratch.join("build")));
    let launch = Launch::ordered(AgentPath::Own(Box::new(config)), &project, Vec::new(), order);
    let session = start(&mut harness, launch);
    let driver = harness.registry.get(session).unwrap();
    assert!(driver.own().is_some() && driver.session::<ide_opencode::Session>().is_none());
    let watcher = harness.follow(session);
    let first = send(&mut harness, session, Prompt::new("Build it"));
    assert_eq!(harness.end_of(watcher, first).outcome, Outcome::Succeeded);
    assert_eq!(
        harness.registry.get(session).unwrap().thread().mode(),
        Some(ide_agent::session::mode_id(ide_agent::Approval::All))
    );
    let second = send(&mut harness, session, Prompt::new("Again"));
    assert!(matches!(harness.end_of(watcher, second).outcome, Outcome::Failed(_)));
    let driver = harness.registry.get_mut(session).unwrap();
    for set in [
        Command::SetModel("another".to_owned().into()),
        Command::SetEffort(Some("high".into())),
        Command::SetEffort(None),
    ] {
        assert!(matches!(driver.apply(set), Reply::Applied(Ok(()))));
    }
    let _ = UserRule;
}

#[test]
fn claude_hands_on_the_message_id_and_the_checkpoint_and_records_the_turn_s_end_in_it() {
    let scratch = folder("claude-delivered");
    let worktree = scratch.join("wt");
    std::fs::create_dir_all(&worktree).unwrap();
    std::fs::create_dir_all(scratch.join("home")).unwrap();
    let git = ide_git::Git::new(&ide_process::Supervisor::new(), git_env(&scratch.join("home")));
    git.init(&worktree, ide_git::Policy::Trusted).unwrap();
    let (path, env) = claude(&scratch, &recorded("api_retry.ndjson", None), &[], false);
    let mut launch = Launch::new(path, &worktree, env, UserChoices::default());
    launch.git = Some(git);
    let mut harness = Harness::new();
    let (session, watcher) = follow(&mut harness, launch);
    let turn = say(&mut harness, session, "Fix the build\nand test it");
    let end = harness.end_of(watcher, turn);
    assert_eq!(end.outcome, Outcome::Succeeded);
    let delivered = harness.signals(watcher).into_iter().find_map(|s| match s {
        Signal::Delivered {
            turn: t,
            sent: Ok(Some(id)),
            checkpoint: Some(checkpoint),
        } if t == turn => Some((id, checkpoint)),
        _ => None,
    });
    let (id, checkpoint) = delivered.expect("the prompt went out with its id, after its checkpoint");
    assert_eq!(checkpoint.label, "Fix the build…", "labelled as the AI tab labels it");
    assert_eq!(end.checkpoint.as_ref(), Some(&checkpoint));
    harness.until_state("the message on the wire", |_| claude_read(&scratch).contains(&id));
    harness.until(watcher, "the turn's end in its checkpoint", |s| {
        s.iter()
            .any(|s| matches!(s, Signal::CheckpointFinished { turn: t, .. } if *t == turn))
    });
    let started = harness.signals(watcher).into_iter().find_map(|s| match s {
        Signal::CheckpointFinished { turn: t, started, .. } if t == turn => Some(started),
        _ => None,
    });
    assert_eq!(started, Some(checkpoint.commit));
}

#[test]
#[cfg(feature = "own-agent")]
fn the_own_agent_continues_a_conversation_its_caller_read_from_the_store() {
    use ide_agent::stub::{Answer, Stub};
    let scratch = folder("own-stored");
    let project = scratch.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let project = project.canonicalize().unwrap();
    let store = scratch.join("thread.json");
    let answers = vec![
        Answer::events(&own_answer("First answer.")),
        Answer::events(&own_answer("Second answer.")),
    ];
    let stub = Stub::script(answers).unwrap();
    let mut harness = Harness::new();
    let config = own_config(&project, &stub.url(), Some(store.clone()));
    let launch = Launch::new(
        AgentPath::Own(Box::new(config)),
        &project,
        Vec::new(),
        UserChoices::default(),
    );
    let (first, watcher) = follow(&mut harness, launch);
    let turn = say(&mut harness, first, "Build it");
    assert_eq!(harness.end_of(watcher, turn).outcome, Outcome::Succeeded);
    harness.registry.remove(first);
    let stored = ide_agent::store::load(&store).unwrap();
    let config = own_config(&project, &stub.url(), Some(store));
    let path = AgentPath::OwnStored(Box::new(config), Box::new(stored));
    let launch = Launch::new(path, &project, Vec::new(), UserChoices::default());
    let (second, watcher) = follow(&mut harness, launch);
    harness.until_state("the stored conversation shown again", |r| {
        says(r, second, "First answer.")
    });
    let turn = say(&mut harness, second, "Again");
    assert_eq!(harness.end_of(watcher, turn).outcome, Outcome::Succeeded);
    harness.until_state("the second answer shown", |r| says(r, second, "Second answer."));
    let asked = stub.seen().last().map(|seen| seen.body.clone()).unwrap_or_default();
    assert!(
        asked.contains("Build it") && asked.contains("First answer."),
        "the conversation goes on: {asked}"
    );
}
