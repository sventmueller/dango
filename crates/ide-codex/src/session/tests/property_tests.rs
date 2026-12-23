//! Generated orders of prompts, Codex's answers and notifications, its requests, stops and the server's end.

use std::collections::HashMap;

use ide_thread::{EntryKind, Lane};
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed, TestCaseResult};

use super::*;

#[derive(Debug, Clone)]
enum Op {
    Prompt,
    /// Codex answers `turn/start` with the turn, which its notifications may have named before.
    Answer,
    Refuse,
    Begin,
    Complete,
    /// Codex answers the oldest `turn/steer`: it takes the message where the turn still runs and `true` says so.
    Steered(bool),
    Ask,
    Resolved(usize),
    Reply(usize),
    Stop,
    End,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        6 => Just(Op::Prompt),
        4 => Just(Op::Answer),
        1 => Just(Op::Refuse),
        4 => Just(Op::Begin),
        3 => Just(Op::Complete),
        4 => any::<bool>().prop_map(Op::Steered),
        3 => Just(Op::Ask),
        1 => (0_usize..3).prop_map(Op::Resolved),
        2 => (0_usize..3).prop_map(Op::Reply),
        2 => Just(Op::Stop),
        1 => Just(Op::End),
    ]
}

/// A turn of the server and the request that asked for it.
struct Job {
    request: i64,
    turn: String,
    answered: bool,
    begun: bool,
    ended: bool,
}

struct Steer {
    request: i64,
    key: String,
    turn: String,
}

/// The session beside the server it talks to.
struct Model {
    h: Harness,
    jobs: Vec<Job>,
    steers: Vec<Steer>,
    turns: usize,
    /// The messages the session took from the user.
    prompts: usize,
    /// How often the server got each message to work on, or refused to start a turn with it.
    settled: HashMap<String, usize>,
    /// The server's requests, by its ids, with how often it heard an answer.
    asked: HashMap<i64, usize>,
    ended: bool,
}

impl Model {
    fn live(&self) -> Option<&Job> {
        self.jobs.iter().find(|job| !job.ended)
    }

    fn working(&self) -> Option<String> {
        self.live().filter(|job| job.begun).map(|job| job.turn.clone())
    }

    /// Takes in what the session wrote.
    fn hear(&mut self) -> TestCaseResult {
        for message in self.h.written() {
            let id = message["id"].as_i64().expect("an id");
            let params = &message["params"];
            let key = params["clientUserMessageId"].as_str().unwrap_or_default();
            match message["method"].as_str() {
                Some(method::TURN_START) => {
                    prop_assert!(self.live().is_none(), "a second turn beside one that is not over");
                    self.turns += 1;
                    self.jobs.push(Job {
                        request: id,
                        turn: format!("u{}", self.turns),
                        answered: false,
                        begun: false,
                        ended: false,
                    });
                    *self.settled.entry(key.to_owned()).or_default() += 1;
                }
                Some(method::TURN_STEER) => self.steers.push(Steer {
                    request: id,
                    key: key.to_owned(),
                    turn: params["expectedTurnId"].as_str().unwrap_or_default().to_owned(),
                }),
                Some(method::TURN_INTERRUPT) => {
                    let stopped = params["turnId"].as_str();
                    prop_assert_eq!(stopped, self.live().map(|job| job.turn.as_str()));
                }
                Some(other) => prop_assert!(false, "an unexpected {}", other),
                None => *self.asked.entry(id).or_default() += 1,
            }
        }
        Ok(())
    }

    fn prompt(&mut self) {
        let ready = self.h.session().join(testing::message("go")).is_ok();
        self.prompts += usize::from(ready);
    }

    fn answer(&mut self) {
        let open = self.jobs.iter_mut().find(|job| !job.answered);
        if let Some(job) = open {
            job.answered = true;
            let (request, turn) = (job.request, job.turn.clone());
            self.h.shared.answered(request, Ok(json!({"turn": {"id": turn}})));
        }
    }

    fn refuse(&mut self) {
        let open = self.jobs.iter().position(|job| !job.answered && !job.begun);
        if let Some(at) = open {
            let job = self.jobs.remove(at);
            self.h.shared.answered(job.request, Err(refusal(-32603)));
        }
    }

    fn turn_event(&mut self, ends: bool) {
        let Some(job) = self.jobs.iter_mut().find(|job| !job.ended && job.begun == ends) else {
            return;
        };
        let (kind, status) = if ends {
            job.ended = true;
            ("turn/completed", "completed")
        } else {
            job.begun = true;
            ("turn/started", "inProgress")
        };
        let turn = json!({"id": job.turn, "status": status});
        self.h.note(kind, json!({"threadId": "main", "turn": turn}));
    }

    fn steered(&mut self, takes: bool) {
        if self.steers.is_empty() {
            return;
        }
        let steer = self.steers.remove(0);
        let result = if takes && self.working().as_ref() == Some(&steer.turn) {
            *self.settled.entry(steer.key).or_default() += 1;
            Ok(json!({"turnId": steer.turn}))
        } else {
            Err(refusal(RpcError::INVALID_REQUEST))
        };
        self.h.shared.answered(steer.request, result);
    }

    fn ask(&mut self) {
        if self.working().is_some() {
            let id = 1000 + i64::try_from(self.asked.len()).unwrap();
            self.asked.insert(id, 0);
            self.h.ask(id, "main");
        }
    }

    /// The `n`th of the requests that wait, by the session's id and the server's.
    fn waiting(&self, n: usize) -> Option<(String, i64)> {
        let state = self.h.shared.core.state();
        let mut waiting: Vec<(String, i64)> = (state.asks.iter())
            .filter_map(|(id, ask)| match ask.id {
                Id::Number(theirs) => Some((id.to_owned(), theirs)),
                _ => None,
            })
            .collect();
        waiting.sort();
        waiting.into_iter().nth(n)
    }

    fn reply(&self, n: usize) -> TestCaseResult {
        if let Some((request, _)) = self.waiting(n) {
            let session = self.h.session();
            prop_assert!(session.answer(&request, Choice::Option(0)).is_ok());
            prop_assert!(session.answer(&request, Choice::Option(0)).is_err(), "once only");
        }
        Ok(())
    }

    fn end(&mut self) {
        self.h.shared.core.set_stopping();
        self.h.shared.finish();
        self.ended = true;
    }

    fn run(&mut self, op: &Op) -> TestCaseResult {
        match op {
            Op::Prompt => self.prompt(),
            _ if self.ended => {}
            Op::Answer => self.answer(),
            Op::Refuse => self.refuse(),
            Op::Begin => self.turn_event(false),
            Op::Complete => self.turn_event(true),
            Op::Steered(takes) => self.steered(*takes),
            Op::Ask => self.ask(),
            Op::Resolved(n) => {
                if let Some((_, id)) = self.waiting(*n) {
                    let resolved = json!({"threadId": "main", "requestId": id});
                    self.h.note("serverRequest/resolved", resolved);
                }
            }
            Op::Reply(n) => self.reply(*n)?,
            Op::Stop => self.h.session().cancel(),
            Op::End => self.end(),
        }
        self.hear()?;
        self.check()
    }

    fn check(&self) -> TestCaseResult {
        prop_assert!(self.settled.values().all(|n| *n == 1), "sent twice: {:?}", self.settled);
        prop_assert!(self.asked.values().all(|n| *n <= 1), "answered twice: {:?}", self.asked);
        let state = self.h.shared.core.state();
        let rests = self.ended || self.live().is_none();
        prop_assert_eq!(state.mapper.turn_state().is_idle(), rests);
        prop_assert_eq!(state.asks.len(), state.thread.pending_requests().len());
        let users = state.thread.entries(&Lane::Main).iter();
        let users = users.filter(|entry| matches!(entry.kind, EntryKind::UserMessage(_)));
        prop_assert_eq!(users.count(), self.prompts);
        prop_assert_eq!(state.thread.status() == Status::Idle, rests && state.asks.is_empty());
        prop_assert!(state.thread.status() != Status::RequiresAction || !state.asks.is_empty());
        Ok(())
    }

    /// The server works on whatever is left until nothing is.
    fn finish_work(&mut self) -> TestCaseResult {
        // A message takes at most a few rounds, so what is left after that many goes round for ever.
        for _ in 0..=4 * self.prompts {
            for op in [Op::Begin, Op::Answer, Op::Steered(true), Op::Complete] {
                self.run(&op)?;
            }
        }
        prop_assert!(self.live().is_none() && self.steers.is_empty());
        prop_assert_eq!(self.settled.len(), self.prompts, "a message was lost");
        let state = self.h.shared.core.state();
        prop_assert!(state.refused.is_empty() && state.untaken.is_empty());
        Ok(())
    }
}

fn refusal(code: i64) -> SessionError {
    SessionError::Own(CodexError::Server(RpcError {
        code,
        message: "no".into(),
        data: None,
    }))
}

proptest! {
    #![proptest_config(Config { cases: 48, rng_seed: RngSeed::Fixed(0xc0de), ..Config::default() })]
    #[test]
    fn any_order_keeps_one_turn_and_delivers_every_message_once(ops in prop::collection::vec(op(), 1..40)) {
        let mut model = Model {
            h: Harness::new("codex-orders", false),
            jobs: Vec::new(),
            steers: Vec::new(),
            turns: 0,
            prompts: 0,
            settled: HashMap::new(),
            asked: HashMap::new(),
            ended: false,
        };
        for op in &ops {
            model.run(op)?;
        }
        if !model.ended {
            model.finish_work()?;
            model.run(&Op::End)?;
        }
        let state = model.h.shared.core.state();
        prop_assert!(state.asks.is_empty() && state.refused.is_empty());
        prop_assert_eq!(state.thread.status(), Status::Idle);
    }
}
