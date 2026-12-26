//! A thread of the own agent: the conversation, the shared thread model it fills, and the turn that runs on a thread
//! of its own while the user waits, approves or cancels. It is driven like an ACP session, so the AI tab can show
//! both alike.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use ide_agent_core::{Acceptance, Prompts, Turn};
use ide_thread::{EntryKind, Lane, Status, Thread, ThreadId, Update, UserMessage};

use crate::Provider;
use crate::chat::Cancel;
use crate::conversation::Message;
use crate::notes::Wording;
use crate::policy::{Approval, Policy, Profile};
use crate::prices::{Price, PriceTable};
use crate::state::{Life, Shared, Sink, State, Work, held, put_notice, usage};
use crate::store::{self, LoadError, Store, Stored};
use crate::workspace::Workspace;

pub use crate::state::{Choice, Event, SessionError};

#[cfg(test)]
mod property_tests;

/// The agent's id in the thread index.
pub const AGENT_ID: &str = "own-agent";

/// What a thread starts with.
#[derive(Clone)]
pub struct Config {
    pub thread: ThreadId,
    /// The endpoint and key it talks to.
    pub provider: Provider,
    pub model: String,
    /// How hard the model thinks, where it takes that.
    pub effort: Option<String>,
    pub workspace: Workspace,
    pub policy: Policy,
    pub prices: PriceTable,
    /// The model's price as its endpoint lists it.
    pub listed_price: Option<Price>,
    /// How many tokens the model's context window holds.
    pub context_size: Option<u64>,
    /// The most tokens one answer may take.
    pub max_tokens: Option<u64>,
    /// Where the conversation is kept for resuming; nowhere when not set.
    pub store: Option<PathBuf>,
    /// The words for what the agent tells the user (E41).
    pub wording: Arc<dyn Wording>,
}

/// Shows `messages` as the timeline after `updates` and puts them in place as the conversation that goes on, also when
/// showing them fails; gives the turn back that a replay behind the caller's back reserved.
fn replay(shared: &Shared, messages: Vec<Message>, mut updates: Vec<Update>) {
    let mut timeline = None;
    ide_core::panic::contain(
        "own agent: showing a stored thread",
        || timeline = Some(crate::replay::updates(&messages, &shared.workspace, &*shared.wording)),
        || {},
    );
    shared.update(|state| {
        updates.extend(timeline.unwrap_or_else(|| {
            let key = state.next_key("n");
            vec![put_notice(key, shared.crashed())]
        }));
        state.conversation = messages;
        updates.push(Update::Usage(usage(state)));
        state.turn.release();
        updates
    });
}

/// A running thread of the own agent; clones share it.
#[derive(Clone)]
pub struct Session {
    shared: Arc<Shared>,
}

impl Session {
    /// A new thread, empty until the first message.
    pub fn start(config: Config, sink: impl Fn(Event) + Send + Sync + 'static) -> Session {
        Session::open(config, Stored::default(), sink, false)
    }

    /// The thread kept in the configuration's store, its conversation shown again and continued.
    pub fn resume(config: Config, sink: impl Fn(Event) + Send + Sync + 'static) -> Result<Session, LoadError> {
        let path = config.store.clone().ok_or(LoadError::NoStore)?;
        let stored = store::load(&path)?;
        Ok(Session::open(config, stored, sink, false))
    }

    /// The thread `stored` holds, as `store::load` read it from the configuration's store, shown again and
    /// continued. Its timeline is rebuilt on a thread of its own, so the caller does not wait for a long thread; a
    /// message sent meanwhile is refused as busy.
    pub fn resume_stored(config: Config, stored: Stored, sink: impl Fn(Event) + Send + Sync + 'static) -> Session {
        Session::open(config, stored, sink, true)
    }

    fn open(config: Config, stored: Stored, sink: impl Fn(Event) + Send + Sync + 'static, behind: bool) -> Session {
        let thread = Thread::new(config.thread.clone(), AGENT_ID, config.workspace.root());
        let rules = crate::prompt::project_rules(config.workspace.rules_root());
        let state = State {
            thread: Arc::new(thread),
            conversation: Vec::new(),
            provider: config.provider.separate(),
            model: config.model.clone(),
            effort: config.effort.clone(),
            policy: config.policy,
            listed_price: config.listed_price,
            context_size: config.context_size,
            context_used: None,
            compacted: None,
            totals: stored.totals,
            by_model: stored.by_model.clone(),
            turn: Turn::Idle,
            life: Life::Open,
            counter: 0,
            prompts: Prompts::default(),
            unkept: Vec::new(),
        };
        let sink: Sink = Arc::new(sink);
        let session = Session {
            shared: Arc::new(Shared {
                held: held(state, &sink),
                sink,
                workspace: config.workspace,
                prices: config.prices,
                max_tokens: config.max_tokens,
                store: config.store.map(|path| Arc::new(Store::new(path))),
                rules,
                wording: config.wording,
                reads: crate::tools::Reads::default(),
            }),
        };
        let mut updates = vec![
            Update::Session(config.thread.as_str().to_string()),
            Update::Model(config.model),
            Update::Effort(config.effort),
            Update::Mode(mode_id(session.shared.lock().policy.approval).into()),
            Update::Status(Status::Idle),
        ];
        if !stored.title.is_empty() {
            updates.push(Update::Title(stored.title.clone()));
        }
        let mut messages = crate::conversation::distinct_calls(stored.messages);
        // A process killed while a call ran or waited for the user stored the call without its result.
        messages.extend(crate::conversation::unanswered(&messages));
        if !behind || messages.is_empty() {
            replay(&session.shared, messages, updates);
            return session;
        }
        session.shared.update(|state| {
            state.turn.reserve();
            updates
        });
        let shared = session.shared.clone();
        ide_core::thread::detach_or_run("own-agent-replay", move || {
            replay(&shared, messages, Vec::new());
        });
        session
    }

    pub fn snapshot(&self) -> Thread {
        Thread::clone(&self.shared.held.snapshot())
    }

    /// Reads the thread without copying it.
    pub fn with_thread<R>(&self, read: impl FnOnce(&Thread) -> R) -> R {
        self.shared.held.with_thread(read)
    }

    pub fn is_running(&self) -> bool {
        !self.shared.lock().turn.is_idle()
    }

    /// The key of the message sent last, by which [`Session::acceptance`] tells of it.
    pub fn handed(&self) -> Option<String> {
        self.shared.lock().prompts.newest().map(str::to_owned)
    }

    /// Whether the message `key` is on the disk, where resuming finds it.
    pub fn acceptance(&self, key: &str) -> Acceptance {
        self.shared.lock().prompts.get(key)
    }

    /// Sends the user's message and runs the turn it starts on a thread of its own; `/compact`, with what to keep
    /// in mind after it, compacts the conversation instead (E42).
    pub fn send(&self, message: UserMessage) -> Result<(), SessionError> {
        if let Some(focus) = compact_command(&message.text) {
            return self.compact(focus);
        }
        let (key, cancel) = self.hand_over(&message)?;
        // Reading the attached files and writing the whole conversation wait for the disk, which the caller, the
        // main thread, must not; the turn's thread does both before its first request.
        let message = Arc::new(message);
        let taken = (key.clone(), message.clone());
        let work = move |shared: &Shared, cancel: &Cancel| {
            shared.take_message(&taken.0, &taken.1);
            crate::turn::run(shared, cancel);
        };
        if !self.spawn("own-agent-turn", work, cancel) {
            self.shared.take_message(&key, &message);
            self.shared.break_off_turn();
        }
        Ok(())
    }

    /// Begins the turn that answers `message`, which the thread shows from now on.
    fn hand_over(&self, message: &UserMessage) -> Result<(String, Cancel), SessionError> {
        self.begin("u", Work::Answer, |state, key| {
            state.prompts.hand(key);
            let mut updates = vec![Update::Put {
                lane: Lane::Main,
                key: Some(key.to_owned()),
                at: SystemTime::now(),
                entry: EntryKind::UserMessage(message.clone()),
            }];
            if state.thread.title().is_empty() {
                updates.push(Update::Title(ide_thread::title_from(&message.text)));
            }
            updates
        })
    }

    /// Compacts the conversation now, keeping `focus` in mind (E42).
    pub fn compact(&self, focus: Option<String>) -> Result<(), SessionError> {
        let (_, cancel) = self.begin("c", Work::Compact, |state, key| {
            // Compacting runs in this process and leaves nothing a later start could take up.
            state.prompts.hand(key);
            state.prompts.settle(key, Acceptance::Taken);
            Vec::new()
        })?;
        let work = move |shared: &Shared, cancel: &Cancel| {
            crate::compact::run(shared, cancel, true, focus.as_deref());
        };
        if !self.spawn("own-agent-compact", work, cancel) {
            self.shared.break_off_turn();
        }
        Ok(())
    }

    /// Begins a turn that does `work`, together with the thread's status and what `prepare` puts into the thread for
    /// the turn's new key, which starts with `prefix`; why it cannot begin.
    fn begin(
        &self,
        prefix: &str,
        work: Work,
        prepare: impl FnOnce(&mut State, &str) -> Vec<Update>,
    ) -> Result<(String, Cancel), SessionError> {
        self.shared.held.try_change(|state| {
            let cancel = state.begin(work)?;
            let key = state.next_key(prefix);
            let mut updates = prepare(state, &key);
            updates.push(Update::Status(Status::Running));
            Ok((updates, (key, cancel)))
        })
    }

    /// Runs the turn's `work` on a thread of its own, which ends the turn whatever happens; whether it started.
    fn spawn(&self, name: &str, work: impl FnOnce(&Shared, &Cancel) + Send + 'static, cancel: Cancel) -> bool {
        let shared = self.shared.clone();
        let turn = move || {
            let body = || {
                work(&shared, &cancel);
                shared.end_turn();
            };
            ide_core::panic::contain("own agent: running a turn", body, || shared.break_off_turn());
        };
        match ide_core::thread::detach(name, turn) {
            Ok(()) => true,
            Err(unstarted) => {
                ide_core::diag::report("own agent: starting a turn", &unstarted.error);
                false
            }
        }
    }

    /// Stops the running turn: the stream ends at once, as its connection is closed, a waiting request is withdrawn,
    /// a command is stopped.
    pub fn cancel(&self) {
        self.shared.update(State::cancel);
    }

    /// Answers the permission request `request` with `choice`.
    pub fn answer(&self, request: &str, choice: Choice) -> Result<(), SessionError> {
        let rule = self.shared.held.try_change(|state| state.answer(request, choice))?;
        if let Some(rule) = rule {
            self.shared.tell(Event::RuleAdded(rule));
        }
        Ok(())
    }

    /// Changes the model for the next request.
    pub fn set_model(&self, model: &str, listed_price: Option<Price>, context_size: Option<u64>) {
        self.shared.update(|state| {
            state.model = model.to_string();
            state.listed_price = listed_price;
            state.context_size = context_size;
            vec![Update::Model(model.to_string())]
        });
    }

    /// Changes how hard the model thinks, from the next request on.
    pub fn set_effort(&self, effort: Option<&str>) {
        self.shared.update(|state| {
            state.effort = effort.map(str::to_string);
            vec![Update::Effort(state.effort.clone())]
        });
    }

    /// Changes which tools the model is offered.
    pub fn set_profile(&self, profile: Profile) {
        self.shared.lock().policy.profile = profile;
    }

    /// Changes what runs without asking.
    pub fn set_approval(&self, approval: Approval) {
        self.shared.update(|state| {
            state.policy.approval = approval;
            vec![Update::Mode(mode_id(approval).into())]
        });
    }

    /// Turns the thread's sandbox on or off (E19).
    pub fn set_sandbox(&self, on: bool) {
        self.shared.lock().policy.sandbox = on;
    }

    /// Takes back the rights beyond the sandbox the user granted for this thread (E359).
    pub fn revoke_grants(&self) {
        self.shared.lock().policy.grants.clear();
    }

    /// The thread's policy as it is now.
    pub fn policy(&self) -> Policy {
        self.shared.lock().policy.clone()
    }

    /// Ends the session; a running turn is cancelled.
    pub fn stop(&self) {
        self.shared.update(|state| state.close(Life::Closed));
    }

    /// Applies `updates` to the thread, as a notice the app adds.
    pub fn apply(&self, updates: Vec<Update>) {
        self.shared.apply(updates);
    }

    /// Ends this session, whose turn does not stop, and goes on with its conversation in a new one that rests: the
    /// turn keeps its thread until it returns, but nothing it still does reaches the conversation or the store.
    pub fn renew(&self, sink: impl Fn(Event) + Send + Sync + 'static) -> Session {
        let old = &self.shared;
        let state = old.change(|state| {
            let closing = state.close(Life::HandedOn);
            let mut thread = Thread::clone(&state.thread);
            thread.apply_all(thread.unfinished(SystemTime::now()));
            let mut conversation = state.conversation.clone();
            conversation.extend(crate::conversation::unanswered(&conversation));
            let renewed = State {
                thread: Arc::new(thread),
                conversation,
                provider: state.provider.separate(),
                model: state.model.clone(),
                effort: state.effort.clone(),
                policy: state.policy.clone(),
                listed_price: state.listed_price,
                context_size: state.context_size,
                context_used: state.context_used,
                compacted: None,
                totals: state.totals,
                by_model: state.by_model.clone(),
                turn: Turn::Idle,
                life: Life::Open,
                counter: state.counter,
                prompts: Prompts::default(),
                unkept: Vec::new(),
            };
            (closing, renewed)
        });
        let sink: Sink = Arc::new(sink);
        let shared = Arc::new(Shared {
            held: held(state, &sink),
            sink,
            workspace: old.workspace.clone(),
            prices: old.prices.clone(),
            max_tokens: old.max_tokens,
            store: old.store.clone(),
            rules: old.rules.clone(),
            wording: old.wording.clone(),
            reads: crate::tools::Reads::default(),
        });
        Session { shared }
    }
}

/// The id of an approval mode, as the thread's mode.
pub fn mode_id(approval: Approval) -> &'static str {
    match approval {
        Approval::Manual => "manual",
        Approval::Edits => "edits",
        Approval::All => "all",
    }
}

/// What to keep in mind when the message is `/compact`; `None` when it is another message.
fn compact_command(text: &str) -> Option<Option<String>> {
    let rest = text.trim().strip_prefix("/compact")?;
    if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        return None;
    }
    let focus = rest.trim();
    Some((!focus.is_empty()).then(|| focus.to_string()))
}
