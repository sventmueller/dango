//! Generated orders of prompts, the agent's answers, its requests, stops, openings and the session's end.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use ide_agent_core::{AgentSession, testing};
use ide_process::Supervisor;
use ide_thread::{EntryKind, Lane, Status};
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed, TestCaseResult};
use serde_json::json;

use super::stub::{says, silent};
use super::*;

#[derive(Debug, Clone)]
enum Op {
    Prompt,
    /// The request of the prompt handed over last is written.
    Out,
    /// The agent ends the turn, or refuses its prompt.
    Answer(bool),
    Says,
    /// The agent asks for a permission in the conversation or in a session nobody knows.
    Ask(bool),
    Reply(usize),
    Stop,
    Open {
        load: bool,
    },
    Opened(bool),
    End,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        5 => Just(Op::Prompt),
        4 => Just(Op::Out),
        4 => any::<bool>().prop_map(Op::Answer),
        2 => Just(Op::Says),
        4 => any::<bool>().prop_map(Op::Ask),
        3 => (0_usize..3).prop_map(Op::Reply),
        2 => Just(Op::Stop),
        2 => any::<bool>().prop_map(|load| Op::Open { load }),
        3 => any::<bool>().prop_map(Op::Opened),
        1 => Just(Op::End),
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Closed,
    Opening,
    Open,
}

/// The session beside what the test knows it must hold.
struct Model {
    session: Session,
    stage: Stage,
    /// The prompt the agent has not answered.
    outstanding: Option<String>,
    /// The prompt whose request is being written.
    unsent: Option<String>,
    /// Whether the user stopped the outstanding prompt before its request was out.
    stopped: bool,
    /// The user's messages the thread shows since it was cleared last.
    shown: usize,
    /// Whether a conversation is being loaded that the agent told nothing of yet.
    replaced: bool,
    /// How often the agent heard an answer to each of its requests.
    heard: Vec<Arc<AtomicUsize>>,
    ended: bool,
}

impl Model {
    fn new(session: Session) -> Model {
        let mut model = Model {
            session,
            stage: Stage::Closed,
            outstanding: None,
            unsent: None,
            stopped: false,
            shown: 0,
            replaced: false,
            heard: Vec::new(),
            ended: false,
        };
        model.open(false);
        model.opened(true);
        model
    }

    fn prompt(&mut self) -> TestCaseResult {
        let shared = &self.session.shared;
        let open = shared.core.state().open_session();
        prop_assert_eq!(open.is_ok(), self.stage == Stage::Open);
        if open.is_err() {
            return Ok(());
        }
        let handed = shared.hand_over(&testing::message("go"));
        let free = !self.ended && self.outstanding.is_none();
        prop_assert_eq!(handed.is_ok(), free, "{:?}", handed);
        if let Ok(key) = handed {
            self.outstanding = Some(key.clone());
            self.unsent = Some(key);
            self.stopped = false;
            self.shown += 1;
        }
        Ok(())
    }

    fn out(&mut self) -> TestCaseResult {
        let Some(key) = self.unsent.take() else {
            return Ok(());
        };
        let stop = self.session.shared.core.state().mapper.prompt_sent(&key);
        let runs = !self.ended && self.outstanding.as_ref() == Some(&key);
        prop_assert_eq!(stop, runs && self.stopped, "the agent hears of a stop once, if at all");
        Ok(())
    }

    fn answer(&mut self, ends: bool) -> TestCaseResult {
        let Some(key) = self.outstanding.take() else {
            return Ok(());
        };
        let result = if ends {
            Ok(serde_json::from_value(json!({"stopReason": "end_turn"})).unwrap())
        } else {
            Err(timed_out("session/prompt"))
        };
        self.session.shared.prompt_answered(&key, &result);
        let expected = if ends { Acceptance::Taken } else { Acceptance::Refused };
        let found = self.session.shared.core.state().prompts.get(&key);
        prop_assert!(found == expected || found == Acceptance::Taken, "{:?}", found);
        Ok(())
    }

    fn ask(&mut self, ours: bool) {
        if ours {
            self.told();
        }
        let session = if ours { "s" } else { "stranger" };
        let request = json!({"sessionId": session, "toolCall": {"toolCallId": "c"},
            "options": [{"optionId": "yes", "name": "Yes", "kind": "allow_once"}]});
        let heard = Arc::new(AtomicUsize::new(0));
        self.heard.push(heard.clone());
        let respond = Box::new(move |_| {
            heard.fetch_add(1, Ordering::SeqCst);
            Ok(())
        });
        let request = serde_json::from_value(request).unwrap();
        self.session.shared.on_permission(request, respond);
    }

    fn reply(&self, n: usize) -> TestCaseResult {
        let mut waiting: Vec<String> = (self.session.shared.core.state().asks.iter())
            .map(|(id, _)| id.to_owned())
            .collect();
        waiting.sort();
        if let Some(request) = waiting.get(n) {
            prop_assert!(self.session.answer(request, Choice::Option(0)).is_ok());
            prop_assert!(self.session.answer(request, Choice::Option(0)).is_err(), "once only");
        }
        Ok(())
    }

    fn stop(&mut self) -> TestCaseResult {
        let later = self.session.shared.stop_turn();
        let waits = self.outstanding.is_some() && self.outstanding == self.unsent;
        self.stopped |= waits;
        prop_assert_eq!(later, waits);
        Ok(())
    }

    fn open(&mut self, load: bool) {
        let id = acp::SessionId::new("s");
        let shared = &self.session.shared;
        if shared.core.change(|state| state.begin_opening(load.then_some(&id))) {
            self.stage = Stage::Opening;
            self.replaced = load;
        }
    }

    /// The agent told of the conversation being loaded, which takes the place of what the thread showed.
    fn told(&mut self) {
        if std::mem::take(&mut self.replaced) {
            self.shown = 0;
        }
    }

    fn opened(&mut self, opens: bool) {
        if self.stage != Stage::Opening {
            return;
        }
        self.session.shared.core.update(|state| {
            if opens {
                state.finish_opening((acp::SessionId::new("s"), None, None))
            } else {
                state.fail_opening()
            }
        });
        if opens {
            self.told();
        }
        self.replaced = false;
        self.stage = if opens { Stage::Open } else { Stage::Closed };
    }

    fn end(&mut self) {
        self.session.shared.core.set_stopping();
        self.session.shared.finish(Ok(()));
        self.ended = true;
    }

    fn run(&mut self, op: &Op) -> TestCaseResult {
        match op {
            Op::Prompt => self.prompt()?,
            Op::Out => self.out()?,
            Op::Answer(ends) => self.answer(*ends)?,
            // The connection is gone with the session, so nothing below comes after its end.
            _ if self.ended => {}
            Op::Says => {
                self.told();
                self.session.shared.on_update(says("s", "word"));
            }
            Op::Ask(ours) => self.ask(*ours),
            Op::Reply(n) => self.reply(*n)?,
            Op::Stop => self.stop()?,
            Op::Open { load } => self.open(*load),
            Op::Opened(opens) => self.opened(*opens),
            Op::End => self.end(),
        }
        self.check()
    }

    fn check(&self) -> TestCaseResult {
        let state = self.session.shared.core.state();
        let rests = self.ended || self.outstanding.is_none();
        prop_assert_eq!(state.mapper.turn.is_idle(), rests, "{:?}", state.mapper.turn);
        prop_assert_eq!(state.asks.len(), state.thread.pending_requests().len());
        let heard: Vec<usize> = self.heard.iter().map(|n| n.load(Ordering::SeqCst)).collect();
        prop_assert!(heard.iter().all(|n| *n <= 1), "{:?}", heard);
        let waiting = heard.iter().filter(|n| **n == 0).count();
        prop_assert_eq!(waiting, state.asks.len(), "every request waits or was answered");
        let users = state.thread.entries(&Lane::Main).iter();
        let users = users.filter(|entry| matches!(entry.kind, EntryKind::UserMessage(_)));
        prop_assert_eq!(users.count(), self.shown);
        if rests && state.asks.is_empty() && self.stage != Stage::Opening {
            prop_assert_eq!(state.thread.status(), Status::Idle);
        }
        if !rests {
            prop_assert_ne!(state.thread.status(), Status::Idle);
            let waits = state.thread.status() == Status::RequiresAction;
            prop_assert!(!waits || !state.asks.is_empty(), "nothing waits for the user");
        }
        Ok(())
    }
}

fn follows(ops: &[Op], session: Session) -> TestCaseResult {
    let mut model = Model::new(session);
    for op in ops {
        model.run(op)?;
    }
    if !model.ended {
        model.run(&Op::End)?;
    }
    let state = model.session.shared.core.state();
    prop_assert!(state.asks.is_empty());
    prop_assert_eq!(state.thread.status(), Status::Idle);
    Ok(())
}

proptest! {
    #![proptest_config(Config { cases: 48, rng_seed: RngSeed::Fixed(0xacb), ..Config::default() })]
    #[test]
    fn any_order_keeps_one_turn_and_a_card_for_every_request(ops in prop::collection::vec(op(), 1..40)) {
        let (session, _supervisor, _dir): (Session, Supervisor, _) = silent("acp-orders");
        let result = follows(&ops, session.clone());
        session.stop(Duration::ZERO);
        result?;
    }
}
