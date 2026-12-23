//! Generated orders of prompts, the server's answers, turns and requests, gaps in its stream, the readings that catch
//! up with them, stops and the server's end.

use std::time::Duration;

use ide_agent_core::{AgentSession, testing};
use ide_thread::Decision;
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed, TestCaseResult};
use serde_json::json;

use super::super::answer::answered;
use super::super::children::Origin;
use super::super::events::on_event;
use super::super::stub::{OWN, idle};
use super::super::turns::{Sent, hand_over, turn_after};
use super::super::{OpenCodeError, ServerError};
use super::*;

#[derive(Debug, Clone)]
enum Op {
    Prompt,
    /// The server stores the oldest message it has not.
    Admit,
    /// Its answer to the oldest message arrives; one it has not stored it refuses.
    Answer,
    Begin,
    Say,
    End,
    Ask,
    /// The user answers a request, which goes out.
    Claim(usize),
    /// The server takes that answer; `true` where its event comes before its response.
    Taken(bool),
    Gap,
    Reconnect,
    /// The server answers the next part of a reading.
    Read(usize),
    Stop,
    Exit,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => Just(Op::Prompt),
        5 => Just(Op::Admit),
        4 => Just(Op::Answer),
        5 => Just(Op::Begin),
        2 => Just(Op::Say),
        4 => Just(Op::End),
        3 => Just(Op::Ask),
        2 => (0_usize..3).prop_map(Op::Claim),
        2 => any::<bool>().prop_map(Op::Taken),
        3 => Just(Op::Gap),
        4 => Just(Op::Reconnect),
        9 => (0_usize..2).prop_map(Op::Read),
        1 => Just(Op::Stop),
        1 => Just(Op::Exit),
    ]
}

/// A message on its way, with the server's id once it is stored.
struct Call {
    sent: Sent,
    key: String,
    id: Option<String>,
}

/// A message of the user the server stored.
struct Stored {
    id: String,
    starts: bool,
    /// Its answer arrived.
    answered: bool,
    worked: bool,
}

/// What a reading saw of the server so far; each part shows a later moment than the one before.
struct Look {
    number: u64,
    info: Option<Value>,
    messages: Option<Vec<Value>>,
    waiting: Option<Vec<String>>,
}

/// The session beside the server it talks to.
struct Model {
    session: Session,
    streams: bool,
    calls: Vec<Call>,
    claims: Vec<String>,
    looks: Vec<Look>,
    messages: Vec<Value>,
    stored: Vec<Stored>,
    waiting: Vec<String>,
    running: bool,
    /// When the server last began and ended a turn.
    times: (Option<u64>, Option<u64>),
    clock: u64,
    prompts: usize,
    ended: bool,
}

impl Model {
    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    fn emit(&self, kind: &str, mut data: Value) {
        if self.streams {
            data["sessionID"] = json!(OWN);
            on_event(&self.session.shared, &json!({"type": kind, "data": data}));
        }
    }

    fn prompt(&mut self) {
        let core = &self.session.shared.core;
        let taken = core.try_change(|state| hand_over(state, &testing::message("go"), false));
        if let Ok((sent, key)) = taken {
            self.prompts += 1;
            self.calls.push(Call { sent, key, id: None });
        }
    }

    fn admit(&mut self) {
        let id = format!("msg_{}", self.tick());
        let running = self.running;
        let Some(call) = self.calls.iter_mut().find(|call| call.id.is_none()) else {
            return;
        };
        call.id = Some(id.clone());
        self.stored.push(Stored {
            id: id.clone(),
            starts: call.sent == Sent::Start,
            answered: false,
            worked: running,
        });
        self.messages.push(json!({"id": id, "type": "user", "text": "go"}));
    }

    fn answer(&mut self) {
        if self.calls.is_empty() {
            return;
        }
        let Call { sent, key, id } = self.calls.remove(0);
        let result = match &id {
            Some(id) => Ok(json!({"data": {"id": id}})),
            None => Err(refusal(400)),
        };
        turn_after(sent, key)(&result, &self.session.shared);
        for stored in &mut self.stored {
            stored.answered |= Some(&stored.id) == id.as_ref();
        }
    }

    fn begin(&mut self) {
        if self.running || self.stored.iter().all(|stored| stored.worked) {
            return;
        }
        self.running = true;
        self.stored.iter_mut().for_each(|stored| stored.worked = true);
        self.times.0 = Some(self.tick());
        self.emit("session.execution.started", json!({}));
    }

    fn say(&mut self) {
        if self.running {
            let id = format!("msg_{}", self.tick());
            let words = json!([{"type": "text", "text": "word"}]);
            self.messages
                .push(json!({"id": id, "type": "assistant", "content": words}));
            let said = json!({"assistantMessageID": id, "ordinal": 0, "text": "word"});
            self.emit("session.text.ended", said);
        }
    }

    fn end_turn(&mut self) {
        if !self.running {
            return;
        }
        self.running = false;
        self.waiting.clear();
        let at = self.tick();
        self.times.1 = Some(at);
        self.messages
            .push(json!({"id": format!("msg_{at}"), "type": "idle", "outcome": "succeeded"}));
        self.emit("session.execution.succeeded", json!({}));
    }

    fn ask(&mut self) {
        if self.running {
            let id = format!("per_{}", self.tick());
            self.waiting.push(id.clone());
            self.emit("permission.asked", asks(&id));
        }
    }

    fn claim(&mut self, n: usize) -> TestCaseResult {
        let mut open: Vec<String> = (self.session.shared.core.state().asks.iter())
            .filter(|(_, offer)| offer.sending.is_none())
            .map(|(id, _)| id.to_owned())
            .collect();
        open.sort();
        let Some(id) = open.into_iter().nth(n) else {
            return Ok(());
        };
        let allowed = || Decision::Allowed {
            always: false,
            edited: false,
        };
        prop_assert!(self.session.claim(&id, |_| Ok((allowed(), ()))).is_ok());
        let again = self.session.claim(&id, |_| Ok((allowed(), ())));
        prop_assert!(again.is_err(), "answered twice");
        self.claims.push(id);
        Ok(())
    }

    fn taken(&mut self, event_first: bool) {
        if self.claims.is_empty() {
            return;
        }
        let id = self.claims.remove(0);
        let waited = self.waiting.iter().position(|waiting| *waiting == id);
        let shared = self.session.shared.clone();
        let Some(at) = waited else {
            return answered(&shared, &id, &Err(refusal(404)));
        };
        self.waiting.remove(at);
        let replied = json!({"requestID": id, "reply": "once"});
        if event_first {
            self.emit("permission.replied", replied);
            answered(&shared, &id, &Ok(Value::Null));
        } else {
            answered(&shared, &id, &Ok(Value::Null));
            self.emit("permission.replied", replied);
        }
    }

    fn begin_look(&mut self) {
        let number = self.session.shared.core.state().begin_reading();
        self.looks.push(Look {
            number,
            info: None,
            messages: None,
            waiting: None,
        });
    }

    fn reconnect(&mut self) {
        if !self.streams {
            self.streams = true;
            self.begin_look();
        }
    }

    fn read(&mut self, n: usize) {
        let info = json!({"id": OWN, "time": {"busy": self.times.0, "idle": self.times.1}});
        let Some(at) = self.looks.len().checked_sub(1).map(|last| last.min(n)) else {
            return;
        };
        let look = &mut self.looks[at];
        if look.info.is_none() {
            look.info = Some(info);
        } else if look.messages.is_none() {
            look.messages = Some(self.messages.clone());
        } else if look.waiting.is_none() {
            look.waiting = Some(self.waiting.clone());
        } else {
            let look = self.looks.remove(at);
            let waiting = look.waiting.unwrap_or_default();
            let answers = Answers {
                info: look.info.unwrap_or_default(),
                messages: look.messages.unwrap_or_default(),
                waiting: (waiting.iter())
                    .map(|id| Waiting::new(&asks(id), false, Ok(Origin::Own)))
                    .collect(),
            };
            let core = &self.session.shared.core;
            let next = core.change(|state| state.take_answers(look.number, OWN, answers));
            if next.again {
                self.begin_look();
            }
        }
    }

    /// The user stops the turn, and the server hears the refusals of what waited.
    fn stop(&mut self) {
        let refused: Vec<String> = (self.session.shared.core.state().asks.iter())
            .filter(|(_, offer)| offer.sending.is_none())
            .map(|(id, _)| id.to_owned())
            .collect();
        self.session.cancel();
        for id in refused {
            self.waiting.retain(|waiting| *waiting != id);
            self.emit("permission.replied", json!({"requestID": id, "reply": "reject"}));
        }
    }

    fn exit(&mut self) {
        self.session.shared.core.set_stopping();
        self.session.shared.finish();
        self.ended = true;
        for Call { sent, key, .. } in std::mem::take(&mut self.calls) {
            turn_after(sent, key)(&Err(SessionError::Closed), &self.session.shared);
        }
    }

    fn run(&mut self, op: &Op) -> TestCaseResult {
        if self.ended {
            return Ok(());
        }
        match op {
            Op::Prompt => self.prompt(),
            Op::Admit => self.admit(),
            Op::Answer => self.answer(),
            Op::Begin => self.begin(),
            Op::Say => self.say(),
            Op::End => self.end_turn(),
            Op::Ask => self.ask(),
            Op::Claim(n) => self.claim(*n)?,
            Op::Taken(event_first) => self.taken(*event_first),
            Op::Gap => self.streams = false,
            Op::Reconnect => self.reconnect(),
            Op::Read(n) => self.read(*n),
            Op::Stop => self.stop(),
            Op::Exit => self.exit(),
        }
        self.check()?;
        if self.streams && self.looks.is_empty() && !self.ended {
            self.check_caught_up()?;
        }
        Ok(())
    }

    /// What holds at any time.
    fn check(&self) -> TestCaseResult {
        let state = self.session.shared.core.state();
        prop_assert_eq!(state.asks.len(), state.thread.pending_requests().len());
        let (rests, idle) = (state.mapper.turn.rests(), state.thread.status() == Status::Idle);
        prop_assert!(rests || !idle, "a turn is under way: {:?}", state.mapper.turn);
        prop_assert!(!rests || !state.asks.is_empty() || idle, "nothing is under way");
        let waits = state.thread.status() == Status::RequiresAction;
        prop_assert!(!waits || !state.asks.is_empty(), "nothing waits for the user");
        Ok(())
    }

    /// What holds once no gap is left to catch up with.
    fn check_caught_up(&self) -> TestCaseResult {
        let state = self.session.shared.core.state();
        let turn = &state.mapper.turn;
        if self.running {
            prop_assert!(turn.is_running(), "{:?}", turn);
        } else if self.calls.is_empty() && self.stored.iter().all(|stored| stored.worked) {
            prop_assert!(turn.is_idle(), "{:?}", turn);
        }
        let waits = |stored: &Stored| stored.starts && stored.answered && !stored.worked;
        prop_assert!(!self.stored.iter().any(waits) || !turn.is_idle());
        for id in &self.waiting {
            prop_assert!(state.asks.contains(id) || self.claims.contains(id), "{} is lost", id);
        }
        for (id, offer) in state.asks.iter() {
            let waits = self.waiting.iter().any(|waiting| waiting == id);
            prop_assert!(waits || offer.sending.is_some(), "{} waits for nothing", id);
        }
        let entries = state.thread.entries(&Lane::Main);
        for stored in self.stored.iter().filter(|stored| stored.answered) {
            let shown = entries.iter().filter(|entry| {
                matches!(entry.kind, EntryKind::UserMessage(_)) && entry.uuid.as_deref() == Some(&*stored.id)
            });
            prop_assert_eq!(shown.count(), 1, "{} shows once", &stored.id);
        }
        for said in self.messages.iter().filter(|m| text(m, "type") == Some("assistant")) {
            let key = format!("text:{}:0", text(said, "id").unwrap_or_default());
            prop_assert!(state.thread.entry_by_key(&key).is_some(), "{} is lost", key);
        }
        Ok(())
    }

    /// The server works on whatever is left until nothing is.
    fn finish_work(&mut self) -> TestCaseResult {
        self.run(&Op::Reconnect)?;
        for _ in 0..=self.prompts + self.claims.len() + self.looks.len() {
            let reads = std::iter::repeat_n(Op::Read(0), 4);
            let works = [Op::Admit, Op::Answer, Op::Begin, Op::Taken(true), Op::End];
            for op in reads.chain(works) {
                self.run(&op)?;
            }
        }
        for _ in 0..8 {
            self.run(&Op::Read(0))?;
        }
        prop_assert!(self.calls.is_empty() && self.looks.is_empty() && self.claims.is_empty());
        let state = self.session.shared.core.state();
        prop_assert!(state.mapper.turn.is_idle() && state.asks.is_empty());
        Ok(())
    }
}

fn asks(id: &str) -> Value {
    json!({"id": id, "sessionID": OWN, "action": "shell", "resources": ["ls"]})
}

fn refusal(status: u16) -> SessionError {
    SessionError::Own(OpenCodeError::Server(ServerError {
        status,
        tag: None,
        message: "no".into(),
    }))
}

fn follows(ops: &[Op], session: Session) -> TestCaseResult {
    let mut model = Model {
        session,
        streams: true,
        calls: Vec::new(),
        claims: Vec::new(),
        looks: Vec::new(),
        messages: Vec::new(),
        stored: Vec::new(),
        waiting: Vec::new(),
        running: false,
        times: (None, None),
        clock: 0,
        prompts: 0,
        ended: false,
    };
    for op in ops {
        model.run(op)?;
    }
    if !model.ended {
        model.finish_work()?;
        model.run(&Op::Exit)?;
    }
    let state = model.session.shared.core.state();
    prop_assert!(state.asks.is_empty() && state.mapper.turn.is_idle());
    prop_assert_eq!(state.thread.status(), Status::Idle);
    Ok(())
}

proptest! {
    #![proptest_config(Config { cases: 64, rng_seed: RngSeed::Fixed(0x0c0d), ..Config::default() })]
    #[test]
    fn any_order_catches_up_with_the_server_and_ends_at_rest(ops in prop::collection::vec(op(), 1..60)) {
        let (session, _supervisor, _dir) = idle("opencode-orders");
        let result = follows(&ops, session.clone());
        session.stop(Duration::ZERO);
        result?;
    }
}
