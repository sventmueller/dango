//! A session whose agent is run anew for each turn by the one who started it: the agent gets the prompt with what was
//! said before, works until it is done and says one thing. It asks nothing and takes nothing into a running turn.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use ide_agent_core::{AgentError, AgentSession, ErrorKind as Refusal, Event, Held, PermissionAnswer};
use ide_core::Cancel;
use ide_core::explain::Explained;
use ide_thread::{
    AgentMessage, EntryKind, ErrorKind, Lane, Notice, PermissionRequest, Status, Thread, ToolCall, ToolKind, ToolPatch,
    ToolStatus, Update, UsagePatch, UserMessage,
};
use splat_i18n::t;

/// What one turn is run with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnAsk {
    pub prompt: String,
    /// What was said before, oldest first: whether the agent said it, and its words.
    pub said: Vec<(bool, String)>,
}

/// What a turn shows while it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// The model answered once more; the tokens of the turn so far.
    Tokens { input: u64, output: u64 },
}

/// Runs the turns of a session, each on a thread of its own.
pub trait Turns: Send + Sync {
    /// The id of the agent, as a thread names it.
    fn agent(&self) -> &str;

    /// Runs one turn to its end and returns what the agent said, or why it failed in the user's words. Once `cancel`
    /// is asked for it returns as soon as nothing of the agent runs any more.
    fn run(&self, ask: &TurnAsk, progress: &(dyn Fn(Progress) + Sync), cancel: &Cancel) -> Result<String, Explained>;
}

/// The session has no failure of its own: a turn that failed says so in the thread.
#[derive(Debug)]
pub(crate) enum Never {}

impl ide_core::explain::Explain for Never {
    fn explain(&self) -> String {
        match *self {}
    }
}

impl ide_agent_core::Failure for Never {
    fn kind(&self) -> ide_agent_core::FailureKind {
        match *self {}
    }
}

struct State {
    thread: Arc<Thread>,
    running: Option<Cancel>,
    /// The tokens of the finished turns, to which the running one adds.
    spent: (u64, u64),
    turn: (u64, u64),
    /// Numbers the keys of the entries.
    next: u64,
}

ide_agent_core::session_state!(State);

impl State {
    fn key(&mut self, prefix: &str) -> String {
        self.next += 1;
        format!("{prefix}-{}", self.next)
    }
}

struct Shared {
    held: Held<State>,
    sink: Arc<dyn Fn(Event<Never>) + Send + Sync>,
    turns: Arc<dyn Turns>,
    ended: AtomicBool,
}

pub(crate) struct Session(Arc<Shared>);

fn put(key: String, entry: EntryKind) -> Update {
    Update::Put {
        lane: Lane::Main,
        key: Some(key),
        at: SystemTime::now(),
        entry,
    }
}

/// The card of a turn's work, begun now: what the agent does step by step stays inside its bounds, and the card
/// tells that it works.
fn work() -> EntryKind {
    let mut call = ToolCall::new("work", "work", ToolKind::Other);
    call.title = t("Arbeitet in abgeschotteter Umgebung").into();
    call.status = ToolStatus::InProgress;
    call.started = Some(SystemTime::now());
    EntryKind::ToolCall(call)
}

/// What was said in `thread` between the user and the agent.
fn said(thread: &Thread) -> Vec<(bool, String)> {
    let entries = thread.entries(&Lane::Main).iter();
    entries
        .filter_map(|entry| match &entry.kind {
            EntryKind::UserMessage(message) => Some((false, message.text.to_string())),
            EntryKind::AgentMessage(message) => Some((true, message.markdown.to_string())),
            _ => None,
        })
        .collect()
}

impl Session {
    pub(crate) fn start(
        turns: Arc<dyn Turns>,
        thread: Thread,
        sink: impl Fn(Event<Never>) + Send + Sync + 'static,
    ) -> Session {
        let sink: Arc<dyn Fn(Event<Never>) + Send + Sync> = Arc::new(sink);
        let told = sink.clone();
        // The keys a session before this one gave its entries must not come again: a turn takes a few of them.
        let next = crate::turn::last_entry(&thread).map_or(0, |last| last.get() * 100);
        let usage = thread.usage();
        let state = State {
            spent: (usage.input_tokens, usage.output_tokens),
            thread: Arc::new(thread),
            running: None,
            turn: (0, 0),
            next,
        };
        Session(Arc::new(Shared {
            held: Held::new("turns", state, move |changes| told(Event::Changed(changes))),
            sink,
            turns,
            ended: AtomicBool::new(false),
        }))
    }
}

impl Shared {
    fn progress(&self, card: &str, progress: Progress) {
        let Progress::Tokens { input, output } = progress;
        self.held.update(|state| {
            state.turn = (input, output);
            vec![
                Update::Usage(UsagePatch {
                    input_tokens: Some(state.spent.0 + input),
                    output_tokens: Some(state.spent.1 + output),
                    ..UsagePatch::default()
                }),
                // Begun anew with each answer, so the limit of a tool call holds for one step, not for the turn.
                put(card.to_owned(), work()),
            ]
        });
    }

    fn finish(&self, card: String, cancel: &Cancel, said: Result<String, Explained>) {
        self.held.update(|state| {
            state.running = None;
            let turn = std::mem::take(&mut state.turn);
            state.spent = (state.spent.0 + turn.0, state.spent.1 + turn.1);
            let failed = said.is_err();
            let entry = match said {
                _ if cancel.is_cancelled() => EntryKind::Notice(Notice::Interrupted),
                Ok(text) => EntryKind::AgentMessage(AgentMessage {
                    markdown: text.into(),
                    streaming: false,
                }),
                Err(why) => EntryKind::Notice(Notice::Error {
                    kind: ErrorKind::Turn,
                    message: why.0,
                }),
            };
            let key = state.key("said");
            vec![
                Update::Tool {
                    key: card,
                    patch: ToolPatch {
                        status: Some(if failed {
                            ToolStatus::Failed
                        } else {
                            ToolStatus::Completed
                        }),
                        ended: Some(SystemTime::now()),
                        ..ToolPatch::default()
                    },
                },
                put(key, entry),
                Update::Status(Status::Idle),
            ]
        });
    }
}

impl AgentSession for Session {
    fn thread(&self) -> Arc<Thread> {
        self.0.held.snapshot()
    }

    fn is_ready(&self) -> bool {
        !self.is_ended()
    }

    fn is_ended(&self) -> bool {
        self.0.ended.load(Ordering::SeqCst)
    }

    fn submit(&self, message: UserMessage) -> Result<Option<String>, AgentError> {
        if self.is_ended() {
            return Err(AgentError::new(Refusal::Closed, t("Die Sitzung ist beendet.")));
        }
        let cancel = Cancel::new();
        let (ask, card) = self.0.held.try_change(|state| {
            if state.running.is_some() {
                return Err(AgentError::new(Refusal::Busy, t("Der Agent arbeitet noch.")));
            }
            state.running = Some(cancel.clone());
            let ask = TurnAsk {
                prompt: message.text.to_string(),
                said: said(&state.thread),
            };
            let title = ide_thread::title_from(&message.text);
            let (user, card) = (state.key("user"), state.key("work"));
            let mut updates = vec![put(user, EntryKind::UserMessage(message))];
            if state.thread.title().is_empty() && !title.is_empty() {
                updates.push(Update::Title(title));
            }
            updates.extend([Update::Status(Status::Running), put(card.clone(), work())]);
            Ok((updates, (ask, card)))
        })?;
        let shared = self.0.clone();
        let (running, stopped) = (card.clone(), cancel.clone());
        let spawned = std::thread::Builder::new().name("session-turn".into()).spawn(move || {
            let turn = std::panic::AssertUnwindSafe(|| {
                let progress = |progress| shared.progress(&running, progress);
                shared.turns.run(&ask, &progress, &stopped)
            });
            let said = std::panic::catch_unwind(turn)
                .unwrap_or_else(|_| Err(Explained(t("Der Agent ist unerwartet beendet worden.").into())));
            shared.finish(running, &stopped, said);
        });
        spawned.map(|_| None).map_err(|error| {
            self.0.finish(card, &cancel, Err(Explained(error.to_string())));
            AgentError::new(Refusal::Failed, error.to_string())
        })
    }

    fn cancel(&self) {
        let running = self.0.held.state().running.clone();
        if let Some(running) = running {
            running.cancel();
        }
    }

    fn tell(&self, updates: Vec<Update>) {
        self.0.held.update(|_| updates);
    }

    fn stop(&self, _grace: Duration) {
        self.cancel();
        if !self.0.ended.swap(true, Ordering::SeqCst) {
            (self.0.sink)(Event::Ended { stderr: String::new() });
        }
    }

    fn answer_permission(&self, _request: &PermissionRequest, _answer: PermissionAnswer) -> Result<(), AgentError> {
        Err(AgentError::unsupported("answers"))
    }
}

/// A session that is dropped without its end stops its agent too: nobody would hear it any more.
impl Drop for Session {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    /// Says how often it was run, with tokens before.
    struct Counting;

    impl Turns for Counting {
        fn agent(&self) -> &str {
            "counting"
        }

        fn run(
            &self,
            ask: &TurnAsk,
            progress: &(dyn Fn(Progress) + Sync),
            cancel: &Cancel,
        ) -> Result<String, Explained> {
            progress(Progress::Tokens { input: 10, output: 2 });
            match ask.prompt.as_str() {
                "fail" => Err(Explained("no luck".into())),
                "hang" => {
                    let (held, dropped) = mpsc::channel::<()>();
                    cancel.on_cancel(move || drop(held));
                    assert!(dropped.recv().is_err());
                    Err(Explained("stopped".into()))
                }
                prompt => Ok(format!("{prompt} after {}", ask.said.len())),
            }
        }
    }

    fn session() -> (Session, mpsc::Receiver<Event<Never>>) {
        let (sender, events) = mpsc::channel();
        let thread = Thread::new(ide_thread::ThreadId::new(), "counting", "/w");
        let session = Session::start(Arc::new(Counting), thread, move |event| drop(sender.send(event)));
        (session, events)
    }

    fn rest(session: &Session, events: &mpsc::Receiver<Event<Never>>) -> Vec<EntryKind> {
        while session.thread().busy() {
            events.recv().unwrap();
        }
        let thread = session.thread();
        thread.entries(&Lane::Main).iter().map(|e| e.kind.clone()).collect()
    }

    fn typed(text: &str) -> UserMessage {
        UserMessage {
            text: text.into(),
            ..UserMessage::default()
        }
    }

    fn send(session: &Session, text: &str) {
        session.submit(typed(text)).unwrap();
    }

    #[test]
    fn a_turn_says_what_its_agent_said_and_the_next_one_hears_it() {
        let (session, events) = session();
        send(&session, "one");
        let first = rest(&session, &events);
        assert!(matches!(first.last(), Some(EntryKind::AgentMessage(m)) if &*m.markdown == "one after 0"));
        send(&session, "two");
        let second = rest(&session, &events);
        assert!(matches!(second.last(), Some(EntryKind::AgentMessage(m)) if &*m.markdown == "two after 2"));
        assert_eq!(session.thread().usage().input_tokens, 20, "the turns add up");
        let going =
            |kind: &EntryKind| matches!(kind, EntryKind::ToolCall(call) if call.status == ToolStatus::InProgress);
        assert!(!second.iter().any(going), "no card of a finished turn still runs");
    }

    #[test]
    fn a_failed_and_a_cancelled_turn_say_so_and_the_session_goes_on() {
        let (session, events) = session();
        send(&session, "fail");
        let failed = rest(&session, &events);
        assert!(
            matches!(failed.last(), Some(EntryKind::Notice(Notice::Error { message, .. })) if message == "no luck")
        );
        send(&session, "hang");
        assert!(session.submit(typed("more")).unwrap_err().is_busy());
        session.cancel();
        let stopped = rest(&session, &events);
        assert!(matches!(stopped.last(), Some(EntryKind::Notice(Notice::Interrupted))));
        send(&session, "again");
        rest(&session, &events);
        session.stop(Duration::ZERO);
        assert!(session.is_ended() && session.submit(typed("more")).is_err());
    }
}
