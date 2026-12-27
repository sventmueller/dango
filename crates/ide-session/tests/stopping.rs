//! Stopping an agent that does not react: the notice after ten seconds, the end of the agent by a stop after it alone,
//! and the conversation that goes on with the prompts that waited. The time is moved by hand.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test helpers, which the allow-*-in-tests settings miss"
)]

mod support;

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use ide_core::explain::Explained;
use ide_core::testing::{ManualClock, Scratch};
use ide_session::{
    Acceptance, AgentPath, Command, Delivery, End, Launch, Outcome, Prompt, Registry, Reply, Script, ScriptTurn,
    SessionId, SessionState, Signal, Step, SubscriberId, TurnId, UserChoices, UserRule,
};
use ide_thread::{EntryKind, InfoLevel, Lane, Notice, Status};
use support::{Harness, folder, logged, stand_in, stand_in_env};

const UNHEEDED: &str = "Der Agent reagiert nicht auf das Stoppen. Stoppe noch einmal, um ihn zu beenden. Die nächste Nachricht setzt die Unterhaltung fort.";
const UNCLEAR: &str =
    "Ob der Agent die Nachricht annahm, ist unklar. Sieh im Verlauf nach, bevor du sie noch einmal sendest.";
const ENDED: &str = "Der Agent wurde beendet. Die nächste Nachricht setzt die Unterhaltung fort.";

/// One session whose time the test moves.
struct Run {
    harness: Harness,
    clock: ManualClock,
    session: SessionId,
    watcher: SubscriberId,
}

impl Run {
    fn start(launch: Launch) -> Run {
        let clock = ManualClock::new();
        let mut harness = Harness::timed(&clock);
        let session = harness.registry.start(launch, Box::new(UserRule)).unwrap();
        let watcher = harness.follow(session);
        harness.until(watcher, "the open session", |s| s.contains(&Signal::Ready));
        Run {
            harness,
            clock,
            session,
            watcher,
        }
    }

    fn scripted(folder: &Path, turns: Vec<ScriptTurn>) -> Run {
        let script = Script {
            turns,
            pace: Duration::ZERO,
        };
        Run::start(Launch::new(
            AgentPath::Scripted(script),
            folder,
            Vec::new(),
            UserChoices::default(),
        ))
    }

    fn driver(&mut self) -> &mut ide_session::Driver {
        self.harness.registry.get_mut(self.session).unwrap()
    }

    fn send(&mut self, text: &str) -> TurnId {
        self.driver().send(Prompt::new(text)).unwrap()
    }

    /// Sends `text` and waits until the agent works on it.
    fn begin(&mut self, text: &str) -> TurnId {
        let turn = self.send(text);
        self.harness.until(self.watcher, "the turn to begin", |s| {
            s.contains(&Signal::TurnStarted(turn))
        });
        turn
    }

    /// Moves the time on by `by` and has the session look, twice, so what the first look told is taken in.
    fn pass(&mut self, by: Duration) {
        self.clock.advance(by);
        self.harness.flush(self.session);
        self.harness.flush(self.session);
    }

    fn warnings(&self) -> Vec<String> {
        warnings(&self.harness.registry, self.session)
    }

    /// The user's messages the thread shows.
    fn asked(&self) -> Vec<String> {
        let thread = self.harness.registry.get(self.session).unwrap().thread();
        (thread.entries(&Lane::Main).iter())
            .filter_map(|entry| match &entry.kind {
                EntryKind::UserMessage(message) => Some(message.text.clone()),
                _ => None,
            })
            .collect()
    }

    /// Stops the turn that runs, lets the agent's time pass and stops it once more.
    fn end_the_agent(&mut self) {
        self.driver().stop_turn();
        self.pass(Duration::from_secs(10));
        assert_eq!(self.warnings(), [UNHEEDED]);
        self.driver().stop_turn();
    }

    fn state(&mut self) -> SessionState {
        match self.driver().apply(Command::State) {
            Reply::State(state) => state,
            other => panic!("no state: {other:?}"),
        }
    }

    fn ended(&self) -> bool {
        (self.harness.signals(self.watcher).iter()).any(|signal| matches!(signal, Signal::Ended { .. }))
    }
}

fn warnings(registry: &Registry, session: SessionId) -> Vec<String> {
    let thread = registry.get(session).unwrap().thread();
    (thread.entries(&Lane::Main).iter())
        .filter_map(|entry| match &entry.kind {
            EntryKind::Notice(Notice::Info {
                level: InfoLevel::Warning,
                text,
            }) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn deaf() -> ScriptTurn {
    ScriptTurn::new(Vec::new(), End::Deaf)
}

fn says(text: &str) -> ScriptTurn {
    ScriptTurn::new(vec![Step::Say(text.into())], End::Succeed)
}

#[test]
fn an_agent_that_ignores_the_stop_is_told_of_after_ten_seconds_and_no_haste_ends_it() {
    let scratch = folder("stop-deaf");
    let mut run = Run::scripted(&scratch, vec![deaf()]);
    let turn = run.begin("Wait");
    for _ in 0..3 {
        run.driver().stop_turn();
    }
    run.pass(Duration::from_millis(9_900));
    run.driver().stop_turn();
    assert!(run.warnings().is_empty(), "the agent still has time");
    run.pass(Duration::from_millis(100));
    assert_eq!(run.warnings(), [UNHEEDED], "counted from the first stop");
    run.pass(Duration::from_secs(600));
    assert_eq!(run.warnings(), [UNHEEDED], "told once");
    assert_eq!(run.driver().turn(), Some(turn), "nobody ends the agent but the user");
    assert!(!run.driver().is_ended() && !run.ended());
}

#[test]
fn a_stop_after_the_notice_ends_the_agent_alone_and_what_waited_goes_out_once() {
    let scratch = folder("stop-ends");
    let mut run = Run::scripted(&scratch, vec![deaf(), says("Back."), says("And again.")]);
    let hung = run.begin("Wait");
    let waiting = run.send("Then this");
    run.end_the_agent();
    assert_eq!(run.harness.end_of(run.watcher, hung).outcome, Outcome::Cancelled);
    assert_eq!(run.harness.end_of(run.watcher, waiting).outcome, Outcome::Succeeded);
    assert_eq!(run.warnings(), [ENDED]);
    assert_eq!(
        run.asked(),
        ["Wait", "Then this"],
        "the conversation stays, nothing twice"
    );
    let after = run.send("Once more");
    assert_eq!(run.harness.end_of(run.watcher, after).outcome, Outcome::Succeeded);
    assert_eq!(run.asked(), ["Wait", "Then this", "Once more"]);
    assert!(!run.ended(), "the session itself went on");
}

#[test]
fn an_ended_agent_rests_until_the_next_prompt_and_leaves_nothing_running() {
    let scratch = folder("stop-rests");
    let mut run = Run::scripted(&scratch, vec![deaf(), says("Back.")]);
    let hung = run.begin("Wait");
    run.end_the_agent();
    assert_eq!(run.harness.end_of(run.watcher, hung).outcome, Outcome::Cancelled);
    run.driver().stop_turn();
    run.pass(Duration::from_secs(60));
    let state = run.state();
    assert!(
        state.takes_prompts && !state.ended,
        "a view goes on handing it prompts: {state:?}"
    );
    assert_eq!(run.driver().thread().status(), Status::Idle);
    assert!(!run.driver().is_working() && !run.driver().is_ready());
    let next = run.send("Go on");
    assert_eq!(run.harness.end_of(run.watcher, next).outcome, Outcome::Succeeded);
    assert_eq!(run.asked(), ["Wait", "Go on"]);
}

#[test]
fn a_session_ended_while_its_agent_rests_tells_its_end() {
    let scratch = folder("stop-closed");
    let mut run = Run::scripted(&scratch, vec![deaf()]);
    let hung = run.begin("Wait");
    run.end_the_agent();
    run.harness.end_of(run.watcher, hung);
    run.driver().stop();
    run.harness.until(run.watcher, "the session's end", |s| {
        s.iter().any(|signal| matches!(signal, Signal::Ended { .. }))
    });
    assert!(run.driver().is_ended());
}

#[test]
fn a_stop_the_agent_followed_does_not_count_for_the_next_turn() {
    let scratch = folder("stop-obeyed");
    let obeys = ScriptTurn::new(Vec::new(), End::Hang);
    let mut run = Run::scripted(&scratch, vec![obeys, deaf()]);
    let first = run.begin("Wait");
    run.driver().stop_turn();
    assert_eq!(run.harness.end_of(run.watcher, first).outcome, Outcome::Cancelled);
    run.pass(Duration::from_secs(8));
    run.begin("Wait again");
    run.driver().stop_turn();
    run.pass(Duration::from_secs(9));
    assert!(run.warnings().is_empty(), "the second turn has its own ten seconds");
    run.pass(Duration::from_secs(1));
    assert_eq!(run.warnings(), [UNHEEDED]);
}

#[test]
fn asking_without_the_user_never_ends_an_agent() {
    let scratch = folder("stop-asked");
    let mut run = Run::scripted(&scratch, vec![deaf()]);
    let turn = run.begin("Wait");
    for _ in 0..3 {
        assert!(run.driver().ask_to_stop());
        run.pass(Duration::from_secs(20));
    }
    assert!(run.warnings().is_empty());
    assert_eq!(run.driver().turn(), Some(turn));
}

/// The conversation the `claude` of [`deaf_claude`] opens.
const CONVERSATION: &str = "0b7d3a52-3c1e-4f8f-9c53-6a1f1d1f6a11";

/// A `claude` that leaves its first run's turns open until the second interrupt, and answers each prompt once it was
/// started again; it notes its command lines in `argv` and what it reads in `heard`.
fn deaf_claude(dir: &Scratch) -> Launch {
    let body = r#"#!/bin/sh
here=$(dirname "$0")
printf '%s\n' "$*" >> "$here/argv"
runs=$(grep -c '' "$here/argv")
told= interrupts=0
while IFS= read -r frame; do
    printf '%s\n' "$frame" >> "$here/heard"
    case "$frame" in
        *'"subtype":"interrupt"'*)
            interrupts=$((interrupts + 1))
            [ "$interrupts" -lt 2 ] ||
                printf '{"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"aborted_streaming","session_id":"CONVERSATION"}\n'
            ;;
        *'"type":"control_request"'*)
            id=$(printf '%s' "$frame" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
            printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":{"commands":[],"models":[],"account":{},"output_style":"default"}}}\n' "$id"
            if [ -z "$told" ]; then
                told=1
                printf '{"type":"system","subtype":"init","session_id":"CONVERSATION","cwd":"/","model":"claude-haiku-5-5","permissionMode":"default","tools":[]}\n'
            fi
            ;;
        *'"type":"user"'*)
            [ "$runs" -gt 1 ] || continue
            printf '%s\n' '{"type":"assistant","message":{"id":"reply","content":[{"type":"text","text":"done"}]},"parent_tool_use_id":null}'
            printf '{"type":"result","subtype":"success","is_error":false,"result":"done","session_id":"CONVERSATION"}\n'
            ;;
    esac
done
"#;
    let program = ide_core::testing::script(dir, "claude", &body.replace("CONVERSATION", CONVERSATION));
    let env = vec![
        ("PATH".to_string(), "/usr/bin:/bin".to_string()),
        (
            "CLAUDE_CONFIG_DIR".to_string(),
            dir.join("config").to_string_lossy().into_owned(),
        ),
    ];
    Launch::new(AgentPath::claude(program), &**dir, env, UserChoices::default())
}

fn lines(dir: &Scratch, name: &str) -> Vec<String> {
    let text = std::fs::read_to_string(dir.join(name)).unwrap_or_default();
    text.lines().map(str::to_owned).collect()
}

/// How often the prompt `text` reached the agent.
fn heard(dir: &Scratch, text: &str) -> usize {
    let quoted = format!("\"text\":\"{text}\"");
    (lines(dir, "heard").iter())
        .filter(|line| line.contains(&quoted))
        .count()
}

/// A session of [`deaf_claude`] whose first turn hangs in the conversation it opened.
fn hung_claude(dir: &Scratch) -> (Run, TurnId) {
    hang(Run::start(deaf_claude(dir)))
}

/// `run` in a turn its agent hangs in, once the agent named the conversation it can go on with.
fn hang(mut run: Run) -> (Run, TurnId) {
    let hung = run.begin("hang");
    let session = run.session;
    run.harness.until_state("the conversation to open", |registry| {
        registry.get(session).unwrap().session_id() == Some(CONVERSATION)
    });
    (run, hung)
}

#[test]
fn claude_takes_up_its_conversation_again_with_what_waited() {
    let scratch = folder("stop-claude");
    let (mut run, hung) = hung_claude(&scratch);
    let waiting = run.send("then this");
    run.end_the_agent();
    assert_eq!(run.harness.end_of(run.watcher, hung).outcome, Outcome::Cancelled);
    assert_eq!(run.harness.end_of(run.watcher, waiting).outcome, Outcome::Succeeded);
    let starts = lines(&scratch, "argv");
    assert_eq!(starts.len(), 2);
    assert!(starts[1].contains(&format!("--resume={CONVERSATION}")), "{}", starts[1]);
    assert_eq!((heard(&scratch, "hang"), heard(&scratch, "then this")), (1, 1));
    assert_eq!(run.asked(), ["hang", "then this"]);
    assert!(!run.ended());
}

/// The record Claude Code keeps of [`CONVERSATION`] in the stand-in's folder, holding `text`.
fn record(dir: &Scratch, text: &str) {
    let folder = dir
        .join("config/projects")
        .join(ide_claude::history::project_folder(dir));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(format!("{CONVERSATION}.jsonl")), text).unwrap();
}

/// Ends the hung agent after `into` went into its turn, with the record `record` makes of that message's id; where
/// the message stood then and how often the agents read it.
fn ended_with_a_message_in_the_turn(name: &str, record: impl Fn(&Scratch, &str)) -> (Run, TurnId, Scratch) {
    let scratch = folder(name);
    let (mut run, hung) = hung_claude(&scratch);
    let id = run.driver().steer(Prompt::new("into it").message).unwrap().unwrap();
    let turn = run.driver().steered().unwrap();
    let session = run.session;
    run.harness
        .until_state("the message to arrive", |_| heard(&scratch, "into it") == 1);
    record(&scratch, &id);
    run.end_the_agent();
    assert_eq!(run.harness.end_of(run.watcher, hung).outcome, Outcome::Cancelled);
    let next = run.send("go on");
    assert_eq!(run.harness.end_of(run.watcher, next).outcome, Outcome::Succeeded);
    assert_eq!(heard(&scratch, "hang"), 1, "the user ended that turn");
    assert!(run.harness.registry.get(session).is_some());
    (run, turn, scratch)
}

#[test]
fn a_message_the_ended_claude_recorded_is_taken_and_one_it_did_not_record_goes_again_under_its_id() {
    let (mut run, turn, scratch) = ended_with_a_message_in_the_turn("stop-recorded", |dir, id| {
        record(dir, &format!("{{\"uuid\":\"{id}\"}}\n"))
    });
    assert_eq!(run.driver().acceptance(turn), Some(Acceptance::Taken));
    assert_eq!(heard(&scratch, "into it"), 1);
    assert_eq!(run.warnings(), [ENDED]);

    let (run, _, scratch) = ended_with_a_message_in_the_turn("stop-unrecorded", |dir, _| record(dir, "{}\n"));
    assert_eq!(heard(&scratch, "into it"), 2, "it provably never arrived");
    assert_eq!(
        run.asked(),
        ["hang", "into it", "go on"],
        "shown once, before what came later"
    );
    let ids: BTreeSet<String> = (lines(&scratch, "heard").iter())
        .filter(|line| line.contains("into it"))
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .map(|frame| frame["uuid"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(ids.len(), 1, "{ids:?}");
}

#[test]
fn a_message_nobody_can_tell_of_is_told_as_unclear_and_never_sent_again() {
    let (mut run, turn, scratch) = ended_with_a_message_in_the_turn("stop-unclear", |_, _| {});
    assert_eq!(run.driver().acceptance(turn), Some(Acceptance::Unclear));
    assert_eq!(heard(&scratch, "into it"), 1);
    assert_eq!(run.warnings(), [ENDED, UNCLEAR]);
}

#[test]
fn a_model_and_an_effort_picked_while_the_agent_rests_are_those_it_starts_with_and_only_a_prompt_starts_it() {
    let scratch = folder("stop-model");
    let (mut run, hung) = hung_claude(&scratch);
    run.end_the_agent();
    run.harness.end_of(run.watcher, hung);
    assert_eq!(run.driver().set_model("claude-opus-5-5"), Ok(()));
    assert_eq!(run.driver().set_effort(Some("low")), Ok(()));
    run.pass(Duration::ZERO);
    let shown = run.driver().thread();
    assert_eq!(
        (shown.model(), shown.effort()),
        (Some("claude-opus-5-5"), Some("low")),
        "the pills show it"
    );
    assert_eq!(lines(&scratch, "argv").len(), 1, "no prompt, no agent");
    let next = run.send("go on");
    assert_eq!(run.harness.end_of(run.watcher, next).outcome, Outcome::Succeeded);
    let starts = lines(&scratch, "argv");
    assert!(starts[1].contains("--model=claude-opus-5-5"), "{}", starts[1]);
    assert!(starts[1].contains("low"), "{}", starts[1]);
}

#[test]
fn an_agent_that_starts_again_is_trusted_only_where_its_folder_still_is() {
    let scratch = folder("stop-trust");
    let mut launch = deaf_claude(&scratch);
    launch.trusted = true;
    let (mut run, hung) = hang(Run::start(launch));
    run.driver().gate_trust(Box::new(|| Ok(false)));
    run.end_the_agent();
    run.harness.end_of(run.watcher, hung);
    let next = run.send("go on");
    assert_eq!(run.harness.end_of(run.watcher, next).outcome, Outcome::Succeeded);
    let starts = lines(&scratch, "argv");
    assert!(!starts[0].contains("--setting-sources=user"), "{}", starts[0]);
    assert!(starts[1].contains("--setting-sources=user"), "{}", starts[1]);
}

#[test]
fn an_agent_whose_folders_trust_nobody_can_tell_does_not_start_again() {
    let scratch = folder("stop-trust-unknown");
    let (mut run, hung) = hung_claude(&scratch);
    run.driver()
        .gate_trust(Box::new(|| Err(Explained("the trust is unreadable".into()))));
    run.end_the_agent();
    run.harness.end_of(run.watcher, hung);
    run.send("go on");
    run.harness.until(run.watcher, "the session's end", |signals| {
        (signals.iter()).any(|signal| matches!(signal, Signal::Ended { .. }))
    });
    let told = run.harness.signals(run.watcher);
    assert!(
        (told.iter())
            .any(|signal| matches!(signal, Signal::Failed { message, .. } if message == "the trust is unreadable")),
        "{told:?}"
    );
    assert_eq!(lines(&scratch, "argv").len(), 1);
}

#[test]
fn a_message_written_after_the_stop_waits_instead_of_going_down_with_the_hung_turn() {
    let scratch = folder("stop-written");
    let (mut run, hung) = hung_claude(&scratch);
    run.driver().stop_turn();
    assert_eq!(run.driver().steer(Prompt::new("steered").message), Ok(None));
    run.driver().join(Prompt::new("joined")).unwrap();
    assert_eq!(run.driver().queued(), 2);
    run.pass(Duration::from_secs(10));
    assert_eq!(run.warnings(), [UNHEEDED]);
    run.driver().stop_turn();
    assert_eq!(run.harness.end_of(run.watcher, hung).outcome, Outcome::Cancelled);
    let session = run.session;
    run.harness.until_state("both to be answered", |registry| {
        let driver = registry.get(session).unwrap();
        driver.queued() == 0 && driver.turn().is_none() && driver.is_ready()
    });
    assert_eq!((heard(&scratch, "steered"), heard(&scratch, "joined")), (1, 1));
}

#[test]
fn the_notice_goes_once_the_agent_ends_its_turn_after_all() {
    let scratch = folder("stop-late");
    let (mut run, hung) = hung_claude(&scratch);
    run.driver().stop_turn();
    run.pass(Duration::from_secs(10));
    assert_eq!(run.warnings(), [UNHEEDED]);
    assert!(run.driver().ask_to_stop());
    run.harness.end_of(run.watcher, hung);
    let session = run.session;
    run.harness
        .until_state("the notice to go", |registry| warnings(registry, session).is_empty());
    run.driver().stop_turn();
    assert!(!run.driver().is_ended() && run.driver().is_ready(), "nothing was ended");
    assert_eq!(lines(&scratch, "argv").len(), 1);
}

#[test]
fn a_message_the_hung_codex_never_answered_is_unclear_and_what_waited_goes_out() {
    let scratch = folder("stop-codex");
    let log = scratch.join("sent.ndjson");
    let mut env = stand_in_env("codex", &log);
    env.push(("CODEX_TEST_SCENARIO".into(), "deaf".into()));
    let path = AgentPath::Codex {
        program: stand_in(),
        version: None,
        shared: false,
    };
    let mut run = Run::start(Launch::new(path, &*scratch, env, UserChoices::default()));
    let hung = run.begin("slow please");
    let session = run.session;
    run.harness.until_state("the turn to work", |registry| {
        let thread = registry.get(session).unwrap().thread();
        (thread.entries(&Lane::Main).iter()).any(|entry| matches!(entry.kind, EntryKind::AgentMessage(_)))
    });
    let held = run.driver().join(Prompt::new("quick, into it")).unwrap();
    let waiting = run.send("quick, after it");
    run.end_the_agent();
    assert_eq!(run.harness.end_of(run.watcher, hung).outcome, Outcome::Cancelled);
    assert_eq!(run.harness.end_of(run.watcher, waiting).outcome, Outcome::Succeeded);
    assert_eq!(run.driver().delivery(held), Delivery::Refused(UNCLEAR.into()));
    assert!(run.warnings().contains(&UNCLEAR.to_owned()), "{:?}", run.warnings());
    let sent = logged(&log);
    let of = |method: &str| -> Vec<String> {
        (sent.iter())
            .filter(|line| line["method"] == method)
            .map(|line| {
                line["params"]["input"][0]["text"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect()
    };
    assert_eq!(of("turn/steer"), ["quick, into it"]);
    assert_eq!(of("turn/start"), ["slow please", "quick, after it"]);
    assert_eq!(of("thread/resume").len(), 1, "the conversation it had");
}

#[cfg(feature = "own-agent")]
mod own_agent {
    use std::sync::mpsc::{Sender, channel};
    use std::sync::{Arc, Mutex};

    use ide_agent::stub::{Answer, Stub};
    use serde_json::json;

    use super::*;
    use support::{own_answer, own_config};

    /// Diagnostics that hang until the test lets them go.
    struct Hanging(Mutex<Sender<Sender<()>>>);

    impl ide_agent::Diagnostics for Hanging {
        fn diagnostics(&self, _path: Option<&Path>) -> Option<Vec<ide_agent::Diagnostic>> {
            let (release, wait) = channel();
            self.0.lock().unwrap().send(release).unwrap();
            let _ = wait.recv_timeout(support::WAIT);
            Some(Vec::new())
        }
    }

    /// What the stub provider streams for a call of the tool `diagnostics`.
    fn calls_diagnostics() -> String {
        let event = |name: &str, value: serde_json::Value| format!("event: {name}\ndata: {value}\n\n");
        [
            event("message_start", json!({"type": "message_start", "message": {"model": "m", "usage": {"input_tokens": 5, "output_tokens": 1}}})),
            event("content_block_start", json!({"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": "d0", "name": "diagnostics", "input": {}}})),
            event("content_block_stop", json!({"type": "content_block_stop", "index": 0})),
            event("message_delta", json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}, "usage": {"output_tokens": 2}})),
            event("message_stop", json!({"type": "message_stop"})),
        ]
        .concat()
    }

    #[test]
    fn the_own_agent_goes_on_at_once_though_its_hung_turn_still_runs() {
        let scratch = folder("stop-own");
        let project = scratch.join("project");
        std::fs::create_dir_all(&project).unwrap();
        let project = project.canonicalize().unwrap();
        let stub = Stub::script(vec![
            Answer::events(&calls_diagnostics()),
            Answer::events(&own_answer("Back.")),
        ])
        .unwrap();
        let (entered, hanging) = channel();
        let mut config = own_config(&project, &stub.url(), None);
        config.policy.approval = ide_agent::Approval::All;
        config.workspace = (config.workspace).with_diagnostics(Arc::new(Hanging(Mutex::new(entered))));
        let path = AgentPath::Own(Box::new(config));
        let mut run = Run::start(Launch::new(path, &project, Vec::new(), UserChoices::default()));
        let hung = run.begin("check");
        let release = hanging.recv_timeout(support::WAIT).unwrap();
        let waiting = run.send("go on");
        run.end_the_agent();
        assert_eq!(run.harness.end_of(run.watcher, hung).outcome, Outcome::Cancelled);
        assert_eq!(run.harness.end_of(run.watcher, waiting).outcome, Outcome::Succeeded);
        assert_eq!(run.warnings(), [ENDED]);
        release.send(()).unwrap();
        let next = run.asked();
        assert_eq!(next, ["check", "go on"]);
    }
}

/// What the agent was asked about Remote Control, in order.
fn remote_asked(dir: &Scratch) -> Vec<bool> {
    (lines(dir, "heard").iter())
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|frame| frame["request"]["subtype"] == "remote_control")
        .filter_map(|frame| frame["request"]["enabled"].as_bool())
        .collect()
}

#[test]
fn remote_control_the_user_ended_stays_off_when_the_agent_starts_again() {
    let scratch = folder("stop-remote");
    let mut launch = deaf_claude(&scratch);
    let program = scratch.join("claude");
    let body = std::fs::read_to_string(&program).unwrap().replace(
        r#""commands":[]"#,
        r#""remote_control_available":true,"session_url":"https://claude.ai/code/s","commands":[]"#,
    );
    std::fs::write(&program, body).unwrap();
    if let AgentPath::Claude { remote_control, .. } = &mut launch.path {
        *remote_control = Some(true);
    }
    let mut run = Run::start(launch);
    run.harness
        .until_state("Remote Control to be asked for", |_| remote_asked(&scratch) == [true]);
    run.driver().handle().unwrap().set_remote_control(false);
    run.harness
        .until_state("Remote Control to end", |_| remote_asked(&scratch) == [true, false]);

    let (mut run, hung) = hang(run);
    let waiting = run.send("then this");
    run.end_the_agent();
    assert_eq!(run.harness.end_of(run.watcher, hung).outcome, Outcome::Cancelled);
    assert_eq!(run.harness.end_of(run.watcher, waiting).outcome, Outcome::Succeeded);
    assert_eq!(lines(&scratch, "argv").len(), 2, "the agent started again");
    assert_eq!(remote_asked(&scratch), [true, false], "it is not connected again");
}

/// A `claude` whose plan refuses every turn while its configuration folder is not called `second`; it notes that folder
/// and its command line in `starts`.
const LIMITED: &str = r#"#!/bin/sh
here=$(dirname "$0")
account=$(basename "$CLAUDE_CONFIG_DIR")
printf '%s %s\n' "$account" "$*" >> "$here/starts"
while IFS= read -r frame; do
    printf '%s\n' "$frame" >> "$here/heard"
    case "$frame" in
        *'"type":"control_request"'*)
            id=$(printf '%s' "$frame" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
            printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":{"commands":[],"models":[],"account":{},"output_style":"default"}}}\n' "$id"
            ;;
        *'"type":"user"'*)
            printf '{"type":"system","subtype":"init","session_id":"CONVERSATION","cwd":"/","model":"claude-haiku-5-5","permissionMode":"default","tools":[]}\n'
            if [ "$account" = second ]; then
                printf '{"type":"result","subtype":"success","is_error":false,"result":"done","session_id":"CONVERSATION"}\n'
            else
                printf '{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":4102444800,"rateLimitType":"five_hour"}}\n'
                printf '{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["limit reached"],"session_id":"CONVERSATION"}\n'
            fi
            ;;
    esac
done
"#;

#[test]
fn a_session_whose_plan_refused_a_turn_goes_on_with_another_account() {
    let scratch = folder("switch-account");
    let program = ide_core::testing::script(&scratch, "claude", &LIMITED.replace("CONVERSATION", CONVERSATION));
    let env = |account: &str| {
        let config = scratch.join(account).to_string_lossy().into_owned();
        vec![
            ("PATH".to_string(), "/usr/bin:/bin".to_string()),
            ("CLAUDE_CONFIG_DIR".to_string(), config),
        ]
    };
    let launch = Launch::new(
        AgentPath::claude(program),
        &*scratch,
        env("first"),
        UserChoices::default(),
    );
    let mut run = Run::start(launch);
    let refused = run.begin("work");
    let busy = run.driver().go_on_in(env("second"), "switched", Prompt::new("go on"));
    assert_eq!(busy, None, "its turn runs");
    let end = run.harness.end_of(run.watcher, refused);
    assert!(matches!(end.outcome, Outcome::Failed(_)), "{:?}", end.outcome);
    let session = run.session;
    let limit = ide_session::limit::refused_by(run.harness.registry.get(session).unwrap().thread(), &[]);
    assert_eq!(limit.map(|limit| limit.window).as_deref(), Some("five_hour"));
    let next = run
        .driver()
        .go_on_in(env("second"), "switched", Prompt::new("go on"))
        .unwrap();
    assert_eq!(run.harness.end_of(run.watcher, next).outcome, Outcome::Succeeded);
    let starts = lines(&scratch, "starts");
    assert_eq!(starts.len(), 2);
    assert!(
        starts[0].starts_with("first ") && starts[1].starts_with("second "),
        "{starts:?}"
    );
    assert!(starts[1].contains(&format!("--resume={CONVERSATION}")), "{}", starts[1]);
    assert_eq!(run.asked(), ["work", "go on"]);
    let told = run.harness.registry.get(session).unwrap().thread();
    assert!(
        (told.entries(&Lane::Main).iter())
            .any(|entry| matches!(&entry.kind, EntryKind::Notice(Notice::Info { text, .. }) if text == "switched")),
        "the thread says so"
    );
    assert!(!run.ended());
}
