//! How the agents' thread keeps the prompts it answers for until their agents show that they took them (C1, E474,
//! `kept_prompts`): a prompt sent under a call's key is on the disk before its answer leaves, and noted there as handed
//! over before it goes. Where the agent or the server ended first, the conversation's next start finds out what became
//! of it: what never went or what Claude Code's record does not name goes out in its order, and what nobody can tell is
//! told in the thread and never sent again by itself.

use std::sync::{Arc, Weak};
use std::time::{Duration, Instant, SystemTime};

use ide_core::LockRepairing;
use ide_core::explain::Explained;
use ide_process::{ProcessId, Supervisor};
use ide_session::{
    Acceptance, Command, Delivery, Driver, PathKind, PortableLaunch, Prompt, Reply as SessionReply, SessionId, TurnId,
};
use ide_thread::actor::{self, Actor};
use ide_thread::{EntryKind, InfoLevel, Lane, Notice, Update, UserMessage};
use ide_wire::Refusal;
use splat_i18n::{t, tf};

use super::kept_prompts::{self, Due, Place, Process, Stand};
use super::queue::Kind;
use super::run_once::Prompted;
use super::{Agents, Answer, Book, Caller};
use crate::hub::Hub;

mod handed_back;

pub(super) use handed_back::{came_back, gone, left, settled, told};

/// The key a prompt is kept under: that of the call in the table of the calls sent once, which `once` then has too, or
/// the iPhone's id of its command. No two clients share one, as the first has its sort in front.
pub(crate) struct Keyed {
    pub(crate) key: String,
    pub(crate) once: Option<String>,
    /// For the first prompt of a session the server just started, what notes it on the disk before it goes.
    pub(crate) first: Option<Note>,
}

/// Notes on the disk what the thread a prompt goes to was like before it; false when it could not, so the prompt must
/// not go.
pub(crate) type Note = Box<dyn FnOnce(&ide_thread::Thread) -> bool + Send>;

/// How long a prompt without a tab waits over restarts for a client to come back to its conversation before another
/// session tells of it.
const GIVEN_UP: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// How long a start waits for the agents a crashed server left to be gone, which the server ends at its own start.
const LEFT_BEHIND: Duration = Duration::from_secs(12);

impl Agents {
    /// Keeps the prompts that wait for their agent in `dir` from now on, and lets those an earlier run kept go out
    /// once their tabs started again, which `gate` counts as work under way.
    pub(crate) fn keep_prompts_in(&self, dir: std::path::PathBuf, gate: &crate::restart_gate::Gate) {
        let places = {
            let mut kept = super::kept_prompts::lock(&self.kept);
            kept.keep_in(dir);
            if let Some(hub) = self.hub.upgrade() {
                if let Some(before) = SystemTime::now().checked_sub(GIVEN_UP) {
                    kept.give_up(before, |tab| hub.tabs().tab(tab).is_some());
                }
                for (key, prompt) in kept.prompts() {
                    crate::cloud::prompt_lines::note_waiting(&hub, key, prompt);
                }
            }
            kept.places()
        };
        if places.is_empty() {
            return;
        }
        let (hub, admitted) = (self.hub.clone(), gate.enter());
        let spawned = std::thread::Builder::new()
            .name("server-prompts-resume".into())
            .spawn(move || {
                resume(&hub, places);
                drop(admitted);
            });
        match spawned {
            Ok(thread) => *self.resuming.lock_repairing("the resume of waiting prompts", |_| {}) = Some(thread),
            Err(error) => ide_core::diag::report("server", format!("no thread to send the waiting prompts: {error}")),
        }
    }

    /// Waits until the tabs whose prompts waited over a restart started.
    #[cfg(test)]
    pub(crate) fn resumed(&self) {
        let thread = self
            .resuming
            .lock_repairing("the resume of waiting prompts", |_| {})
            .take();
        if let Some(thread) = thread {
            let _ = thread.join();
        }
    }

    /// Sends `prompt` of `actor` to session `id` under the iPhone's command `key`, into the turn that runs where its
    /// agent takes it there, else kept until its agent takes it.
    pub(crate) fn send_keyed(&self, id: u64, prompt: Prompt, (key, actor): (&str, &Actor), answer: Answer) {
        let bytes = prompt.message.text.len();
        let keyed = Keyed {
            key: key.to_owned(),
            once: None,
            first: None,
        };
        let command = (Command::Join(prompt), Some(keyed));
        self.run_command(Caller::server(actor), id, bytes, command, answer);
    }

    /// Sends `prompt` of `actor`, the first of session `id`, under the iPhone's command `key` once `note` noted it:
    /// where the session does not take prompts yet, the prompt is on the disk before its note, so a restart at any point either
    /// finds neither, and the command runs again, or sends the prompt itself.
    pub(crate) fn send_first(&self, id: u64, prompt: Prompt, (key, note, actor): (&str, Note, &Actor), answer: Answer) {
        let bytes = prompt.message.text.len();
        let keyed = Keyed {
            key: key.to_owned(),
            once: None,
            first: Some(note),
        };
        let command = (Command::Send(prompt), Some(keyed));
        self.run_command(Caller::server(actor), id, bytes, command, answer);
    }

    /// Whether the server keeps the prompt of call `key`, which waits, goes out, is found out about or stayed unclear.
    pub(crate) fn holds_prompt(&self, key: &str) -> bool {
        let kept = kept_prompts::lock(&self.kept);
        kept.holds(key) || kept.is_unclear(key)
    }

    /// Lets go of the prompts for `place`, whose tab the user closed.
    pub(crate) fn close_prompts(&self, place: &Place) {
        kept_prompts::lock(&self.kept).closed(place);
    }

    /// The session the prompt of call `key` waits in now.
    #[cfg(test)]
    pub(crate) fn prompt_queued_in(&self, key: &str) -> Option<u64> {
        kept_prompts::lock(&self.kept).queued_in(key)
    }

    /// Takes up the kept prompts for `place` in session `session`, which runs it now, before any call after this one;
    /// the returned end closes once that is done.
    pub(crate) fn requeue(&self, session: u64, place: Place) -> std::sync::mpsc::Receiver<()> {
        let (tell, done) = std::sync::mpsc::channel::<()>();
        self.post(super::queue::Queued::plain(
            Kind::Internal,
            Box::new(move |book| {
                requeue(book, SessionId::new(session), &place);
                drop(tell);
            }),
        ));
        done
    }
}

/// Starts each kept tab whose prompts wait and sends them; a place without a tab waits for a client to start its
/// conversation.
fn resume(hub: &Weak<Hub>, places: Vec<(Place, Vec<Process>)>) {
    let until = Instant::now() + LEFT_BEHIND;
    for (place, agents) in places {
        // An agent the crash left may still write what tells whether it took the prompt.
        while agents.iter().any(|agent| agent.runs()) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        let Some(hub) = hub.upgrade() else {
            return;
        };
        let Some(tab) = tab_of(&hub, &place) else {
            continue;
        };
        match crate::tabs::serve::start(&hub, &tab, None, &Actor::of(actor::SERVER)) {
            Ok(opened) => {
                if let Some(session) = opened.session {
                    let _ = hub.agents().requeue(session, place).recv();
                }
            }
            Err(why) => ide_core::diag::report(
                "server",
                format!("a tab with waiting prompts did not start: {}", why.reason()),
            ),
        }
    }
}

/// The kept tab prompts for `place` go to.
fn tab_of(hub: &Hub, place: &Place) -> Option<String> {
    let kept = hub.tabs().kept();
    let mut tabs = kept.workspaces.iter().flat_map(|workspace| workspace.tabs.iter());
    tabs.find(|tab| {
        !tab.id.is_empty()
            && (place.tab.as_deref() == Some(tab.id.as_str())
                || place
                    .conversation
                    .as_deref()
                    .is_some_and(|c| tab.conversation() == Some(c)))
    })
    .map(|tab| tab.id.clone())
}

/// Where a session started from `launch` goes: the conversation it resumes or begins, and the thread it goes on.
pub(super) fn place_of(launch: &PortableLaunch) -> Place {
    Place {
        conversation: launch.resume.clone().or_else(|| launch.session_id.clone()),
        tab: None,
        thread: launch.thread.as_ref().map(|thread| thread.id().to_string()),
    }
}

/// Takes up the kept prompts for `place` in `session`, which runs it again, in their order.
pub(super) fn requeue(book: &mut Book, session: SessionId, place: &Place) {
    let due = kept_prompts::lock(&book.kept).due(place);
    let hub = book.hub.upgrade();
    for due in due {
        let Some(driver) = book.registry.get_mut(session) else {
            return;
        };
        match judged(driver, &due) {
            Stand::Taken => kept_prompts::lock(&book.kept).forget(&due.key),
            Stand::Absent | Stand::Waits => {
                if let Some(hub) = &hub {
                    let print = kept_prompts::print(&due.prompt.message);
                    (hub.companion().prompted()).note(&due.key, session.get(), &print, driver.thread());
                }
                let turn = driver.upcoming_turn();
                kept_prompts::lock(&book.kept).queued(&due.key, Some((session.get(), turn)));
                if let Err(error) = driver.send(due.prompt) {
                    ide_core::diag::report("server", format!("a waiting prompt did not go yet: {error}"));
                    kept_prompts::lock(&book.kept).queued(&due.key, None);
                    return;
                }
            }
            _ => {
                let text = match due.damaged {
                    true => ide_session::words::unclear_prompt().to_owned(),
                    false => unclear(&due.prompt.message),
                };
                driver.tell(vec![notice(&unclear_key(&due.key), text)]);
                kept_prompts::lock(&book.kept).unclear(&due.key, session.get());
            }
        }
    }
}

/// What became of the kept prompt `due` while its conversation did not run: one that never went can go, and of one
/// that did, only Claude Code's record tells, once the agent that had it is gone.
fn judged(driver: &Driver, due: &Due) -> Stand {
    if due.unclear {
        return Stand::Unclear;
    }
    let Some(handed) = &due.handed else {
        return Stand::Waits;
    };
    let gone = handed.agent.is_some_and(|agent| !agent.runs());
    let named = (driver.kind() == PathKind::Claude && gone)
        .then(|| due.conversation.as_deref().zip(due.prompt.message.goes_as()))
        .flatten();
    let recorded =
        named.and_then(|(conversation, id)| ide_session::history::recorded(driver, conversation, id, handed.at));
    match recorded {
        Some(true) => Stand::Taken,
        Some(false) => Stand::Absent,
        None => Stand::Unclear,
    }
}

/// The words for `message`, of which nobody can tell whether its agent took it.
fn unclear(message: &UserMessage) -> String {
    let shown = crate::cloud::view::shown_user_text(&message.text, message.attachments.len());
    tf(
        "Ob der Agent diese Nachricht noch annahm, ist unklar. Sieh im Verlauf nach, bevor du sie noch einmal sendest: {}",
        &[&shown],
    )
}

fn unclear_key(key: &str) -> String {
    format!("unclear-{key}")
}

fn notice(key: &str, text: String) -> Update {
    Update::Put {
        lane: Lane::Main,
        key: Some(key.to_owned()),
        at: std::time::SystemTime::now(),
        entry: EntryKind::Notice(Notice::Info {
            level: InfoLevel::Warning,
            text,
        }),
    }
}

/// Has the driver of `session` note each kept prompt on the disk right before it goes to the agent, and ask whether its
/// folder is still trusted before its agent starts again.
pub(super) fn gate(book: &mut Book, session: SessionId) {
    let kept = Arc::clone(&book.kept);
    let trust = (book.launches.get(&session)).map(|launch| {
        let vouched = book.vouched.contains(&session);
        super::trust::gate(book.hub.clone(), launch.folder.clone(), vouched)
    });
    if let Some(driver) = book.registry.get_mut(session) {
        runs_as(&mut kept_prompts::lock(&kept), session, driver);
        if let Some(trust) = trust {
            driver.gate_trust(trust);
        }
        driver.gate_prompts(Box::new(move |turn| {
            (kept_prompts::lock(&kept).hand(session.get(), turn)).map_err(|why| Explained(why.to_owned()))
        }));
    }
}

/// The message `command` hands the agent, if it does.
fn message_of(command: &mut Command) -> Option<&mut UserMessage> {
    match command {
        Command::Send(prompt) | Command::Join(prompt) => Some(&mut prompt.message),
        Command::Steer(message) => Some(message),
        _ => None,
    }
}

/// Answers for the prompt `command` of `keyed` before it goes to `session` for `client`: notes how many user lines had
/// its print, so a restart tells whether it arrived (F2), and gives it the id its agent records it by. A first prompt
/// that has to wait is on the disk before its note; why it must not go where the server cannot answer for it.
pub(super) fn before(
    book: &mut Book,
    (client, session): (u64, SessionId),
    keyed: Keyed,
    command: &mut Command,
) -> Result<String, Refusal> {
    let place = place_in(book, session);
    let returned = matches!(command, Command::Send(_) | Command::Join(_)) && client != crate::cloud::state::CLIENT;
    let Some(message) = message_of(command) else {
        return Ok(keyed.key);
    };
    let (Some(driver), Some(hub)) = (book.registry.get_mut(session), book.hub.upgrade()) else {
        return Ok(keyed.key);
    };
    if let Some(once) = &keyed.once {
        let print = kept_prompts::noted_print(kept_prompts::print(message));
        let before = kept_prompts::count_noted(driver.thread(), &print);
        hub.agents().once.note_prompt(
            once,
            Prompted {
                print,
                before,
                session: Some(session.get()),
            },
        );
    }
    if client == crate::cloud::state::CLIENT {
        let print = kept_prompts::print(message);
        (hub.companion().prompted()).note(&keyed.key, session.get(), &print, driver.thread());
    }
    if let Some(id) = driver.prompt_id() {
        message.go_as(&id);
    }
    let prompt = match command {
        Command::Send(prompt) | Command::Join(prompt) => prompt.clone(),
        Command::Steer(message) => Prompt {
            message: message.clone(),
            ..Prompt::default()
        },
        _ => return Ok(keyed.key),
    };
    let queued = (session.get(), driver.upcoming_turn());
    runs_as(&mut kept_prompts::lock(&book.kept), session, driver);
    if kept_prompts::lock(&book.kept).is_unclear(&keyed.key) {
        driver.tell(vec![Update::Remove {
            key: unclear_key(&keyed.key),
        }]);
    }
    kept_prompts::lock(&book.kept).add(&keyed.key, place, &prompt, (Some(queued), returned.then_some(client)))?;
    let Some(note) = keyed.first else {
        return Ok(keyed.key);
    };
    // Only a prompt that cannot go out at once is kept ahead, as one whose note is there but that never went is found
    // missing by its session's thread.
    if !driver.is_ready() && !driver.is_ended() {
        kept_prompts::lock(&book.kept).write(&keyed.key)?;
    }
    if !note(driver.thread()) {
        kept_prompts::lock(&book.kept).forget(&keyed.key);
        return Err(kept_prompts::unkept());
    }
    Ok(keyed.key)
}

/// Where session `session` would start again: its conversation, the tab it runs behind and its thread.
pub(super) fn place_in(book: &Book, session: SessionId) -> Place {
    let driver = book.registry.get(session);
    let conversation = driver
        .and_then(|driver| driver.session_id().map(str::to_owned))
        .or_else(|| {
            let launch = book.launches.get(&session)?;
            launch.resume.clone().or_else(|| launch.session_id.clone())
        });
    let tab = book.hub.upgrade().and_then(|hub| {
        let kept = hub.tabs().kept();
        let mut tabs = kept.workspaces.iter().flat_map(|workspace| workspace.tabs.iter());
        tabs.find(|tab| !tab.id.is_empty() && tab.session == Some(session.get()))
            .map(|tab| tab.id.clone())
    });
    Place {
        conversation,
        tab,
        thread: driver.map(|driver| driver.thread().id().to_string()),
    }
}

/// Has the prompt of call `key` on the disk where `reply` says that `session` took it and it did not go at once; one
/// the server cannot keep is taken back and refused as not run, with why (E477).
pub(super) fn keep(
    book: &mut Book,
    session: SessionId,
    key: &str,
    reply: Option<SessionReply>,
) -> Result<Option<SessionReply>, Refusal> {
    let driver = book.registry.get_mut(session);
    let turn = match (&reply, &driver) {
        (Some(SessionReply::Sent(Ok(turn))), _) => Some(*turn),
        (Some(SessionReply::Steered(Ok(_))), Some(driver)) => driver.steered(),
        _ => None,
    };
    let (Some(turn), Some(driver)) = (turn, driver) else {
        kept_prompts::lock(&book.kept).forget(key);
        return Ok(reply);
    };
    let mut kept = kept_prompts::lock(&book.kept);
    kept.queued_as(key, (session.get(), turn));
    match kept.write(key) {
        Err(why) if driver.withdraw(turn).is_some() => Err(why),
        _ => Ok(reply),
    }
}

/// Where the prompt of `turn` stands in `driver`'s session.
fn stand(driver: &Driver, turn: TurnId) -> Stand {
    match driver.acceptance(turn) {
        Some(Acceptance::Open) => Stand::Open,
        Some(Acceptance::Taken) => Stand::Taken,
        Some(Acceptance::Refused) => Stand::Over,
        Some(Acceptance::Unclear) => Stand::Unclear,
        Some(Acceptance::Absent) => Stand::Absent,
        None if driver.delivery(turn) != Delivery::Waiting => Stand::Over,
        None if driver.turn() == Some(turn) => Stand::Goes,
        None => Stand::Waits,
    }
}

/// Takes in where the kept prompts of `session` stand after a flush.
pub(super) fn heard(book: &mut Book, session: SessionId) {
    let Some(driver) = book.registry.get(session) else {
        return;
    };
    if driver.is_ended() {
        let followers = &book.followers;
        let follows = |client| handed_back::follows(followers, client, session);
        let open = kept_prompts::lock(&book.kept).gone(session.get(), |turn| stand(driver, turn), follows);
        return if open {
            tell_open(book, session)
        };
    }
    let mut kept = kept_prompts::lock(&book.kept);
    runs_as(&mut kept, session, driver);
    if let Some(conversation) = driver.session_id() {
        kept.named(session.get(), conversation);
    }
    kept.heard(session.get(), |turn| stand(driver, turn));
}

/// Notes the process of the agent of `session`, which a prompt handed to it names on the disk.
fn runs_as(kept: &mut kept_prompts::Kept, session: SessionId, driver: &Driver) {
    if let Some(id) = driver.handle().and_then(|handle| handle.process_id()) {
        kept.runs_as(session.get(), id, || process_of(id));
    }
}

/// The process the supervisor knows as `id`.
fn process_of(id: ProcessId) -> Option<Process> {
    let running = Supervisor::global().running();
    Process::of(running.iter().find(|info| info.id == id)?.pid)
}

fn tell_open(book: &mut Book, session: SessionId) {
    let text = t(
        "Der Agent endete, bevor er die letzte Nachricht bestätigte. Geht die Unterhaltung weiter, prüft der Server zuerst, ob die Nachricht ankam.",
    );
    if let Some(driver) = book.registry.get_mut(session) {
        driver.tell(vec![notice("unsettled-prompt", text.to_owned())]);
    }
}

/// Keeps the prompts of `session`, which the server lets go of without the user, until its conversation runs again.
pub(super) fn released(book: &mut Book, session: SessionId) {
    if let Some(driver) = book.registry.get(session) {
        kept_prompts::lock(&book.kept).gone(session.get(), |turn| stand(driver, turn), |_| false);
    }
}

#[cfg(test)]
mod tests;
