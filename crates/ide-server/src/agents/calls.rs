//! The session calls a client sends under an id of its own (E424, E428), the one list of every session with its
//! agent's id (E430), and the settings a session's agent confirmed, which a released session starts again with (E433).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ide_session::{Command, HandleCall, PathKind, PortableLaunch, SessionId, SubscriberId};
use ide_wire::{Reply, SessionEntry};

use super::once::{Begun, Once};
use super::queue::{Kind, UNKNOWN};
use super::waiting::Keyed;
use super::{Agents, Answer, Book, refused};

/// The answer to a prompt that went out, as its session gives it.
fn taken() -> Reply {
    Reply::Answer(serde_json::to_string(&ide_session::Reply::Done).ok())
}

impl Agents {
    /// [`Agents::start`] under the client's `key`: a repeated key starts no second session.
    pub(crate) fn start_once(&self, key: &str, launch: String, answer: Answer) {
        let portable = match serde_json::from_str::<PortableLaunch>(&launch) {
            Ok(portable) => portable,
            Err(error) => return answer(refused(&format!("not a launch: {error}"))),
        };
        let bytes = launch.len();
        let asked = Asked {
            key: format!("start:{key}"),
            session: None,
        };
        self.once(asked, answer, move |agents, answer| {
            agents.run_start(bytes, portable, answer);
        });
    }

    /// [`Agents::command`] under the client's id `once`; a command that only reads runs every time. The id alone is
    /// the key, as the session's number changes when the server starts it again (C5, F2); a prompt is kept until its
    /// agent takes it (C1).
    pub(crate) fn command_once(&self, client: u64, id: u64, command: String, once: &str, answer: Answer) {
        let bytes = command.len();
        let command: Command = match serde_json::from_str(&command) {
            Ok(command) => command,
            Err(error) => return answer(refused(&format!("not a session command: {error}"))),
        };
        if !changes(&command) {
            return self.run_command(client, id, bytes, (command, None), answer);
        }
        let key = format!("session:{once}");
        let keyed = matches!(command, Command::Send(_) | Command::Join(_) | Command::Steer(_)).then(|| Keyed {
            key: once.to_owned(),
            once: Some(key.clone()),
        });
        let asked = Asked { key, session: Some(id) };
        self.once(asked, answer, move |agents, answer| {
            agents.run_command(client, id, bytes, (command, keyed), answer);
        });
    }

    /// [`Agents::handle`] under the client's id `once`; a call that only reads runs every time.
    pub(crate) fn handle_once(&self, id: u64, call: String, once: &str, answer: Answer) {
        let bytes = call.len();
        let call: HandleCall = match serde_json::from_str(&call) {
            Ok(call) => call,
            Err(error) => return answer(refused(&format!("not a handle call: {error}"))),
        };
        if !handle_changes(&call) {
            return self.run_handle(id, bytes, call, answer);
        }
        let asked = Asked {
            key: format!("handle:{once}"),
            session: Some(id),
        };
        self.once(asked, answer, move |agents, answer| {
            agents.run_handle(id, bytes, call, answer);
        });
    }

    /// Runs `run` unless the call `asked` came before, whose answer, or that it still runs, goes to `answer` instead;
    /// a call refused before it ran may come again, one whose end is unknown is answered as unclear.
    fn once(&self, asked: Asked, answer: Answer, run: impl FnOnce(&Agents, Answer)) {
        let table = Arc::clone(&self.once);
        match table.begin(&asked.key, crate::cloud::bridge::now_ms()) {
            Begun::Running => answer(Reply::Running),
            Begun::Ended(reply) => self.again(asked, *reply, answer),
            Begun::Refused(why) => answer(refused(why)),
            Begun::New => run(self, Box::new(move |reply| answer(ended(&table, &asked.key, reply)))),
        }
    }

    /// Answers call `asked`, which ended as `reply` before: a prompt whose end stayed unclear, as when the server
    /// stopped while it went, counts as taken where it waits on the server or exactly one more user line of its
    /// session has its print now; otherwise it stays unclear and never runs again (F2, F12).
    fn again(&self, asked: Asked, reply: Reply, answer: Answer) {
        let (Reply::Unclear { .. }, Some(session)) = (&reply, asked.session) else {
            return answer(reply);
        };
        let Some(prompted) = self.once.prompt(&asked.key) else {
            return answer(reply);
        };
        let table = Arc::clone(&self.once);
        let once = asked.key.strip_prefix("session:").unwrap_or_default().to_owned();
        self.post(super::queue::Queued::plain(
            Kind::Request(0),
            Box::new(move |book| {
                let waits = super::kept::lock(&book.kept).holds(&once);
                let now = (book.registry.get(SessionId::new(session)))
                    .map(|driver| super::kept::count_prints(driver.thread(), &prompted.print));
                if waits || now == Some(prompted.before + 1) {
                    let taken = taken();
                    table.end(&asked.key, &taken);
                    return answer(taken);
                }
                answer(reply);
            }),
        ));
    }

    /// Every session the server runs, the released ones included, with its agent's id.
    pub(crate) fn session_list(&self, answer: Answer) {
        self.answered(Kind::Request(0), answer, move |book, answer| {
            let running = (book.registry.ids().into_iter()).map(|session| SessionEntry {
                id: session.get(),
                resume: (book.registry.get(session)).and_then(|driver| driver.session_id().map(str::to_string)),
                parked: false,
            });
            let parked = (book.parked.iter()).map(|(session, parked)| SessionEntry {
                id: session.get(),
                resume: parked.session_id(),
                parked: true,
            });
            let mut entries: Vec<SessionEntry> = running.chain(parked).collect();
            entries.sort_unstable_by_key(|entry| entry.id);
            answer.send(Reply::SessionList(entries));
        });
    }
}

/// A call under a client's id, with the session it went to.
struct Asked {
    key: String,
    session: Option<u64>,
}

/// Records how call `key` ended and gives the answer its client hears.
fn ended(table: &Once, key: &str, reply: Reply) -> Reply {
    match reply {
        Reply::Refused { reason } if reason == UNKNOWN => {
            let unclear = Reply::Unclear { reason };
            table.end(key, &unclear);
            unclear
        }
        refused @ Reply::Refused { .. } => {
            table.drop_it(key);
            refused
        }
        reply => {
            table.end(key, &reply);
            reply
        }
    }
}

/// Whether `command` changes the session, so running it twice would differ from running it once.
fn changes(command: &Command) -> bool {
    !matches!(
        command,
        Command::State
            | Command::Subscribe
            | Command::SubscribeAs(_)
            | Command::Take(_)
            | Command::TakeDelta(_)
            | Command::TakeMarked(_)
            | Command::TakeWhole(_)
            | Command::Unsubscribe(_)
            | Command::Thread
            | Command::Offer
            | Command::Settings
            | Command::Delivery(_)
    )
}

/// Whether handle call `call` changes the session or its agent.
fn handle_changes(call: &HandleCall) -> bool {
    !matches!(
        call,
        HandleCall::IsReady
            | HandleCall::IsEnded
            | HandleCall::SessionId
            | HandleCall::RemoteControl
            | HandleCall::Usage
            | HandleCall::TaskOutput(_)
            | HandleCall::HasProcessWork
            | HandleCall::SharesRemote
            | HandleCall::Commands
            | HandleCall::CodexThreads(_)
    )
}

/// Moves the keyed subscriber `followed` to `client`, which took it under its key again, as after a reconnect: the
/// client that held it before no longer ends it when it goes away.
pub(super) fn take_over(
    followers: &mut HashMap<u64, HashSet<(SessionId, SubscriberId)>>,
    client: u64,
    followed: (SessionId, SubscriberId),
) {
    for (other, held) in followers.iter_mut() {
        if *other != client {
            held.remove(&followed);
        }
    }
}

/// Takes the model, effort and mode the session's agent confirmed into the launch it would start again with, and into
/// the start its kept tab keeps over a restart of the server (E433, F9).
pub(super) fn confirm(book: &mut Book, session: SessionId) {
    let (Some(launch), Some(driver)) = (book.launches.get_mut(&session), book.registry.get(session)) else {
        return;
    };
    let settings = (driver.kind() == PathKind::Acp).then(|| driver.settings()).flatten();
    if let (Some(start), Some(hub)) = (
        confirmed(launch, driver.thread(), settings.as_ref()),
        book.hub.upgrade(),
    ) {
        hub.tabs().set_start_of_session(session.get(), start);
    }
}

/// Takes what `thread` and `settings` confirm into `launch`; the start a kept tab keeps of it where that changed it.
fn confirmed(
    launch: &mut PortableLaunch,
    thread: &ide_thread::Thread,
    settings: Option<&ide_thread::Capabilities>,
) -> Option<serde_json::Value> {
    let was = (launch.model.clone(), launch.effort.clone(), launch.choices.mode.clone());
    launch.confirm(thread, settings);
    if was == (launch.model.clone(), launch.effort.clone(), launch.choices.mode.clone()) {
        return None;
    }
    crate::tabs::serve::kept_launch(launch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_whose_end_is_unknown_is_unclear_and_one_that_did_not_run_may_come_again() {
        let table = Once::default();
        assert_eq!(table.begin("a", 0.0), Begun::New);
        let unclear = ended(&table, "a", refused(UNKNOWN));
        assert!(matches!(unclear, Reply::Unclear { .. }));
        assert_eq!(table.begin("a", 0.0), Begun::Ended(Box::new(unclear)));
        assert_eq!(table.begin("b", 0.0), Begun::New);
        assert_eq!(ended(&table, "b", refused("busy")), refused("busy"));
        assert_eq!(table.begin("b", 0.0), Begun::New);
        assert_eq!(ended(&table, "b", Reply::Done), Reply::Done);
        assert_eq!(table.begin("b", 0.0), Begun::Ended(Box::new(Reply::Done)));
    }

    #[test]
    fn only_what_changes_a_session_is_kept() {
        assert!(changes(&Command::Send(ide_session::Prompt::new("x"))));
        assert!(changes(&Command::StopTurn));
        assert!(!changes(&Command::Thread));
        assert!(!changes(&Command::SubscribeAs("k".into())));
        assert!(handle_changes(&HandleCall::SetEffort("high".into())));
        assert!(!handle_changes(&HandleCall::SessionId));
    }

    #[test]
    fn a_subscriber_taken_again_under_its_key_belongs_to_the_client_that_took_it() {
        let followed = (SessionId::new(1), serde_json::from_str::<SubscriberId>("3").unwrap());
        let mut followers: HashMap<u64, HashSet<(SessionId, SubscriberId)>> = HashMap::new();
        followers.entry(1).or_default().insert(followed);
        followers.entry(2).or_default().insert(followed);
        take_over(&mut followers, 2, followed);
        assert!(!followers[&1].contains(&followed));
        assert!(followers[&2].contains(&followed));
    }

    #[test]
    fn a_confirmed_mode_goes_into_the_kept_start_and_an_unchanged_one_writes_nothing() {
        let dir = ide_core::testing::Scratch::new("calls-confirm");
        let mut launch = crate::cloud::snapshot::tests::claude_stand_in(dir.path());
        let mut thread = ide_thread::Thread::new(ide_thread::ThreadId::from("t"), "claude", dir.path());
        assert_eq!(
            confirmed(&mut launch, &thread, None),
            None,
            "nothing the agent confirmed changed"
        );
        thread.apply(ide_thread::Update::Mode("auto".into()));
        let start = confirmed(&mut launch, &thread, None).expect("the kept start changes (F9)");
        let kept: PortableLaunch = serde_json::from_value(start).expect("a launch");
        assert_eq!(kept.choices.mode.as_deref(), Some("auto"));
        assert_eq!(confirmed(&mut launch, &thread, None), None, "written once");
    }
}
