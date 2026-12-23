//! What a session holds while it lives, shared by the thread the user drives it from and the one its turn runs on: the
//! conversation, the thread the user sees and the turn under way, changed under one lock.

use std::collections::BTreeMap;
use std::sync::{Arc, MutexGuard};
use std::time::SystemTime;

use base64::Engine;
use ide_agent_core::{Acceptance, Held, Prompts, Turn};
use ide_thread::{Change, EntryKind, InfoLevel, Lane, Notice, Thread, Update, UserMessage};

use crate::Provider;
use crate::attached::with_attachments;
use crate::conversation::{Block, Message, Role};
use crate::notes::{Note, Wording};
use crate::policy::{Policy, Rule};
use crate::prices::{Price, PriceTable};
use crate::store::{Store, Stored, Totals};
use crate::workspace::Workspace;

mod running;
mod tally;

pub(crate) use running::{Running, Waiting, Work};
pub(crate) use tally::{count, usage};

/// What a session tells the UI, on one of its threads.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The thread changed; read it with `Session::snapshot`.
    Changed(Vec<Change>),
    /// The user stored a rule for the project, which the app keeps.
    RuleAdded(Rule),
    /// Something went wrong outside a turn, such as saving the conversation.
    Failed(String),
}

/// The user's answer to a permission request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// The option at this place in the request's list.
    Option(usize),
    /// No option: the call is declined.
    Dismiss,
}

/// Why a session cannot do what was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionError {
    Busy,
    /// There is no request with that id waiting.
    NoRequest,
    Closed,
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            SessionError::Busy => "the agent is still working",
            SessionError::NoRequest => "no such request is waiting",
            SessionError::Closed => "the session has ended",
        })
    }
}

impl ide_core::explain::Explain for SessionError {
    fn explain(&self) -> String {
        splat_i18n::t(match self {
            SessionError::Busy => "Der Agent arbeitet noch.",
            SessionError::NoRequest => "Diese Anfrage wartet nicht mehr auf eine Antwort.",
            SessionError::Closed => "Die Sitzung ist beendet.",
        })
        .to_string()
    }
}

impl std::error::Error for SessionError {}

/// What changes while the session lives.
pub(crate) struct State {
    pub(crate) thread: Arc<Thread>,
    pub(crate) conversation: Vec<Message>,
    /// Over connections the turn has to itself, which cancelling closes.
    pub(crate) provider: Provider,
    pub(crate) model: String,
    pub(crate) effort: Option<String>,
    pub(crate) policy: Policy,
    pub(crate) listed_price: Option<Price>,
    pub(crate) context_size: Option<u64>,
    /// How many tokens the context window held at the last answer; not known after compacting or resuming.
    pub(crate) context_used: Option<u64>,
    /// The compaction whose notice waits for the next answer to learn the tokens left.
    pub(crate) compacted: Option<Compacted>,
    pub(crate) totals: Totals,
    pub(crate) by_model: BTreeMap<String, Totals>,
    /// The turn that runs; reserved while a stored conversation is shown again.
    pub(crate) turn: Turn<Running>,
    pub(crate) life: Life,
    /// Numbers the entries of the timeline.
    pub(crate) counter: u64,
    pub(crate) prompts: Prompts,
    /// The prompts in the conversation that no save took to the disk yet.
    pub(crate) unkept: Vec<String>,
}

/// Whether a session still takes messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Life {
    Open,
    Closed,
    /// Another session took the conversation over, so a turn that still hangs here keeps nothing any more.
    HandedOn,
}

/// A compaction's notice, until the next answer tells how full the context window is after it.
#[derive(Debug, Clone)]
pub(crate) struct Compacted {
    pub(crate) key: String,
    pub(crate) manual: bool,
    pub(crate) tokens_before: u64,
}

ide_agent_core::session_state!(State);

pub(crate) type Sink = Arc<dyn Fn(Event) + Send + Sync>;

pub(crate) struct Shared {
    pub(crate) held: Held<State>,
    pub(crate) sink: Sink,
    pub(crate) workspace: Workspace,
    pub(crate) prices: PriceTable,
    pub(crate) max_tokens: Option<u64>,
    pub(crate) store: Option<Arc<Store>>,
    pub(crate) rules: Vec<(String, String)>,
    pub(crate) wording: Arc<dyn Wording>,
    pub(crate) reads: crate::tools::Reads,
}

/// `state` behind its lock, whose changes `sink` hears.
pub(crate) fn held(state: State, sink: &Sink) -> Held<State> {
    let sink = sink.clone();
    Held::new("own agent session", state, move |changes| {
        tell(&sink, Event::Changed(changes));
    })
}

/// Tells `event`; a panic of the one who hears it costs that event, not the turn, and is reported.
fn tell(sink: &Sink, event: Event) {
    ide_core::panic::contain("own agent: telling an event", || sink(event), || {});
}

impl Shared {
    pub(crate) fn lock(&self) -> MutexGuard<'_, State> {
        self.held.state()
    }

    /// Changes the state and the thread under one lock, as [`Held::change`] does.
    pub(crate) fn change<R>(&self, change: impl FnOnce(&mut State) -> (Vec<Update>, R)) -> R {
        self.held.change(change)
    }

    /// [`Shared::change`] for a change that gives nothing back.
    pub(crate) fn update(&self, change: impl FnOnce(&mut State) -> Vec<Update>) {
        self.held.update(change);
    }

    /// Applies `updates`, which nothing else of the state goes with, to the thread and tells the UI what changed.
    pub(crate) fn apply(&self, updates: Vec<Update>) {
        self.update(|_| updates);
    }

    pub(crate) fn tell(&self, event: Event) {
        tell(&self.sink, event);
    }

    /// Puts the user's `message` into the conversation as the model reads it, with what is attached to it, and keeps
    /// the conversation; the prompt `key` counts as taken once a save took it to the disk. The user learns which files
    /// could not be read.
    pub(crate) fn take_message(&self, key: &str, message: &UserMessage) {
        let (text, unread) = with_attachments(message, &self.workspace);
        let mut content = vec![Block::text(&text)];
        content.extend(message.attachments.iter().filter_map(|attachment| match attachment {
            ide_thread::Attachment::Image { media_type, data, .. } => Some(Block::Image {
                media_type: media_type.clone(),
                data: base64::engine::general_purpose::STANDARD.encode(data),
            }),
            _ => None,
        }));
        self.update(|state| {
            // A turn that failed before any answer, or a compaction, leaves a user message last; providers want the
            // roles to alternate, so the new message joins it.
            match state.conversation.last_mut() {
                Some(last) if last.role == Role::User => last.content.extend(content),
                _ => state.conversation.push(Message {
                    role: Role::User,
                    content,
                }),
            }
            state.unkept.push(key.to_owned());
            let warning = |path| Notice::Info {
                level: InfoLevel::Warning,
                text: self.wording.note(&Note::Unreadable(path)),
            };
            (unread.into_iter())
                .map(|path| put_notice(state.next_key("n"), warning(path)))
                .collect()
        });
        self.save();
    }

    /// Keeps the conversation where resuming finds it, if there is such a place.
    pub(crate) fn save(&self) {
        let mut keys = Vec::new();
        let mut take = || {
            let state = self.lock();
            if state.life == Life::HandedOn {
                return None;
            }
            keys.clone_from(&state.unkept);
            Some(Stored {
                version: 0,
                title: state.thread.title().to_string(),
                endpoint: state.provider.endpoint().id.clone(),
                model: state.model.clone(),
                messages: state.conversation.clone(),
                totals: state.totals,
                by_model: state.by_model.clone(),
            })
        };
        let kept = match &self.store {
            Some(store) => store.keep(take),
            None => Ok(take().is_some()),
        };
        match kept {
            Ok(true) => self.kept(&keys),
            Ok(false) => {}
            Err(error) => self.tell(Event::Failed(error.to_string())),
        }
    }

    /// The prompts `keys` are on the disk with their conversation.
    fn kept(&self, keys: &[String]) {
        let settled = {
            let mut state = self.lock();
            state.unkept.retain(|key| !keys.contains(key));
            let settle = |key: &String| state.prompts.settle(key, Acceptance::Taken);
            keys.iter().map(settle).fold(false, |any, one| any | one)
        };
        if settled {
            self.tell(Event::Changed(Vec::new()));
        }
    }
}

impl State {
    /// A key no entry has yet.
    pub(crate) fn next_key(&mut self, prefix: &str) -> String {
        loop {
            self.counter += 1;
            let key = format!("{prefix}{}", self.counter);
            // A provider's id for a call may read the same.
            if self.thread.entry_by_key(&key).is_none() {
                return key;
            }
        }
    }

    /// The id a call gets that the provider names `id`: that one, unless an earlier call has it.
    pub(crate) fn call_id(&self, id: &str) -> String {
        crate::conversation::free_id(id, |id| {
            self.thread.entry_by_key(id).is_some()
                || (self.conversation.iter())
                    .flat_map(Message::tool_uses)
                    .any(|(known, _, _)| known == id)
        })
    }

    /// Ends what the session does and its life; what that changes in the thread.
    pub(crate) fn close(&mut self, life: Life) -> Vec<Update> {
        // A session whose conversation went on elsewhere never keeps it again.
        if self.life != Life::HandedOn {
            self.life = life;
        }
        self.cancel()
    }
}

pub(crate) fn notice(shared: &Shared, notice: Notice) {
    shared.update(|state| vec![put_notice(state.next_key("n"), notice)]);
}

/// The update that puts `notice` into the thread as the entry `key`.
pub(crate) fn put_notice(key: String, notice: Notice) -> Update {
    Update::Put {
        lane: Lane::Main,
        key: Some(key),
        at: SystemTime::now(),
        entry: EntryKind::Notice(notice),
    }
}
