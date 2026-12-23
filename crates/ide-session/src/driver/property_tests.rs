//! Generated orders of prompts, what the agent does with them, its requests, stops, gaps and its end.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use ide_agent_core::{AgentSession, ErrorKind, PermissionAnswer};
use ide_core::testing::ManualClock;
use ide_thread::{
    AgentMessage, Decision, EntryKind, Lane, PermissionOption, PermissionRequest, RequestState, Status, ThreadId,
};
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed, TestCaseResult};

use super::*;
use crate::backend::Backend;
use crate::script::Script;
use crate::{AgentPath, UserChoices, UserRule};

#[derive(Debug, Clone)]
enum Op {
    Prompt,
    Flush,
    /// The agent opened the conversation.
    Ready,
    /// The agent still starts, or no longer starts, the turn before, and refuses prompts as busy.
    Busy(bool),
    Say,
    Ask,
    Reply(bool),
    /// The agent ends its turn.
    End,
    StopTurn,
    ClearQueue,
    Gap,
    Resumed,
    /// The agent's process ends.
    Exit,
    Stop,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        8 => Just(Op::Prompt),
        10 => Just(Op::Flush),
        4 => Just(Op::Ready),
        3 => any::<bool>().prop_map(Op::Busy),
        2 => Just(Op::Say),
        4 => Just(Op::Ask),
        3 => any::<bool>().prop_map(Op::Reply),
        6 => Just(Op::End),
        2 => Just(Op::StopTurn),
        1 => Just(Op::ClearQueue),
        1 => Just(Op::Gap),
        1 => Just(Op::Resumed),
        1 => Just(Op::Exit),
        1 => Just(Op::Stop),
    ]
}

/// What the agent does and was asked for.
struct Acts {
    thread: Thread,
    ready: bool,
    busy: bool,
    running: bool,
    ended: bool,
    /// The texts of the prompts it took, in order.
    taken: Vec<String>,
    /// Whether a prompt came while it worked on another.
    overlapped: bool,
    entries: usize,
}

impl Acts {
    fn put(&mut self, prefix: &str, entry: EntryKind) -> String {
        self.entries += 1;
        let key = format!("{prefix}{}", self.entries);
        self.thread.apply_all(vec![Update::Put {
            lane: Lane::Main,
            key: Some(key.clone()),
            at: SystemTime::now(),
            entry,
        }]);
        key
    }

    fn rest(&mut self) {
        self.running = false;
        let unfinished = self.thread.unfinished(SystemTime::now());
        self.thread.apply_all(unfinished);
    }

    /// The ids of the requests that wait.
    fn waiting(&self) -> Vec<String> {
        let entries = self.thread.entries(&Lane::Main).iter();
        let waiting = entries.filter_map(|entry| match &entry.kind {
            EntryKind::PermissionRequest(asked) if asked.state == RequestState::Pending => {
                Some(asked.request_id.clone())
            }
            _ => None,
        });
        waiting.collect()
    }
}

/// An agent that does what the test says.
#[derive(Clone)]
struct Puppet(Arc<Mutex<Acts>>);

impl AgentSession for Puppet {
    fn thread(&self) -> Arc<Thread> {
        Arc::new(self.0.lock().unwrap().thread.clone())
    }

    fn is_ready(&self) -> bool {
        let acts = self.0.lock().unwrap();
        acts.ready && !acts.ended
    }

    fn is_ended(&self) -> bool {
        self.0.lock().unwrap().ended
    }

    fn submit(&self, message: UserMessage) -> Result<Option<String>, AgentError> {
        let mut acts = self.0.lock().unwrap();
        acts.overlapped |= acts.running;
        if acts.ended {
            return Err(AgentError::new(ErrorKind::Closed, "gone"));
        }
        if acts.busy || acts.running {
            return Err(AgentError::new(ErrorKind::Busy, "busy"));
        }
        acts.running = true;
        acts.taken.push(message.text.clone());
        acts.put("u", EntryKind::UserMessage(message));
        acts.thread.apply_all(vec![Update::Status(Status::Running)]);
        Ok(None)
    }

    fn cancel(&self) {}

    fn stop(&self, _grace: Duration) {}

    fn answer_permission(&self, request: &PermissionRequest, answer: PermissionAnswer) -> Result<(), AgentError> {
        let decision = match answer {
            PermissionAnswer::Allow { .. } => Decision::Allowed {
                always: false,
                edited: false,
            },
            PermissionAnswer::Deny { .. } => Decision::Denied { message: None },
        };
        let mut acts = self.0.lock().unwrap();
        acts.thread.apply_all(vec![
            Update::Resolve {
                key: request.request_id.clone(),
                state: RequestState::Decided(decision),
            },
            Update::Status(Status::Running),
        ]);
        Ok(())
    }
}

/// The driver with its agent, and what its subscriber heard.
struct Model {
    driver: Driver,
    agent: Puppet,
    subscriber: SubscriberId,
    signals: Vec<Signal>,
    prompts: u64,
    /// How many prompts were dropped before they went out.
    dropped: usize,
}

impl Model {
    fn new(folder: &Path) -> Model {
        let launch = Launch::new(
            AgentPath::Scripted(Script::new(Vec::new())),
            folder,
            Vec::new(),
            UserChoices::default(),
        );
        let mut driver = Driver::start(
            SessionId(1),
            launch,
            Box::new(UserRule),
            &Supervisor::new(),
            Arc::new(|_: SessionId| {}),
            Arc::new(ManualClock::default()),
        )
        .unwrap();
        let agent = Puppet(Arc::new(Mutex::new(Acts {
            thread: Thread::new(ThreadId::from("t"), "puppet", folder),
            ready: false,
            busy: false,
            running: false,
            ended: false,
            taken: Vec::new(),
            overlapped: false,
            entries: 0,
        })));
        driver.agent = Agent::new(Backend::new(agent.clone()), driver.inbox.renewed());
        let subscriber = driver.subscribe();
        let _snapshot = driver.take(subscriber);
        Model {
            driver,
            agent,
            subscriber,
            signals: Vec::new(),
            prompts: 0,
            dropped: 0,
        }
    }

    fn acts(&self) -> std::sync::MutexGuard<'_, Acts> {
        self.agent.0.lock().unwrap()
    }

    fn flush(&mut self) -> TestCaseResult {
        self.driver.flush();
        let batch = self.driver.take(self.subscriber);
        self.signals.extend(batch.into_iter().flat_map(|batch| batch.signals));
        self.check_signals()?;
        let acts = self.acts();
        prop_assert!(!acts.overlapped, "a prompt went out beside a turn");
        if self.driver.is_ended() {
            return Ok(());
        }
        prop_assert!(!acts.running || self.driver.turn().is_some());
        if acts.ready && !acts.busy && !acts.running && !acts.ended {
            prop_assert!(self.driver.turn().is_none() && self.driver.queued() == 0);
        }
        for request in acts.waiting() {
            let told = self.signals.iter();
            let told =
                told.filter(|signal| matches!(signal, Signal::Waiting { request: told, .. } if *told == request));
            prop_assert_eq!(told.count(), 1, "{} is told once", request);
        }
        Ok(())
    }

    /// Every turn starts and ends at most once, none beside another, and the prompts go out in their order.
    fn check_signals(&self) -> TestCaseResult {
        let (mut open, mut over, mut delivered) = (None, BTreeSet::new(), Vec::new());
        for signal in &self.signals {
            match signal {
                Signal::TurnStarted(turn) => {
                    prop_assert!(!over.contains(turn), "{:?} runs again", turn);
                    prop_assert_eq!(open.replace(*turn), None, "two turns at once");
                }
                Signal::TurnEnded(end) => {
                    prop_assert!(over.insert(end.turn), "{:?} ends twice", end.turn);
                    if open == Some(end.turn) {
                        open = None;
                    } else {
                        prop_assert!(!delivered.contains(&end.turn));
                    }
                }
                Signal::Delivered { turn, sent, .. } => {
                    prop_assert!(sent.is_ok() && open == Some(*turn));
                    delivered.push(*turn);
                }
                _ => {}
            }
        }
        let texts: Vec<String> = delivered.iter().map(|turn| turn.0.to_string()).collect();
        prop_assert_eq!(&texts, &self.acts().taken);
        prop_assert!(delivered.is_sorted_by(|a, b| a < b), "{:?}", delivered);
        Ok(())
    }

    /// Runs `drops`, which drops every prompt that waits.
    fn dropping(&mut self, drops: impl FnOnce(&mut Driver)) {
        self.dropped += self.driver.queued() + usize::from(self.driver.running.waits());
        drops(&mut self.driver);
    }

    fn run(&mut self, op: &Op) -> TestCaseResult {
        match op {
            Op::Prompt => {
                let text = self.driver.upcoming_turn().0.to_string();
                let sent = self.driver.send(Prompt::new(text));
                prop_assert_eq!(sent.is_ok(), !self.driver.is_ended());
                self.prompts += u64::from(sent.is_ok());
            }
            Op::Flush => self.flush()?,
            Op::Ready => self.acts().ready = true,
            Op::Busy(busy) => self.acts().busy = *busy,
            Op::StopTurn => {
                self.dropped += usize::from(self.driver.running.waits());
                self.driver.stop_turn();
            }
            Op::ClearQueue => self.dropped += self.driver.clear_queue(),
            Op::Gap => self.driver.agent.reports().push(Inbound::Gap),
            Op::Resumed => self.driver.agent.reports().push(Inbound::Resumed),
            Op::Reply(allow) => {
                let waiting = self.acts().waiting();
                if let Some(request) = waiting.first() {
                    prop_assert_eq!(self.driver.answer_permission(request, *allow, None), Ok(()));
                    let again = self.driver.answer_permission(request, *allow, None);
                    prop_assert!(again.is_err(), "answered twice");
                }
            }
            Op::Stop if !self.driver.is_stopping() => self.dropping(Driver::stop),
            Op::Stop => {}
            Op::Say | Op::Ask | Op::End | Op::Exit => self.act(op),
        }
        Ok(())
    }

    /// What the agent does by itself.
    fn act(&self, op: &Op) {
        let mut acts = self.acts();
        match op {
            Op::Exit if !acts.ended => {
                acts.ended = true;
                acts.rest();
                drop(acts);
                let ended = Inbound::Ended { stderr: String::new() };
                self.driver.agent.reports().push(ended);
            }
            Op::Say if acts.running => {
                let said = AgentMessage {
                    markdown: "word".into(),
                    streaming: false,
                };
                acts.put("m", EntryKind::AgentMessage(said));
            }
            Op::Ask if acts.running && acts.waiting().is_empty() => {
                let id = format!("p{}", acts.entries + 1);
                acts.put("p", EntryKind::PermissionRequest(question(id)));
                acts.thread.apply_all(vec![Update::Status(Status::RequiresAction)]);
            }
            Op::End if acts.running => acts.rest(),
            _ => {}
        }
    }

    /// The agent works on whatever is left until nothing is, then the session is stopped.
    fn finish(&mut self) -> TestCaseResult {
        self.run(&Op::Ready)?;
        self.run(&Op::Busy(false))?;
        for _ in 0..=self.prompts {
            self.flush()?;
            self.run(&Op::End)?;
        }
        self.flush()?;
        if !self.driver.is_ended() {
            prop_assert!(self.driver.turn().is_none() && self.driver.queued() == 0);
        }
        self.run(&Op::Stop)?;
        self.flush()?;
        prop_assert!(self.driver.is_ended() && self.driver.turn().is_none());
        prop_assert_eq!(self.driver.queued(), 0);
        let ends = self.signals.iter();
        let ends = ends.filter(|signal| matches!(signal, Signal::TurnEnded(_)));
        prop_assert_eq!(ends.count() as u64, self.prompts, "every turn ends once");
        let taken = self.acts().taken.len() + self.dropped;
        prop_assert_eq!(taken as u64, self.prompts, "a prompt was lost or went out twice");
        Ok(())
    }
}

fn question(request_id: String) -> PermissionRequest {
    PermissionRequest {
        request_id,
        tool_call: None,
        tool_name: "bash".into(),
        title: None,
        description: None,
        reason: None,
        blocked_path: None,
        input: Value::Null,
        options: vec![PermissionOption::AllowOnce, PermissionOption::Deny],
        default_to_no: false,
        state: RequestState::Pending,
        answered_by: None,
    }
}

proptest! {
    #![proptest_config(Config { cases: 64, rng_seed: RngSeed::Fixed(0xd21), ..Config::default() })]
    #[test]
    fn any_order_ends_every_turn_once_and_sends_every_prompt_once(ops in prop::collection::vec(op(), 1..60)) {
        let folder = ide_core::testing::scratch("driver-orders");
        let mut model = Model::new(&folder);
        for op in &ops {
            model.run(op)?;
        }
        model.finish()?;
    }
}
