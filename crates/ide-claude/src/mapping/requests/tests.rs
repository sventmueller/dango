use std::time::SystemTime;

use ide_thread::{Activity, Decision, EntryKind, Lane, PermissionOption, RequestState, Thread, ThreadId};

use super::super::Mapper;
use super::permission_request;
use crate::control::PermissionAsk;
use crate::protocol::parse;

struct Run {
    mapper: Mapper,
    thread: Thread,
}

impl Run {
    fn new() -> Run {
        Run {
            mapper: Mapper::new(),
            thread: Thread::new(ThreadId::from("t"), "claude", "/"),
        }
    }

    fn frame(&mut self, frame: &str) {
        let message = parse(frame).unwrap();
        self.thread.apply_all(self.mapper.map(&message, SystemTime::UNIX_EPOCH));
    }

    fn ask(&mut self, request_id: &str, tool: &str, call: &str) {
        let ask = PermissionAsk {
            tool_name: tool.into(),
            tool_use_id: call.into(),
            input: serde_json::json!({"command": "ls", "questions": [{"question": "Which?", "options": []}]}),
            ..PermissionAsk::default()
        };
        let updates = self
            .mapper
            .permission(request_id, Box::new(ask), SystemTime::UNIX_EPOCH);
        self.thread.apply_all(updates);
    }

    fn decide(&mut self, request_id: &str, decision: Decision) {
        let updates = self.mapper.decided(request_id, decision);
        self.thread.apply_all(updates);
    }

    fn withdraw(&mut self, request_id: &str) {
        let updates = self.mapper.withdrawn(request_id);
        self.thread.apply_all(updates);
    }

    fn state(&self, key: &str) -> RequestState {
        match &self.thread.entry_by_key(key).expect(key).kind {
            EntryKind::Question(q) => q.state.clone(),
            EntryKind::PlanApproval(p) => p.state.clone(),
            EntryKind::PermissionRequest(r) => r.state.clone(),
            other => panic!("{key} is no request: {other:?}"),
        }
    }
}

fn start(parent: &str) -> String {
    let id = parent.replace('"', "");
    format!(
        r#"{{"type":"stream_event","event":{{"type":"message_start","message":{{"id":"m-{id}","type":"message","role":"assistant","content":[]}}}},"parent_tool_use_id":{parent},"session_id":"s","uuid":"u"}}"#
    )
}

fn streamed_tool(parent: &str, id: &str, name: &str) -> String {
    format!(
        r#"{{"type":"stream_event","event":{{"type":"content_block_start","index":0,"content_block":{{"type":"tool_use","id":"{id}","name":"{name}","input":{{}}}}}},"parent_tool_use_id":{parent},"session_id":"s","uuid":"u"}}"#
    )
}

fn assistant(uuid: &str, supersedes: &str, id: &str, name: &str) -> String {
    format!(
        r#"{{"type":"assistant","message":{{"id":"m-{uuid}","type":"message","role":"assistant","content":[{{"type":"tool_use","id":"{id}","name":"{name}","input":{{"description":"d","prompt":"p"}}}}]}},"supersedes":[{supersedes}],"session_id":"s","uuid":"{uuid}"}}"#
    )
}

fn tool_result(id: &str, structured: &str, is_error: bool) -> String {
    format!(
        r#"{{"type":"user","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"{id}","content":"done","is_error":{is_error}}}]}},"tool_use_result":{structured},"session_id":"s","uuid":"r-{id}"}}"#
    )
}

const RESULT: &str = r#"{"type":"result","subtype":"success","is_error":false,"session_id":"s"}"#;
const ABORTED: &str = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"aborted_streaming","session_id":"s"}"#;

#[test]
fn a_question_shown_but_never_asked_is_withdrawn_when_the_main_turn_ends() {
    let mut run = Run::new();
    run.frame(&assistant("a0", "", "toolu_sub", "Agent"));
    run.frame(&start("null"));
    run.frame(&streamed_tool("null", "q-main", "AskUserQuestion"));
    run.frame(&start(r#""toolu_sub""#));
    run.frame(&streamed_tool(r#""toolu_sub""#, "q-sub", "ExitPlanMode"));
    assert_eq!(run.state("q-main"), RequestState::Pending);
    run.frame(RESULT);
    assert_eq!(run.state("q-main"), RequestState::Withdrawn);
    assert_eq!(run.state("q-sub"), RequestState::Pending, "the subagent still works");
    run.frame(&tool_result("toolu_sub", r#"{"status":"completed"}"#, false));
    assert_eq!(run.state("q-sub"), RequestState::Withdrawn, "its subagent ended");
}

#[test]
fn an_interrupt_or_the_end_of_the_process_withdraws_previews_in_every_lane() {
    for end in ["interrupt", "exit"] {
        let mut run = Run::new();
        run.frame(&start(r#""toolu_sub""#));
        run.frame(&streamed_tool(r#""toolu_sub""#, "q-sub", "AskUserQuestion"));
        if end == "interrupt" {
            run.frame(ABORTED);
        } else {
            let updates = run.mapper.ended(SystemTime::UNIX_EPOCH);
            run.thread.apply_all(updates);
        }
        assert_eq!(run.state("q-sub"), RequestState::Withdrawn, "{end}");
    }
}

#[test]
fn a_question_the_cli_asked_stays_answerable_past_the_turn() {
    let mut run = Run::new();
    run.frame(&start("null"));
    run.frame(&streamed_tool("null", "q1", "AskUserQuestion"));
    run.ask("r1", "AskUserQuestion", "q1");
    run.frame(RESULT);
    assert_eq!(run.state("q1"), RequestState::Pending);
    assert_eq!(run.thread.pending_requests().len(), 1);
}

#[test]
fn the_users_answer_stands_against_the_tool_result_and_a_later_cancel() {
    let mut run = Run::new();
    run.frame(&assistant("a1", "", "q1", "AskUserQuestion"));
    run.ask("r1", "AskUserQuestion", "q1");
    let mine = vec![ide_thread::Answer {
        question: "Which?".into(),
        answer: "Mine".into(),
    }];
    run.decide("r1", Decision::Answered(mine.clone()));
    run.frame(&tool_result("q1", r#"{"answers":{"Which?":"Other"}}"#, false));
    run.withdraw("r1");
    assert_eq!(run.state("q1"), RequestState::Decided(Decision::Answered(mine)));
}

#[test]
fn a_question_answered_elsewhere_takes_the_results_answers_and_leaves_the_registry() {
    let mut run = Run::new();
    run.frame(&assistant("a1", "", "q1", "AskUserQuestion"));
    run.ask("r1", "AskUserQuestion", "q1");
    run.frame(&tool_result("q1", r#"{"answers":{"Which?":"There"}}"#, false));
    assert!(run.mapper.asked("r1").is_none());
    run.withdraw("r1");
    let RequestState::Decided(Decision::Answered(answers)) = run.state("q1") else {
        panic!("answered: {:?}", run.state("q1"));
    };
    assert_eq!(answers[0].answer, "There");
}

#[test]
fn a_permission_settled_elsewhere_stops_waiting() {
    for (failed, expected) in [
        (
            false,
            RequestState::Decided(Decision::Allowed {
                always: false,
                edited: false,
            }),
        ),
        (true, RequestState::Withdrawn),
    ] {
        let mut run = Run::new();
        run.frame(&assistant("a1", "", "t1", "Bash"));
        run.ask("r1", "Bash", "t1");
        assert_eq!(run.thread.pending_requests().len(), 1);
        run.frame(&tool_result("t1", "null", failed));
        assert!(run.mapper.asked("r1").is_none());
        assert_eq!(run.state("perm:r1"), expected);
        assert!(run.thread.pending_requests().is_empty());
    }
}

#[test]
fn a_superseded_frame_keeps_its_waiting_requests_and_the_calls_it_shares() {
    let mut run = Run::new();
    run.frame(&assistant("a1", "", "q1", "AskUserQuestion"));
    run.ask("r1", "AskUserQuestion", "q1");
    run.frame(&assistant("a2", "", "t1", "Bash"));
    run.frame(&assistant("a3", r#""a1","a2""#, "t1", "Bash"));
    assert_eq!(run.state("q1"), RequestState::Pending, "a waiting question stays");
    assert!(run.thread.entry_by_key("t1").is_some(), "the call put again stays");
}

#[test]
fn requests_without_a_tool_call_do_not_share_a_key() {
    let mut run = Run::new();
    run.ask("r1", "AskUserQuestion", "");
    run.ask("r2", "AskUserQuestion", "");
    run.ask("r3", "Bash", "");
    assert_eq!(run.thread.pending_requests().len(), 3);
    run.decide("r1", Decision::Answered(Vec::new()));
    assert_eq!(run.thread.pending_requests().len(), 2, "the other question still waits");
    assert!(run.thread.entry_by_key("").is_none());
}

#[test]
fn compacting_ends_with_the_turn_a_failure_or_the_process() {
    let compacting = r#"{"type":"system","subtype":"status","status":"compacting","session_id":"s","uuid":"u"}"#;
    let failed = r#"{"type":"system","subtype":"status","status":"compacting","compact_result":"failed","compact_error":"too long","session_id":"s","uuid":"u"}"#;
    for end in ["result", "failed", "exit"] {
        let mut run = Run::new();
        run.frame(compacting);
        assert_eq!(run.thread.activity(), Some(Activity::Compacting));
        match end {
            "result" => run.frame(RESULT),
            "failed" => run.frame(failed),
            _ => {
                let updates = run.mapper.ended(SystemTime::UNIX_EPOCH);
                run.thread.apply_all(updates);
            }
        }
        assert_eq!(run.thread.activity(), None, "{end}");
    }
}

#[test]
fn the_main_lane_alone_is_withdrawn_at_a_turns_end() {
    let mut run = Run::new();
    run.frame(&start(r#""toolu_bg""#));
    run.frame(&streamed_tool(r#""toolu_bg""#, "p1", "ExitPlanMode"));
    run.frame(RESULT);
    let lane = run
        .thread
        .place(run.thread.entry_by_key("p1").unwrap().id)
        .unwrap()
        .0
        .clone();
    assert_eq!(lane, Lane::Subagent("toolu_bg".into()));
    assert_eq!(run.state("p1"), RequestState::Pending);
}

#[test]
fn a_shell_request_without_a_readable_command_offers_no_rule_and_says_so() {
    let suggestion = serde_json::json!({"type": "addRules", "behavior": "allow", "destination": "session",
        "rules": [{"toolName": "Bash", "ruleContent": "ls:*"}]});
    let asked = |input: serde_json::Value| {
        let ask = PermissionAsk {
            tool_name: "Bash".into(),
            input,
            permission_suggestions: vec![suggestion.clone()],
            decision_reason: Some("why".into()),
            ..PermissionAsk::default()
        };
        assert_eq!(ask.keeps_rules(), ask.unreadable().is_none());
        match permission_request("r1", &ask) {
            EntryKind::PermissionRequest(request) => request,
            other => panic!("{other:?}"),
        }
    };
    let readable = asked(serde_json::json!({"command": "ls"}));
    assert_eq!(readable.options.len(), 3);
    assert_eq!(readable.reason.as_deref(), Some("why"));
    for input in [
        serde_json::json!({}),
        serde_json::json!({"command": 7}),
        serde_json::json!({"command": ""}),
    ] {
        let request = asked(input);
        assert_eq!(request.options, [PermissionOption::AllowOnce, PermissionOption::Deny]);
        assert!(request.default_to_no);
        assert_eq!(
            request.reason,
            Some(ide_agent_core::Unreadable::Command.reason(Some("why")))
        );
    }
}

#[test]
fn an_answer_after_the_turn_leaves_the_thread_at_rest() {
    use ide_thread::Status;

    let allowed = || Decision::Allowed {
        always: false,
        edited: false,
    };
    for asked_before_the_end in [true, false] {
        for answered in [true, false] {
            let mut run = Run::new();
            run.frame(&assistant("a1", "", "t1", "Bash"));
            if asked_before_the_end {
                run.ask("r1", "Bash", "t1");
                run.frame(RESULT);
            } else {
                run.frame(RESULT);
                run.ask("r1", "Bash", "t1");
            }
            assert_eq!(run.thread.pending_requests().len(), 1);
            if answered {
                run.decide("r1", allowed());
            } else {
                run.withdraw("r1");
            }
            assert_eq!(
                run.thread.status(),
                Status::Idle,
                "asked before the end: {asked_before_the_end}, answered: {answered}"
            );
        }
    }
}

#[test]
fn an_answer_during_the_turn_lets_it_go_on() {
    let mut run = Run::new();
    run.frame(&assistant("a1", "", "t1", "Bash"));
    run.ask("r1", "Bash", "t1");
    run.decide(
        "r1",
        Decision::Allowed {
            always: false,
            edited: false,
        },
    );
    assert_eq!(run.thread.status(), ide_thread::Status::Running);
}

#[test]
fn a_request_past_the_turn_that_is_settled_elsewhere_leaves_the_thread_at_rest() {
    use ide_thread::Status;

    let running =
        r#"{"type":"system","subtype":"session_state_changed","state":"running","session_id":"s","uuid":"u"}"#;
    let mut run = Run::new();
    run.frame(&assistant("a1", "", "t1", "Bash"));
    run.frame(RESULT);
    run.ask("r1", "Bash", "t1");
    run.frame(running);
    assert_eq!(run.thread.status(), Status::RequiresAction, "it still waits");
    run.frame(&tool_result("t1", "null", false));
    assert_eq!(run.thread.status(), Status::Idle);
    run.frame(&start("null"));
    assert_eq!(run.thread.status(), Status::Running, "the CLI began a turn of its own");
}
