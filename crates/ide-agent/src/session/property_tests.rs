//! Generated orders of prompts, the requests of a turn, the user's answers, stops, the turn's end and the session's.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use ide_process::Supervisor;
use ide_thread::{PermissionOption, PermissionRequest, RequestState};
use proptest::prelude::*;
use proptest::test_runner::{Config as Cases, RngSeed, TestCaseResult};

use super::*;
use crate::conversation::Block;
use crate::http::Http;
use crate::notes::ToolNote;
use crate::state::Waiting;
use crate::{ApiKey, Endpoint, ProviderKind};

#[derive(Debug, Clone)]
enum Op {
    Prompt,
    /// The turn's thread puts the prompt into the conversation.
    Take,
    Ask,
    Answer {
        allows: bool,
    },
    Cancel,
    End,
    Crash,
    Stop,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        5 => Just(Op::Prompt),
        4 => Just(Op::Take),
        5 => Just(Op::Ask),
        3 => any::<bool>().prop_map(|allows| Op::Answer { allows }),
        2 => Just(Op::Cancel),
        3 => Just(Op::End),
        1 => Just(Op::Crash),
        1 => Just(Op::Stop),
    ]
}

/// What a request's turn hears.
type Heard = Receiver<Result<(), ToolNote>>;

/// The session beside what the test knows it must hold.
struct Model {
    session: Session,
    running: bool,
    cancelled: bool,
    closed: bool,
    /// The prompt the turn has not put into the conversation.
    untaken: Option<String>,
    /// The request that waits, by its id.
    waiting: Option<(String, Heard)>,
    shown: usize,
    taken: usize,
}

impl Model {
    fn prompt(&mut self) -> TestCaseResult {
        let begun = self.session.hand_over(&UserMessage {
            text: "go".into(),
            ..UserMessage::default()
        });
        prop_assert_eq!(begun.is_ok(), !self.running && !self.closed);
        if let Ok((key, _)) = begun {
            self.running = true;
            self.cancelled = false;
            self.untaken = Some(key);
            self.shown += 1;
        }
        Ok(())
    }

    fn take(&mut self) -> TestCaseResult {
        if let Some(key) = self.untaken.take() {
            let message = UserMessage {
                text: "go".into(),
                ..UserMessage::default()
            };
            self.session.shared.take_message(&key, &message);
            self.taken += 1;
            prop_assert_eq!(self.session.acceptance(&key), Acceptance::Taken);
        }
        Ok(())
    }

    fn ask(&mut self) -> TestCaseResult {
        // The turn waits for one answer before it asks again.
        if !self.running || self.waiting.is_some() {
            return Ok(());
        }
        let (sender, heard) = channel();
        let options = vec![PermissionOption::AllowOnce, PermissionOption::Deny];
        let waiting = Waiting {
            sender,
            options: options.clone(),
            rule: None,
            widen: None,
        };
        let mut id = None;
        self.session.shared.request("p", waiting, |request_id| {
            id = Some(request_id.clone());
            PermissionRequest {
                request_id,
                tool_call: None,
                tool_name: "bash".into(),
                title: None,
                description: None,
                reason: None,
                blocked_path: None,
                input: serde_json::Value::Null,
                options,
                default_to_no: false,
                state: RequestState::Pending,
                answered_by: None,
            }
        });
        prop_assert_eq!(id.is_some(), !self.cancelled, "a stopped turn asks nothing");
        match id {
            Some(id) => self.waiting = Some((id, heard)),
            None => prop_assert_eq!(heard.try_recv(), Err(TryRecvError::Disconnected)),
        }
        Ok(())
    }

    fn answer(&mut self, allows: bool) -> TestCaseResult {
        let Some((id, heard)) = self.waiting.take() else {
            return Ok(());
        };
        let choice = if allows { Choice::Option(0) } else { Choice::Dismiss };
        prop_assert_eq!(self.session.answer(&id, choice), Ok(()));
        let expected = if allows { Ok(()) } else { Err(ToolNote::Declined) };
        prop_assert_eq!(heard.try_recv(), Ok(expected));
        prop_assert_eq!(self.session.answer(&id, choice), Err(SessionError::NoRequest));
        Ok(())
    }

    /// The turn hears that the request that waited is withdrawn.
    fn withdrawn(&mut self) -> TestCaseResult {
        if let Some((_, heard)) = self.waiting.take() {
            prop_assert_eq!(heard.try_recv(), Err(TryRecvError::Disconnected));
        }
        Ok(())
    }

    fn end(&mut self, crashes: bool) -> TestCaseResult {
        if crashes {
            self.session.shared.break_off_turn();
        } else if self.waiting.is_some() {
            // Its thread waits for the answer.
            return Ok(());
        } else {
            self.session.shared.end_turn();
        }
        self.running = false;
        self.untaken = None;
        self.withdrawn()
    }

    fn run(&mut self, op: &Op) -> TestCaseResult {
        match op {
            Op::Prompt => self.prompt()?,
            Op::Take => self.take()?,
            Op::Ask => self.ask()?,
            Op::Answer { allows } => self.answer(*allows)?,
            Op::Cancel | Op::Stop => {
                if matches!(op, Op::Stop) {
                    self.session.stop();
                    self.closed = true;
                } else {
                    self.session.cancel();
                }
                self.cancelled = true;
                self.withdrawn()?;
            }
            Op::End => self.end(false)?,
            Op::Crash => self.end(true)?,
        }
        self.check()
    }

    fn check(&self) -> TestCaseResult {
        prop_assert_eq!(self.session.is_running(), self.running);
        let state = self.session.shared.lock();
        let waiting = usize::from(self.waiting.is_some());
        prop_assert_eq!(state.thread.pending_requests().len(), waiting);
        let expected = match (&self.waiting, self.running) {
            (Some(_), _) => Status::RequiresAction,
            (None, true) => Status::Running,
            (None, false) => Status::Idle,
        };
        prop_assert_eq!(state.thread.status(), expected);
        let entries = state.thread.entries(&Lane::Main).iter();
        let shown = entries.filter(|entry| matches!(entry.kind, EntryKind::UserMessage(_)));
        prop_assert_eq!(shown.count(), self.shown);
        let blocks = state.conversation.iter().flat_map(|message| &message.content);
        let taken = blocks.filter(|block| matches!(block, Block::Text { .. }));
        prop_assert_eq!(taken.count(), self.taken, "each prompt reaches the model once");
        Ok(())
    }
}

fn session(root: &std::path::Path) -> Session {
    let http = Http::new();
    let kind = ProviderKind::OpenAiCompatible;
    let endpoint = Endpoint::new("local", kind, "Local", "http://127.0.0.1:1/v1");
    let config = Config {
        thread: ThreadId::from("t1"),
        provider: Provider::new(endpoint, ApiKey::new("sk"), http.clone()),
        model: "m".into(),
        effort: None,
        workspace: Workspace::new(root, Vec::new(), Supervisor::new(), http).unwrap(),
        policy: Policy {
            profile: Profile::Write,
            approval: Approval::Manual,
            sandbox: true,
            rules: Vec::new(),
            order: false,
            grants: Vec::new(),
        },
        prices: PriceTable::default(),
        listed_price: None,
        context_size: None,
        max_tokens: None,
        store: None,
        wording: Arc::new(crate::Plain),
    };
    Session::start(config, |_| {})
}

proptest! {
    #![proptest_config(Cases { cases: 64, rng_seed: RngSeed::Fixed(0xa6e), ..Cases::default() })]
    #[test]
    fn any_order_keeps_one_turn_and_a_card_for_every_request(ops in prop::collection::vec(op(), 1..40)) {
        let root = ide_core::testing::scratch("own-agent-orders");
        let mut model = Model {
            session: session(&root),
            running: false,
            cancelled: false,
            closed: false,
            untaken: None,
            waiting: None,
            shown: 0,
            taken: 0,
        };
        for op in ops.iter().chain(&[Op::Stop, Op::End]) {
            model.run(op)?;
        }
        prop_assert!(!model.running);
        prop_assert_eq!(model.session.with_thread(Thread::status), Status::Idle);
    }
}
