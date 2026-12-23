//! The session calls as clients send them, read from JSON here and answered in it, at most once under an id of the
//! client's own (E424, E428); the server's own calls go to [`Agents`] as they are (E521). Beside them the one list of every session with its
//! agent's id (E430), and the settings a session's agent confirmed, which a released session starts again with (E433).

use std::sync::Arc;

use ide_core::clock::now_ms_f64 as now_ms;
use ide_session::{Command, HandleCall, PortableLaunch, PortablePath, Reply as SessionReply, SessionId, SubscriberId};
use ide_thread::Attachment;
use ide_thread::actor::Actor;
use ide_wire::capability::{ORDERS, TERMINALS};
use ide_wire::session::{self, Verb};
use ide_wire::{Content, Earlier, Event, Refusal, Reply, SessionEntry, refusal};

use super::prompt_handover::Keyed;
use super::queue::Kind;
use super::run_once::{Begun, Clock, Once, TAB_OPENED, TAB_STARTED};
use super::{Agents, Answer, Book, Caller};

/// Where the answer to a client's call goes.
pub(crate) type Told = Box<dyn FnOnce(Reply) + Send>;

/// The answer carrying `value`.
fn answer_of<T: serde::Serialize>(value: &T) -> Reply {
    Reply::Answer(Content::of(value).ok())
}

/// `told` for a call whose reply travels as it is.
fn as_answer<T: serde::Serialize + 'static>(told: Told) -> Answer<T> {
    Box::new(move |answered| {
        told(match answered {
            Ok(reply) => answer_of(&reply),
            Err(why) => Reply::Refused(why),
        });
    })
}

/// `told` for the start of a session.
fn as_started(told: Told) -> Answer<u64> {
    Box::new(move |started| {
        told(match started {
            Ok(session) => Reply::Started { session },
            Err(why) => Reply::Refused(why),
        });
    })
}

/// Reads the session command `command` sends, or says why it does not run.
fn read_command(command: &Content) -> Result<Command, Refusal> {
    let read = command.read_call()?;
    match unreadable(&read) {
        None => Ok(read),
        Some(why) => Err(why),
    }
}

/// The refusal of a call about a session the server does not run.
pub(super) fn gone() -> Refusal {
    Refusal::coded(refusal::GONE, "the server runs no such session")
}

/// The answer to a prompt that went out, as its session gives it.
fn taken() -> Reply {
    answer_of(&SessionReply::Done)
}

impl Agents {
    /// [`Agents::start`] for `caller` under the client's `key`, made by its `clock`: a repeated key starts no second
    /// session.
    pub(crate) fn start_once(&self, caller: Caller, (key, clock): (&str, Clock), launch: &Content, answer: Told) {
        let portable = match launch.read_call::<PortableLaunch>() {
            Ok(portable) => portable,
            Err(why) => return answer(Reply::Refused(why)),
        };
        let bytes = launch.text().len();
        let asked = Asked {
            key: format!("start:{key}"),
            clock,
            urgent: false,
        };
        let here = caller.here;
        self.once(asked, caller.actor, answer, move |agents, answer| {
            agents.run_start_for(here, bytes, portable, as_started(answer));
        });
    }

    /// Runs `command` of a client on session `id` for `caller`.
    pub(crate) fn command_told(&self, caller: Caller, id: u64, command: &Content, answer: Told) {
        match read_command(command) {
            Ok(read) => self.run_command(caller, id, command.text().len(), (read, None), as_answer(answer)),
            Err(why) => answer(Reply::Refused(why)),
        }
    }

    /// Runs `call` of a client on the handle of session `id`.
    pub(crate) fn handle_told(&self, id: u64, call: &Content, answer: Told) {
        match call.read_call() {
            Ok(read) => self.run_handle(id, call.text().len(), read, as_answer(answer)),
            Err(why) => answer(Reply::Refused(why)),
        }
    }

    /// Ends session `id` for the client `by`.
    pub(crate) fn end_told(&self, by: Caller, id: u64, answer: Told) {
        let ended = move |ended: Result<(), Refusal>| answer(ended.map_or_else(Reply::Refused, |()| Reply::Done));
        self.end_by(by, id, Box::new(ended));
    }

    /// The list of sessions for a client.
    pub(crate) fn list_told(&self, answer: Told) {
        self.session_list(Box::new(move |list| {
            answer(list.map_or_else(Reply::Refused, Reply::SessionList))
        }));
    }

    /// [`Agents::command_told`] under the client's id `once`; a command that only reads runs every time. The id alone is
    /// the key, as the session's number changes when the server starts it again (C5, F2); a prompt is kept until its
    /// agent takes it (C1).
    pub(crate) fn command_once(
        &self,
        (caller, id): (Caller, u64),
        command: &Content,
        (once, clock): (&str, Clock),
        answer: Told,
    ) {
        let bytes = command.text().len();
        let command = match read_command(command) {
            Ok(command) => command,
            Err(why) => return answer(Reply::Refused(why)),
        };
        if command.reads() {
            return self.run_command(caller, id, bytes, (command, None), as_answer(answer));
        }
        let key = format!("session:{once}");
        let keyed = matches!(command, Command::Send(_) | Command::Join(_) | Command::Steer(_)).then(|| Keyed {
            key: key.clone(),
            once: Some(key.clone()),
            first: None,
        });
        let asked = Asked {
            key,
            clock,
            urgent: command.is_urgent(),
        };
        self.once(asked, caller.actor.clone(), answer, move |agents, answer| {
            agents.run_command(caller, id, bytes, (command, keyed), as_answer(answer));
        });
    }

    /// [`Agents::handle_told`] for `by` under the client's id `once`; a call that only reads runs every time.
    pub(crate) fn handle_once(
        &self,
        (by, id): (Actor, u64),
        call: &Content,
        (once, clock): (&str, Clock),
        answer: Told,
    ) {
        let bytes = call.text().len();
        let call: HandleCall = match call.read_call() {
            Ok(call) => call,
            Err(why) => return answer(Reply::Refused(why)),
        };
        if call.reads() {
            return self.run_handle(id, bytes, call, as_answer(answer));
        }
        let asked = Asked {
            key: format!("handle:{once}"),
            clock,
            urgent: matches!(call, HandleCall::Release),
        };
        self.once(asked, by, answer, move |agents, answer| {
            agents.run_handle(id, bytes, call, as_answer(answer));
        });
    }

    /// Runs `run` for `by` unless the call `asked` came before, whose answer, or that it still runs, goes to `answer` instead;
    /// a call refused before it ran may come again, one whose end is unknown is answered as unclear.
    fn once(&self, asked: Asked, by: Actor, answer: Told, run: impl FnOnce(&Agents, Told)) {
        self.once_unless(asked, by, &|_| true, answer, run);
    }

    /// [`Agents::once`], where a call whose answer does not hold any more by `holds` runs again.
    fn once_unless(
        &self,
        asked: Asked,
        by: Actor,
        holds: &dyn Fn(&Reply) -> bool,
        answer: Told,
        run: impl FnOnce(&Agents, Told),
    ) {
        let table = Arc::clone(&self.once);
        let begin = || {
            let (now, by) = (now_ms(), Some(by.clone()));
            match asked.urgent {
                true => table.begin_urgent(&asked.key, now, asked.clock, by),
                false => table.begin(&asked.key, now, asked.clock, by),
            }
        };
        let begun = match begin() {
            Begun::Ended(reply) if !holds(&reply) => {
                table.drop_ended(&asked.key, &reply);
                begin()
            }
            begun => begun,
        };
        match begun {
            Begun::Running => answer(Reply::Refused(Refusal::of(refusal::RUNNING))),
            Begun::Ended(reply) => self.again(asked, *reply, answer),
            Begun::Refused(why) => answer(Reply::Refused(why)),
            Begun::New => run(self, Box::new(move |reply| answer(ended(&table, &asked.key, reply)))),
        }
    }

    /// Answers what became of the call `earlier`, which its client sent before by its `clock` and does not send
    /// again (E469); one whose answer does not hold any more by `holds` is to be sent again.
    pub(crate) fn after(&self, earlier: Earlier, clock: Clock, holds: &dyn Fn(&Reply) -> bool, answer: Told) {
        let Earlier { method, once } = earlier;
        let Some(of) = key_of(&method) else {
            return answer(Reply::Refused(Refusal::of(refusal::UNHEARD)));
        };
        let asked = Asked {
            key: format!("{of}:{once}"),
            clock,
            urgent: false,
        };
        match (self.once).look(&asked.key, now_ms(), clock) {
            None | Some(Begun::New) => answer(Reply::Refused(Refusal::of(refusal::UNHEARD))),
            Some(Begun::Running) => answer(Reply::Refused(Refusal::of(refusal::RUNNING))),
            Some(Begun::Ended(reply)) if !holds(&reply) => answer(Reply::Refused(Refusal::of(refusal::UNHEARD))),
            Some(Begun::Ended(reply)) => self.again(asked, *reply, answer),
            Some(Begun::Refused(why)) => answer(Reply::Refused(why)),
        }
    }

    /// Answers call `asked`, which ended as `reply` before: a prompt whose end stayed unclear, as when the server
    /// stopped while it went, counts as taken where it waits on the server or exactly one more user line of its
    /// session has its print now; otherwise it stays unclear and never runs again (F2, F12).
    fn again(&self, asked: Asked, reply: Reply, answer: Told) {
        if !reply.is_refused_as(refusal::UNCLEAR) {
            return answer(reply);
        }
        let Some(prompted) = self.once.prompt(&asked.key) else {
            return answer(reply);
        };
        let table = Arc::clone(&self.once);
        let answer: Answer<Reply> = Box::new(move |now| answer(now.unwrap_or_else(Reply::Refused)));
        self.answered(Kind::Request(0), answer, move |book, answer| {
            let unclear = super::kept_prompts::lock(&book.kept).is_unclear_as(&asked.key, &prompted.print);
            let waits = unclear == Some(false);
            let now = (prompted.session.and_then(|id| book.registry.get(SessionId::new(id))))
                .map(|driver| super::kept_prompts::count_noted(driver.thread(), &prompted.print));
            if waits || unclear.is_none() && now == Some(prompted.before + 1) {
                let taken = taken();
                table.end(&asked.key, &taken);
                return answer.send(taken);
            }
            answer.send(reply);
        });
    }

    /// Runs `run`, which another part of the server carries out, for `by` under the client's id `once` among the calls
    /// of the sort `of`, made by its `clock`; again where the answer it got does not hold any more by `holds`.
    pub(crate) fn elsewhere_once(
        &self,
        by: Actor,
        (of, once, clock): (&str, &str, Clock),
        holds: &dyn Fn(&Reply) -> bool,
        answer: Told,
        run: impl FnOnce(Told),
    ) {
        let asked = Asked {
            key: format!("{of}:{once}"),
            clock,
            urgent: false,
        };
        self.once_unless(asked, by, holds, answer, |_, answer| run(answer));
    }
}

/// What stands before the client's id of a call of `method` among the calls the server remembers, `None` where it
/// remembers none of that method.
fn key_of(method: &str) -> Option<&'static str> {
    if let Some(verb) = Verb::named(method) {
        return Some(key_of_kind(verb.kind));
    }
    match method {
        "session/start" => Some("start"),
        "terminal/open" => Some(TERMINALS),
        "tab/open" => Some(TAB_OPENED),
        "tab/start" => Some(TAB_STARTED),
        _ => (method.strip_prefix(ORDERS))
            .is_some_and(|verb| verb.starts_with('/'))
            .then_some(ORDERS),
    }
}

/// [`key_of`] for the methods of one kind on a session.
pub(crate) fn key_of_kind(kind: session::Kind) -> &'static str {
    match kind {
        session::Kind::Command => "session",
        session::Kind::Agent => "handle",
    }
}

/// The sessions of `book` as the list shows them.
pub(super) fn entries(book: &Book) -> Vec<SessionEntry> {
    let title = |title: &str| Some(title.to_owned()).filter(|title| !title.is_empty());
    let running = (book.registry.ids().into_iter()).map(|session| SessionEntry {
        id: session.get(),
        resume: (book.registry.get(session)).and_then(|driver| driver.session_id().map(str::to_string)),
        title: (book.registry.get(session)).and_then(|driver| title(driver.thread().title())),
        parked: false,
    });
    let parked = (book.sessions.all_parked()).map(|(session, parked)| SessionEntry {
        id: session.get(),
        resume: parked.launch.resume.clone(),
        title: title(parked.title()),
        parked: true,
    });
    let mut entries: Vec<SessionEntry> = running.chain(parked).collect();
    entries.sort_unstable_by_key(|entry| entry.id);
    entries
}

/// Tells the clients where the list of sessions shows something else than they know.
pub(super) fn tell_changes(book: &Book) {
    tell(book, book.listed.look(|| entries(book)));
}

pub(super) fn tell(book: &Book, news: Option<u64>) {
    if let (Some(revision), Some(host)) = (news, book.host.upgrade()) {
        host.connected().broadcast(&Event::SessionsChanged { revision });
    }
}

/// A call under a client's id.
struct Asked {
    key: String,
    /// The clock the id was made by.
    clock: Clock,
    /// Whether it stops or answers something, so it runs even where the server has no room to remember it.
    urgent: bool,
}

/// Records how call `key` ended and gives the answer its client hears.
fn ended(table: &Once, key: &str, reply: Reply) -> Reply {
    match reply {
        Reply::Refused(why) if !why.is(refusal::UNCLEAR) || super::run_once::settles_itself(key) => {
            table.drop_it(key);
            Reply::Refused(why)
        }
        reply => {
            table.end(key, &reply);
            reply
        }
    }
}

/// Why `command` does not run where its message holds an attachment of a newer client: its agent would answer without
/// it.
fn unreadable(command: &Command) -> Option<Refusal> {
    let message = match command {
        Command::Send(prompt) | Command::Join(prompt) => &prompt.message,
        Command::Steer(message) => message,
        _ => return None,
    };
    let unknown = (message.attachments.iter()).any(|attachment| matches!(attachment, Attachment::Unknown(_)));
    unknown.then(|| {
        Refusal::coded(
            refusal::MALFORMED,
            "the server cannot read an attachment of the message",
        )
    })
}

/// Whether `call` needs the agent's process, which a session whose agent rests starts again for it: what changes
/// something, and reads only the agent itself can answer.
pub(super) fn needs_agent(call: &HandleCall) -> bool {
    !call.reads() || matches!(call, HandleCall::Manage { .. } | HandleCall::RefreshContext)
}

/// The subscriber `reply` gave out.
pub(super) fn subscribed(reply: &SessionReply) -> Option<SubscriberId> {
    match reply {
        SessionReply::Opened(opened) => opened.as_ref().map(|opened| opened.subscriber),
        _ => None,
    }
}

/// What a command does to the feeds its client holds.
pub(super) enum FeedCall {
    /// It opens one under a key.
    Opens(String),
    /// It closes the feed of that generation.
    Closes(SubscriberId, u64),
    Nothing,
}

impl FeedCall {
    pub(super) fn of(command: &Command) -> FeedCall {
        match command {
            Command::Open(key) => FeedCall::Opens(key.clone()),
            Command::Close { subscriber, generation } => FeedCall::Closes(*subscriber, *generation),
            _ => FeedCall::Nothing,
        }
    }

    /// Whether it closes a feed of `session` that `client` does not hold or one of an earlier generation, as a session
    /// that started again gives the numbers of its feeds anew, so a late command would end one opened since (E473).
    pub(super) fn is_stale(&self, book: &Book, (client, session): (u64, SessionId)) -> bool {
        let FeedCall::Closes(feed, generation) = self else {
            return false;
        };
        let held = (book.sessions.get(session)).is_some_and(|record| record.holds(client, *feed));
        match book.registry.get(session) {
            Some(driver) => !held || driver.generation() != *generation,
            None => !held && book.sessions.parked(session).is_some(),
        }
    }

    /// Takes in that the command ran for `client` on `session` with `reply`.
    pub(super) fn answered(self, book: &mut Book, (client, session): (u64, SessionId), reply: &SessionReply) {
        if let Some(feed) = subscribed(reply)
            && let Some(record) = book.sessions.get_mut(session)
        {
            record.follow(client, feed);
            if let FeedCall::Opens(key) = &self {
                record.take_over(client, feed);
                super::kept_prompts::lock(&book.kept).follows_as(key, client, session.get());
            }
        }
        super::prompt_handover::told(book, (client, session), reply);
        if let FeedCall::Closes(feed, _) = self {
            if let Some(record) = book.sessions.get_mut(session) {
                record.unfollow(client, feed);
            }
            super::prompt_handover::left(book, client, session);
        }
    }
}

/// Has `command` of `client`, where it reads feeds of `session`, find those it does not hold unknown, as the feed of
/// that number may be another client's.
pub(super) fn only_held(book: &Book, (client, session): (u64, SessionId), command: &mut Command) {
    let Command::Read(asks) = command else { return };
    let record = book.sessions.get(session);
    for ask in asks {
        if record.is_none_or(|record| !record.holds(client, ask.subscriber)) {
            ask.generation = NO_GENERATION;
        }
    }
}

/// A generation no driver has, as they count from 1970.
const NO_GENERATION: u64 = 0;

/// Takes the model, effort and mode the session's agent confirmed into the launch it would start again with, and into
/// the start its kept tab keeps over a restart of the server (E433, F9).
pub(super) fn confirm(book: &mut Book, session: SessionId) {
    let (Some(record), Some(driver)) = (book.sessions.get_mut(session), book.registry.get(session)) else {
        return;
    };
    let settings = (driver.kind().traits().reports_settings)
        .then(|| driver.settings())
        .flatten();
    if let (Some(start), Some(host)) = (
        confirmed(&mut record.launch, driver.thread(), settings.as_ref()),
        book.host.upgrade(),
    ) {
        host.tabs().set_start_of_session(session.get(), start);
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
    kept_launch(launch)
}

/// What the server keeps of `launch` to start it again after a restart: without the client's environment, which may
/// hold secrets, the login shell's of this machine taking its place, and without the thread. Only a launch of an agent
/// the server starts from its name is kept.
pub(crate) fn kept_launch(launch: &PortableLaunch) -> Option<serde_json::Value> {
    let named = matches!(
        launch.path,
        PortablePath::Claude { .. } | PortablePath::Codex { .. } | PortablePath::OpenCode { .. }
    );
    if !named {
        return None;
    }
    let mut kept = launch.clone();
    if !kept.env.is_empty() {
        kept.env.clear();
        kept.there
            .get_or_insert_with(|| (kept.folder.clone(), kept.folder.clone()));
    }
    kept.thread = None;
    kept.resume = None;
    serde_json::to_value(kept).ok()
}

#[cfg(test)]
mod tests {
    use ide_session::manage::ManageCall;
    use ide_wire::Refusal;

    use super::*;

    #[test]
    fn a_call_whose_end_is_unknown_is_unclear_and_one_that_did_not_run_may_come_again() {
        let table = Once::default();
        assert_eq!(table.begin("a", 0.0, Clock::UNKNOWN, None), Begun::New);
        let unclear = ended(&table, "a", Reply::Refused(Refusal::of(refusal::UNCLEAR)));
        assert_eq!(
            table.begin("a", 0.0, Clock::UNKNOWN, None),
            Begun::Ended(Box::new(unclear))
        );
        assert_eq!(table.begin("b", 0.0, Clock::UNKNOWN, None), Begun::New);
        let busy = || Reply::Refused(Refusal::of(refusal::BUSY));
        assert_eq!(ended(&table, "b", busy()), busy());
        assert_eq!(table.begin("b", 0.0, Clock::UNKNOWN, None), Begun::New);
        assert_eq!(ended(&table, "b", Reply::Done), Reply::Done);
        assert_eq!(
            table.begin("b", 0.0, Clock::UNKNOWN, None),
            Begun::Ended(Box::new(Reply::Done))
        );
    }

    #[test]
    fn only_what_changes_a_session_is_kept() {
        assert!(!Command::Send(ide_session::Prompt::new("x")).reads());
        assert!(!Command::StopTurn.reads());
        assert!(Command::Thread.reads());
        assert!(Command::Read(Vec::new()).reads() && Command::Open("k".into()).reads());
        assert!(!HandleCall::SetEffort("high".into()).reads());
        assert!(HandleCall::SessionId.reads());
        assert!(ManageCall::Plugins.reads(), "a list is no work");
        assert!(!ManageCall::MarketRemove("m".into()).reads());
    }

    #[test]
    fn a_list_of_plugins_wakes_a_resting_agent_and_its_flags_do_not() {
        let plugins = serde_json::json!({"manage": {"place": {"folder": "/w"}, "call": "plugins"}});
        let plugins: HandleCall = serde_json::from_value(plugins).unwrap();
        assert!(plugins.reads() && needs_agent(&plugins));
        assert!(needs_agent(&HandleCall::RefreshContext) && needs_agent(&HandleCall::SetEffort("high".into())));
        assert!(!needs_agent(&HandleCall::IsReady) && !needs_agent(&HandleCall::SessionId));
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
