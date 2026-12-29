//! What a scripted session's driver reports, mapped into the factory's terms: the start once the session is ready,
//! the typed end of each turn with its prompt and answer, a question left to the user, and the end of the process.

use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_factory::Asked;
use ide_factory::budget::UsageReport;
use ide_factory::input::RequestKind;
use ide_factory::quota::{QuotaKey, QuotaStatus};
use ide_factory::routing::Agent;
use ide_session::{End, Script, ScriptTurn, Step};
use ide_thread::LimitStatus;

use super::usage::window_seconds;
use super::*;
use crate::session_account::service;
use crate::session_links::Stop;
use crate::state::Folder;

const WAIT: Duration = Duration::from_secs(20);

pub(crate) struct Harness {
    pub(crate) registry: Registry,
    woken: Receiver<SessionId>,
    pub(crate) session: SessionId,
    pub(crate) link: Link,
    mapped: Vec<InputKind>,
    _folder: ide_core::testing::Scratch,
}

impl Harness {
    pub(crate) fn new(turns: Vec<ScriptTurn>) -> Harness {
        let folder = ide_core::testing::scratch("leitstand-sessions");
        let (tx, woken) = channel();
        let tx = Mutex::new(tx);
        let wake: Arc<dyn ide_session::Wake> = Arc::new(move |id: SessionId| {
            let _ = tx.lock().map(|tx| tx.send(id));
        });
        let mut registry = Registry::new(Supervisor::new(), wake);
        let order = ide_session::Order {
            order: "o-1".into(),
            role: ide_session::Role::Builder,
            worktree: folder.to_path_buf(),
            build_dir: None,
            read_roots: Vec::new(),
            allowed_domains: Vec::new(),
            refuse_outside: false,
            frozen: None,
            repository: None,
            mcp_servers: Vec::new(),
        };
        let script = Script {
            turns,
            pace: Duration::ZERO,
        };
        let launch = Launch::ordered(AgentPath::Scripted(script), &*folder, Vec::new(), order);
        let rule = launch.rule();
        let session = registry.start(launch, rule).unwrap();
        let subscriber = registry.get_mut(session).unwrap().subscribe();
        let link = Link {
            root: folder.to_path_buf(),
            order: OrderId("o-1".into()),
            title: "CSV".into(),
            key: SessionKey("k-1".into()),
            role: ide_factory::Role::Builder,
            agent: Agent::Claude,
            start: Some(StartId(1)),
            subscriber,
            prompts: BTreeMap::new(),
            requests: BTreeMap::new(),
            started: false,
            resume: None,
            activity: None,
            usage: None,
            limits: Vec::new(),
            account: None,
            refused: None,
            withheld: Vec::new(),
            schema: None,
            now: Vec::new(),
        };
        Harness {
            registry,
            woken,
            session,
            link,
            mapped: Vec::new(),
            _folder: folder,
        }
    }

    /// Plays the main thread until `done` holds for what was mapped.
    fn until(&mut self, what: &str, done: impl Fn(&[InputKind]) -> bool) {
        let deadline = Instant::now() + WAIT;
        while !done(&self.mapped) {
            assert!(
                Instant::now() < deadline,
                "waited in vain for {what}: {:?}",
                self.mapped
            );
            let Ok(id) = self.woken.recv_timeout(Duration::from_millis(50)) else {
                continue;
            };
            self.registry.flush(id);
            let driver = self.registry.get_mut(id).unwrap();
            let signals = driver.take(self.link.subscriber).map(|b| b.signals).unwrap_or_default();
            let view = View {
                thread: driver.thread(),
                queued: driver.queued(),
                session_id: driver.session_id(),
                now: Stamp::new(1_000, 1_700_000_000_000),
            };
            let mapped = map(&mut self.link, &signals, &view);
            self.mapped.extend(mapped.inputs);
        }
    }

    fn send(&mut self, text: &str, prompt: u64) {
        let driver = self.registry.get_mut(self.session).unwrap();
        let turn = driver.send(Prompt::new(text)).unwrap();
        self.link.prompts.insert(turn, PromptId(prompt));
    }
}

fn session_event(input: &InputKind) -> Option<&SessionEvent> {
    match input {
        InputKind::Session(order, key, event) if order.0 == "o-1" && key.0 == "k-1" => Some(event),
        _ => None,
    }
}

#[test]
fn a_session_starts_its_turn_ends_with_its_prompt_and_answer_and_a_question_waits_for_the_user() {
    let mut harness = Harness::new(vec![
        ScriptTurn::new(vec![Step::Say("Exported.".into())], End::Succeed),
        ScriptTurn::new(vec![Step::Question("Which separator?".into())], End::Succeed),
    ]);
    harness.until("the start", |mapped| {
        mapped
            .iter()
            .any(|i| matches!(i, InputKind::SessionStarted { session, .. } if session.0 == "k-1"))
    });
    harness.send("Build it", 1);
    harness.until("the end of the turn", |mapped| {
        mapped
            .iter()
            .filter_map(session_event)
            .any(|e| matches!(e, SessionEvent::TurnEnded { .. }))
    });
    let ended = harness.mapped.iter().filter_map(session_event).find_map(|e| match e {
        SessionEvent::TurnEnded {
            prompt,
            outcome,
            answer,
        } => Some((*prompt, outcome.clone(), answer.clone())),
        _ => None,
    });
    assert_eq!(
        ended,
        Some((Some(PromptId(1)), TurnOutcome::Succeeded, Some("Exported.".into())))
    );
    assert!(
        harness
            .mapped
            .iter()
            .filter_map(session_event)
            .any(|e| matches!(e, SessionEvent::Activity { .. })),
        "the activity reaches the stall rule: {:?}",
        harness.mapped
    );
    harness.send("Go on", 2);
    harness.until("the question with its text", |mapped| {
        mapped.iter().filter_map(session_event).any(|e| {
            matches!(
                e,
                SessionEvent::Request {
                    kind: RequestKind::Question,
                    asked: Asked { text, tool: None },
                    ..
                } if text == "Which separator?"
            )
        })
    });
}

#[test]
fn a_session_given_its_id_at_launch_can_be_resumed_from_its_start() {
    let mut harness = Harness::new(Vec::new());
    harness.link.resume = Some(ResumeId::new("7f1c2a7e-0b4d-4c1e-9a55-3f6d2b8e9c10"));
    harness.until("the start", |mapped| {
        mapped.iter().any(|i| matches!(i, InputKind::SessionStarted { .. }))
    });
    let resume = harness.mapped.iter().find_map(|i| match i {
        InputKind::SessionStarted { resume, .. } => resume.clone(),
        _ => None,
    });
    assert_eq!(resume, Some(ResumeId::new("7f1c2a7e-0b4d-4c1e-9a55-3f6d2b8e9c10")));
}

#[test]
fn a_crash_after_the_start_is_the_end_of_the_session() {
    let mut harness = Harness::new(vec![ScriptTurn::new(Vec::new(), End::Crash("gone".into()))]);
    harness.until("the start", |mapped| {
        mapped.iter().any(|i| matches!(i, InputKind::SessionStarted { .. }))
    });
    harness.send("Build it", 1);
    harness.until("the end", |mapped| {
        mapped
            .iter()
            .filter_map(session_event)
            .any(|e| matches!(e, SessionEvent::Exited))
    });
    let outcome = harness.mapped.iter().filter_map(session_event).find_map(|e| match e {
        SessionEvent::TurnEnded { outcome, .. } => Some(outcome.clone()),
        _ => None,
    });
    assert!(matches!(
        outcome,
        Some(TurnOutcome::ConnectionLost | TurnOutcome::Failed(_))
    ));
}

#[test]
fn a_launch_error_is_a_readiness_routing_records() {
    assert_eq!(
        readiness_of(&LaunchError::NotFound("/x".into())),
        Readiness::NotInstalled
    );
    assert!(matches!(
        readiness_of(&LaunchError::NoRole {
            path: ide_session::PathKind::OpenCode
        }),
        Readiness::StartFailed(_)
    ));
    assert_eq!(window_seconds("five_hour"), 5 * 60 * 60);
    assert_eq!(window_seconds("seven_day_opus"), 7 * 24 * 60 * 60);
    assert_eq!(service(&Agent::Claude, true), "claude-subscription");
}

/// The log of the order "o-1", whose last entry asks for a session of its builder; it is paused, as reading the log
/// back would otherwise pause it and end the wait.
fn starting_log() -> String {
    let created = serde_json::json!({
        "event": "created", "title": "CSV", "goal": "CSV", "criteria": [],
        "options": {
            "risk": ide_factory::options::RiskChoice::default(), "scope": [], "budget": null, "casting": {},
            "skip_spec_approval": false,
        },
        "base": {"branch": "main", "commit": "c0"}, "stage": "one",
    });
    let starting = serde_json::json!({
        "event": "phase", "phase": {"phase": "starting", "role": "builder", "index": 1},
    });
    let paused = serde_json::json!({
        "event": "condition", "condition": {"condition": "paused", "why": {"reason": "quota"}},
    });
    let entered = serde_json::json!({"event": "entered", "station": "build"});
    [created, entered, paused, starting]
        .into_iter()
        .zip(0u64..)
        .map(|(event, seq)| {
            let at = serde_json::json!({"mono": seq, "wall": seq});
            let entry = serde_json::json!({"v": 1, "order": "o-1", "seq": seq, "at": at, "event": event});
            format!("{entry}\n")
        })
        .collect()
}

#[test]
fn a_session_is_awaited_only_for_the_start_its_order_waits_for_and_while_the_app_does_not_quit() {
    let leitstand = Leitstand::default();
    let (root, order) = (Path::new("/w"), OrderId("o-1".into()));
    let restored = ide_factory::Factory::restore(
        ide_factory::Stage::One,
        Default::default(),
        &[starting_log()],
        Stamp::new(2, 2),
    );
    let folder = Folder {
        factory: restored.factory,
        ..Folder::empty("/p".into())
    };
    leitstand.folders.borrow_mut().insert(root.into(), folder);
    assert!(leitstand.waits_for(root, &order, StartId(3)));
    assert!(!leitstand.waits_for(root, &order, StartId(2)), "an earlier start");
    assert!(
        !leitstand.waits_for(root, &OrderId("o-2".into()), StartId(3)),
        "no such order"
    );
    assert!(!leitstand.waits_for(Path::new("/other"), &order, StartId(3)));
    leitstand.shared.borrow_mut().quitting = true;
    assert!(!leitstand.waits_for(root, &order, StartId(3)), "quitting");
}

#[test]
fn a_waiting_permission_names_its_tool_and_command_and_a_question_its_text() {
    use ide_thread::{PermissionOption, PermissionRequest, RequestState, ThreadId, Update};
    let mut thread = Thread::new(ThreadId::from("t"), "claude", "/work");
    let permission = PermissionRequest {
        request_id: "p".into(),
        tool_call: None,
        tool_name: "Bash".into(),
        title: None,
        description: None,
        reason: None,
        blocked_path: None,
        input: serde_json::json!({"command": "curl https://example.com", "timeout": 5}),
        options: vec![PermissionOption::AllowOnce, PermissionOption::Deny],
        default_to_no: false,
        state: RequestState::Pending,
        answered_by: None,
    };
    thread.apply(Update::Put {
        lane: Lane::Main,
        key: Some("p".into()),
        at: std::time::SystemTime::now(),
        entry: EntryKind::PermissionRequest(permission),
    });
    assert_eq!(
        asked(&thread, "p"),
        Asked {
            text: "curl https://example.com".into(),
            tool: Some("Bash".into()),
        }
    );
    assert_eq!(asked(&thread, "gone"), Asked::default());
    let input = serde_json::json!({"value": 1});
    assert_eq!(
        permission_subject(&input),
        serde_json::to_string_pretty(&input).unwrap()
    );
}

/// A link to a session no registry holds, for the mapping alone.
fn bare_link(agent: Agent) -> Link {
    Link {
        root: "/w".into(),
        order: OrderId("o-1".into()),
        title: "CSV".into(),
        key: SessionKey("k-1".into()),
        role: ide_factory::Role::Builder,
        start: Some(StartId(1)),
        agent,
        subscriber: serde_json::from_value(serde_json::json!(1)).unwrap(),
        prompts: BTreeMap::new(),
        requests: BTreeMap::new(),
        started: false,
        resume: Some(ResumeId::new("kept")),
        activity: None,
        usage: None,
        limits: Vec::new(),
        account: None,
        refused: None,
        withheld: Vec::new(),
        schema: None,
        now: Vec::new(),
    }
}

#[test]
fn a_session_that_waits_for_its_next_prompt_counts_as_open() {
    let mut sessions = crate::session_links::Sessions::default();
    let ids = [1, 2].map(|id| serde_json::from_value(serde_json::json!(id)).unwrap());
    for (id, agent) in ids.into_iter().zip([Agent::Codex, Agent::Claude]) {
        sessions.links.insert(id, bare_link(agent));
    }
    assert!(sessions.working().is_empty());
    assert_eq!(sessions.open_with(&Agent::Codex).count(), 1);
}

fn bare_thread() -> Thread {
    Thread::new(ide_thread::ThreadId::from("t"), "claude", "/w")
}

fn view_of<'a>(thread: &'a Thread, queued: usize, session_id: Option<&'a str>) -> View<'a> {
    View {
        thread,
        queued,
        session_id,
        now: Stamp::new(1_000, 1_700_000_000_000),
    }
}

fn events(mapped: &Mapped) -> Vec<&SessionEvent> {
    mapped.inputs.iter().filter_map(session_event).collect()
}

fn put_question(thread: &mut Thread, request: &str, question: &str) {
    use ide_thread::{Question, QuestionItem, RequestState, Update};
    thread.apply(Update::Put {
        lane: Lane::Main,
        key: Some(request.into()),
        at: std::time::SystemTime::now(),
        entry: EntryKind::Question(Question {
            request_id: Some(request.into()),
            tool_call: "tc".into(),
            items: vec![QuestionItem {
                header: None,
                question: question.into(),
                options: Vec::new(),
                multi_select: false,
            }],
            state: RequestState::Pending,
            answered_by: None,
        }),
    });
}

#[test]
fn a_session_that_fails_before_its_start_ends_with_the_reason_in_the_users_words() {
    let thread = bare_thread();
    let failed = Signal::Failed {
        message: "  no sign-in ".into(),
        kind: ide_session::FailureKind::NotFound,
    };
    let mut link = bare_link(Agent::Claude);
    let mapped = map(&mut link, &[Signal::Resynced, failed], &view_of(&thread, 0, None));
    assert!(mapped.ended);
    assert_eq!(
        mapped.inputs,
        [InputKind::SessionFailed {
            order: OrderId("o-1".into()),
            start: StartId(1),
            readiness: Readiness::StartFailed(tf("Die Sitzung ist nicht gestartet: {}", &["no sign-in"])),
        }],
        "the gap before the start never reaches the factory"
    );
    let mut link = bare_link(Agent::Claude);
    let ended = map(
        &mut link,
        &[Signal::Ended { stderr: " ".into() }],
        &view_of(&thread, 0, None),
    );
    assert!(matches!(
        &ended.inputs[..],
        [InputKind::SessionFailed { readiness: Readiness::StartFailed(why), .. }]
            if *why == t("Die Sitzung hat sich vor dem Start beendet.")
    ));
}

#[test]
fn a_started_session_reports_its_activity_requests_gaps_and_end_in_order() {
    let mut thread = bare_thread();
    put_question(&mut thread, "q-1", "Which separator?");
    thread.apply(ide_thread::Update::Status(Status::Running));
    let mut link = bare_link(Agent::Codex);
    let signals = [
        Signal::Ready,
        Signal::Waiting {
            request: "q-1".into(),
            kind: ide_session::RequestKind::Question,
        },
        Signal::Waiting {
            request: "p-1".into(),
            kind: ide_session::RequestKind::Permission,
        },
        Signal::Waiting {
            request: "plan-1".into(),
            kind: ide_session::RequestKind::Plan,
        },
        Signal::Resynced,
        Signal::NeedsPause("lagging".into()),
        Signal::Capabilities,
        Signal::Ended { stderr: String::new() },
    ];
    let mapped = map(&mut link, &signals, &view_of(&thread, 2, Some("sid")));
    assert!(mapped.ended && link.started);
    assert!(matches!(
        &mapped.inputs[0],
        InputKind::SessionStarted { resume: Some(resume), .. } if resume.as_str() == "sid"
    ));
    // Usage reports come with the batch and are not this test's subject.
    let events: Vec<_> = events(&mapped)
        .into_iter()
        .filter(|event| !matches!(event, SessionEvent::Usage { .. }))
        .collect();
    assert_eq!(
        events[0],
        &SessionEvent::Activity {
            running: true,
            tool_since: None,
            subagents: 0,
            background: 0,
            queued: 2,
        }
    );
    assert_eq!(
        events[1],
        &SessionEvent::Request {
            request: RequestId("q-1".into()),
            kind: RequestKind::Question,
            asked: Asked {
                text: "Which separator?".into(),
                tool: None,
            },
        }
    );
    assert!(matches!(
        events[2],
        SessionEvent::Request { kind: RequestKind::OutsideBounds, asked, .. } if *asked == Asked::default()
    ));
    assert!(matches!(
        events[3],
        SessionEvent::Request {
            kind: RequestKind::Plan,
            ..
        }
    ));
    assert_eq!(
        &events[4..],
        [
            &SessionEvent::Gap { reconciled: true },
            &SessionEvent::Gap { reconciled: false },
            &SessionEvent::Exited,
        ]
    );
    assert_eq!(link.requests.len(), 3);
    assert_eq!(questions(&thread, "q-1"), ["Which separator?"]);
    assert!(questions(&thread, "p-1").is_empty());
}

#[test]
fn a_session_started_without_an_id_of_its_own_resumes_the_one_it_was_given() {
    let thread = bare_thread();
    let mut link = bare_link(Agent::Claude);
    let mapped = map(&mut link, &[Signal::Ready, Signal::Ready], &view_of(&thread, 0, None));
    let starts: Vec<_> = mapped
        .inputs
        .iter()
        .filter_map(|input| match input {
            InputKind::SessionStarted { resume, .. } => Some(resume.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        starts,
        [Some(ResumeId::new("kept"))],
        "a second ready is no second start"
    );
    let again = map(&mut link, &[], &view_of(&thread, 0, None));
    assert!(events(&again).is_empty(), "an unchanged activity is not reported again");
}

#[test]
fn usage_and_quota_windows_reach_the_factory_once_each_time_they_change() {
    use ide_thread::{RateLimit, Update, UsagePatch};
    let mut thread = bare_thread();
    let mut link = bare_link(Agent::Claude);
    link.started = true;
    thread.apply(Update::Usage(UsagePatch {
        input_tokens: Some(10),
        output_tokens: Some(5),
        cost_usd: Some(0.5),
        ..UsagePatch::default()
    }));
    thread.apply(Update::RateLimit(RateLimit {
        window: "five_hour".into(),
        status: LimitStatus::Warning,
        utilization: Some(0.3),
        resets_at: Some(std::time::UNIX_EPOCH + Duration::from_secs(1_000)),
    }));
    let mapped = map(&mut link, &[], &view_of(&thread, 0, None));
    let report = UsageReport {
        dollars: Some(0.5),
        tokens: Some(15),
        tokens_reliable: true,
    };
    assert!(events(&mapped).contains(&&SessionEvent::Usage { report }));
    assert_eq!(
        mapped.quotas,
        [QuotaObservation {
            key: QuotaKey {
                account: "claude".into(),
                service: "claude-api".into(),
                window: "five_hour".into(),
            },
            utilization: Some(0.3),
            status: QuotaStatus::Warning,
            window_seconds: 5 * 60 * 60,
            resets_at: Some(1_000_000),
            observed_at: 1_700_000_000_000,
        }]
    );
    let again = map(&mut link, &[], &view_of(&thread, 0, None));
    assert!(again.quotas.is_empty() && events(&again).is_empty());

    thread.apply(Update::Usage(UsagePatch {
        subscription: Some(true),
        ..UsagePatch::default()
    }));
    let mut other = bare_link(Agent::Acp("gemini".into()));
    other.started = true;
    let subscribed = map(&mut other, &[], &view_of(&thread, 0, None));
    let unpaid = UsageReport {
        dollars: None,
        tokens: Some(15),
        tokens_reliable: false,
    };
    assert!(events(&subscribed).contains(&&SessionEvent::Usage { report: unpaid }));
    assert_eq!(subscribed.quotas[0].key.service, "gemini-subscription");
}

#[test]
fn the_last_agent_message_is_the_answer_of_a_turn() {
    use ide_thread::{AgentMessage, Update};
    let mut thread = bare_thread();
    assert_eq!(last_answer(&thread), None);
    thread.apply(Update::Put {
        lane: Lane::Main,
        key: Some("m".into()),
        at: std::time::SystemTime::now(),
        entry: EntryKind::AgentMessage(AgentMessage {
            markdown: "Done.".into(),
            streaming: false,
        }),
    });
    assert_eq!(last_answer(&thread).as_deref(), Some("Done."));
    let mut link = bare_link(Agent::Claude);
    link.started = true;
    let end: ide_session::TurnEnd =
        serde_json::from_value(serde_json::json!({"turn": 3, "outcome": "cancelled", "running_work": 0})).unwrap();
    link.prompts.insert(end.turn, PromptId(9));
    let mapped = map(&mut link, &[Signal::TurnEnded(end)], &view_of(&thread, 0, None));
    assert!(events(&mapped).contains(&&SessionEvent::TurnEnded {
        prompt: Some(PromptId(9)),
        outcome: TurnOutcome::Cancelled,
        answer: Some("Done.".into()),
    }));
    assert!(link.prompts.is_empty());
}

#[test]
fn a_turn_without_an_answer_has_none_of_the_turn_before() {
    use ide_thread::{AgentMessage, Update, UserMessage};
    let mut thread = bare_thread();
    let mut put = |key: &str, entry| {
        thread.apply(Update::Put {
            lane: Lane::Main,
            key: Some(key.into()),
            at: std::time::SystemTime::UNIX_EPOCH,
            entry,
        });
        last_answer(&thread)
    };
    let said = |text: &str| {
        EntryKind::AgentMessage(AgentMessage {
            markdown: text.into(),
            streaming: false,
        })
    };
    put("u1", EntryKind::UserMessage(UserMessage::default()));
    assert_eq!(put("m1", said("A plan.")).as_deref(), Some("A plan."));
    assert_eq!(put("u2", EntryKind::UserMessage(UserMessage::default())), None);
    assert_eq!(put("m2", said("Another.")).as_deref(), Some("Another."));
}

#[test]
fn every_launch_error_outcome_role_and_window_has_its_factory_term() {
    let kind = ide_session::PathKind::Codex;
    assert!(matches!(
        readiness_of(&LaunchError::Unsupported {
            path: kind,
            missing: "bounds".into()
        }),
        Readiness::StartFailed(why) if why == t("Dieser Agent kann die Grenzen des Auftrags nicht einhalten.")
    ));
    assert!(matches!(
        readiness_of(&LaunchError::Folder {
            folder: "/a".into(),
            worktree: "/b".into()
        }),
        Readiness::StartFailed(why) if why == t("Die Sitzung eines Auftrags arbeitet nur in seinem Worktree.")
    ));
    assert_eq!(
        readiness_of(&LaunchError::Start("spawn".into())),
        Readiness::StartFailed(tf("Die Sitzung ist nicht gestartet: {}", &["spawn"]))
    );
    assert_eq!(
        readiness_of(&LaunchError::Untrusted("not trusted".into())),
        Readiness::StartFailed("not trusted".into())
    );
    assert_eq!(outcome_of(&Outcome::Succeeded), TurnOutcome::Succeeded);
    assert_eq!(
        outcome_of(&Outcome::Failed("x".into())),
        TurnOutcome::Failed("x".into())
    );
    assert_eq!(outcome_of(&Outcome::Cancelled), TurnOutcome::Cancelled);
    assert_eq!(outcome_of(&Outcome::ConnectionLost), TurnOutcome::ConnectionLost);
    use ide_factory::Role;
    assert_eq!(role_of(Role::Planner), ide_session::Role::Planner);
    assert_eq!(role_of(Role::Builder), ide_session::Role::Builder);
    assert_eq!(role_of(Role::Reviewer), ide_session::Role::Reviewer);
    assert_eq!(role_of(Role::Scout), ide_session::Role::Scout);
    assert_eq!(window_seconds("5h"), 5 * 60 * 60);
    assert_eq!(window_seconds("weekly"), 7 * 24 * 60 * 60);
    assert_eq!(window_seconds("one_hour"), 60 * 60);
    assert_eq!(window_seconds("daily"), 24 * 60 * 60);
    assert_eq!(service(&Agent::Own, false), "own-api");
    assert_eq!(permission_subject(&serde_json::json!({"file_path": "/a.rs"})), "/a.rs");
    assert_eq!(
        permission_subject(&serde_json::json!({"url": "https://x"})),
        "https://x"
    );
}

#[test]
fn a_permission_with_a_title_names_it_instead_of_the_tool() {
    use ide_thread::{PermissionOption, PermissionRequest, RequestState, ThreadId, Update};
    let mut thread = Thread::new(ThreadId::from("t"), "claude", "/work");
    thread.apply(Update::Put {
        lane: Lane::Main,
        key: Some("p".into()),
        at: std::time::SystemTime::now(),
        entry: EntryKind::PermissionRequest(PermissionRequest {
            request_id: "p".into(),
            tool_call: None,
            tool_name: "Edit".into(),
            title: Some("Edit a.rs".into()),
            description: None,
            reason: None,
            blocked_path: None,
            input: serde_json::json!({"path": "a.rs"}),
            options: vec![PermissionOption::AllowOnce],
            default_to_no: false,
            state: RequestState::Pending,
            answered_by: None,
        }),
    });
    assert_eq!(
        asked(&thread, "p"),
        Asked {
            text: "a.rs".into(),
            tool: Some("Edit a.rs".into()),
        }
    );
}

#[test]
fn without_a_registry_nothing_works_and_nothing_is_answered_or_stopped() {
    let leitstand = Leitstand::default();
    let key = SessionKey("k-1".into());
    for stop in [Stop::Turn, Stop::Background, Stop::Session] {
        leitstand.sessions.borrow_mut().stop_session(&key, stop);
    }
    let answer = ide_factory::effect::Answer::Text("yes".into());
    assert_eq!(
        leitstand
            .sessions
            .borrow_mut()
            .answer(&key, &RequestId("q".into()), &answer),
        Some(SessionEvent::Exited),
        "the order hears that nobody takes the answer"
    );
    assert!(!leitstand.sessions.borrow_mut().decide(&key, "p", true));
    leitstand.end_unwanted_starts(Path::new("/w"));
    let mut sessions = leitstand.sessions.borrow_mut();
    assert!(sessions.working().is_empty());
    assert!(!sessions.works_in(Path::new("/w")));
    assert!(sessions.driver(&key).is_none());
    sessions.stop_all();
}

#[test]
fn a_question_whose_answer_was_lost_is_asked_again_while_it_waits() {
    let mut thread = bare_thread();
    put_question(&mut thread, "q-1", "Which separator?");
    let question = RequestId("q-1".into());
    assert_eq!(
        unanswered(&thread, &question, ide_session::RequestKind::Question),
        Some(SessionEvent::Request {
            request: question.clone(),
            kind: RequestKind::Question,
            asked: Asked {
                text: "Which separator?".into(),
                tool: None,
            },
        })
    );
    assert_eq!(
        unanswered(&thread, &question, ide_session::RequestKind::Plan),
        None,
        "the factory would refuse a plan again and again"
    );
    let gone = RequestId("q-2".into());
    assert_eq!(unanswered(&thread, &gone, ide_session::RequestKind::Question), None);
}

#[test]
fn an_answer_that_does_not_reach_the_agent_leaves_its_reason_in_the_log() {
    let (tell, told) = std::sync::mpsc::channel();
    ide_core::diag::install(Box::new(move |what, detail| {
        eprintln!("{what}: {detail}");
        let _ = tell.send(detail.to_string());
    }));
    assert!(reached::<String>(&Ok(())));
    assert!(!reached(&Err("the session is gone")));
    assert!(told.try_iter().any(|detail| detail.starts_with("the session is gone")));
}
