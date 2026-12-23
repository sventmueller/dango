//! Which user line of a server session each iPhone prompt became (E409): a prompt notes the user lines its session had
//! before it went, and the first new user line with its text and its images' bytes is its line, which then names the
//! command; two such lines leave it open (C20). A prompt whose outcome stayed unclear (E412, E416) is reconciled against its
//! session's thread when the iPhone asks again under its id, by one way at a time (C3): arrived, still on its way, or
//! provably not there, in which case it runs now; a session that does not run is read from its transcript (C4, F6).

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use ide_companion::{Action, COMMAND_LIFETIME_MS, Command, Role, Status, ThreadView};
use ide_core::LockRepairing;
use ide_session::{Command as SessionCommand, Delivery, Reply as SessionReply, TurnId};
use ide_thread::{Attachment, EntryKind, Lane, Thread, UserMessage};

use super::Host;
use super::commands::Handled;
use super::ids::Ids;
use super::run_once::{Noted, Once};
use crate::sessions::{self, Agent};
use ide_core::clock::now_ms_f64 as now_ms;

/// How many turns back a reconcile looks for a prompt still waiting in its session.
const TURNS: u64 = 256;

/// A prompt handed to an agent session whose line has not been found yet.
struct Pending {
    agent: u64,
    /// Its text with its images' bytes, as [`crate::agents::print`] tells user messages apart.
    print: String,
    /// The user lines the session had before the prompt went.
    known: HashSet<u64>,
    sent: f64,
    /// Its place among the prompts noted, which go to their session in that order.
    order: u64,
}

#[derive(Default)]
struct Book {
    pending: HashMap<String, Pending>,
    /// How many prompts were noted.
    noted: u64,
    /// The command each claimed user line came from, by agent session and line.
    lines: HashMap<(u64, u64), String>,
}

/// The prompts of the iPhone handed to the server's sessions and the lines they became.
#[derive(Default)]
pub(crate) struct Prompted {
    book: Mutex<Book>,
}

/// What a reconcile of an unclear prompt found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reconciled {
    /// Its line is in the thread.
    Arrived,
    /// A turn runs or a prompt waits in the session or on the server, so it may still go out.
    Busy,
    /// The session is idle without its line: it did not arrive and runs now.
    Absent,
    /// Only its text could tell, and more than one line or an unknown number of earlier ones has it: it stays unclear,
    /// so nothing counts as arrived that may not have.
    Ambiguous,
    /// Its session's thread cannot be read, so it stays unclear rather than run again.
    Unknown,
}

/// What to do with a command that came again under its id.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Again {
    /// Answer it so.
    Answer(Box<Handled>),
    /// It did not arrive: run it now.
    Run,
    /// Another way reconciles it now; wait for that.
    Busy,
}

impl Prompted {
    /// Each change is one map operation, so a panic leaves nothing half done.
    fn lock(&self) -> std::sync::MutexGuard<'_, Book> {
        self.book.lock_repairing("the prompts the iPhone sent", |_| {})
    }

    /// Notes prompt `print` of command `command` before it goes to agent session `agent` of `thread`; a session the prompt
    /// itself started, or one that takes it up after a restart, notes it when it has its thread (E490).
    pub(crate) fn note(&self, command: &str, agent: u64, print: &str, thread: &Thread) {
        let now = now_ms();
        let mut book = self.lock();
        book.pending
            .retain(|_, pending| now - pending.sent <= COMMAND_LIFETIME_MS);
        let known = user_messages(thread).map(|(id, _)| id).collect();
        book.noted += 1;
        let order = book.noted;
        book.pending.insert(
            command.to_owned(),
            Pending {
                agent,
                print: print.to_owned(),
                known,
                sent: now,
                order,
            },
        );
    }

    fn forget(&self, command: &str) {
        self.lock().pending.remove(command);
    }

    /// Names the command at each user line of `view`, which shows `thread` of agent session `agent`, that came from
    /// one, claiming the lines of prompts that newly arrived: prompts with the same print take theirs in the order they
    /// went, and where more new lines could be theirs than they are, they stay open.
    pub(crate) fn name_lines(&self, agent: u64, thread: &Thread, view: &mut ThreadView) {
        let mut book = self.lock();
        let Book { pending, lines, .. } = &mut *book;
        let mut arrived = Vec::new();
        let mut waiting: Vec<_> = (pending.iter()).filter(|(_, prompt)| prompt.agent == agent).collect();
        if !waiting.is_empty() {
            let unclaimed: Vec<(u64, String)> = (user_messages(thread))
                .filter(|(id, _)| !lines.contains_key(&(agent, *id)))
                .map(|(id, message)| (id, crate::agents::print(message)))
                .collect();
            waiting.sort_by(|(_, a), (_, b)| (&a.print, a.order).cmp(&(&b.print, b.order)));
            for same in waiting.chunk_by(|(_, a), (_, b)| a.print == b.print) {
                arrived.extend(claimed(same, &unclaimed));
            }
        }
        for (command, line) in arrived {
            lines.insert((agent, line), command.clone());
            pending.remove(&command);
        }
        for line in view.lines.iter_mut().filter(|line| line.role == Role::User) {
            if let Some(command) = lines.get(&(agent, line.id)) {
                line.command = Some(command.clone());
            }
        }
    }

    /// Whether the server still knows which lines a session had before command `command` went.
    fn knows(&self, command: &str) -> bool {
        self.lock().pending.contains_key(command)
    }

    /// [`Self::knows`] of agent session `agent`, as what an ended session had tells nothing of the one after it.
    fn knows_in(&self, command: &str, agent: u64) -> bool {
        (self.lock().pending.get(command)).is_some_and(|pending| pending.agent == agent)
    }
}

/// The lines of `unclaimed` that `same`, prompts with one print in the order they went, became; none where one is left
/// over that could be theirs too (C20).
fn claimed(same: &[(&String, &Pending)], unclaimed: &[(u64, String)]) -> Vec<(String, u64)> {
    let Some((_, first)) = same.first() else {
        return Vec::new();
    };
    let mut free: Vec<u64> = (unclaimed.iter())
        .filter(|(_, print)| *print == first.print)
        .map(|(id, _)| *id)
        .collect();
    let mut found = Vec::new();
    for (command, prompt) in same {
        if let Some(at) = free.iter().position(|id| !prompt.known.contains(id)) {
            found.push(((*command).clone(), free.remove(at)));
        }
    }
    let left = |id: &u64| same.iter().any(|(_, prompt)| !prompt.known.contains(id));
    if free.iter().any(left) { Vec::new() } else { found }
}

/// What the user messages of `thread` say of a prompt noted as `noted` when it went, `shown` as `view` shows it:
/// exactly one new message with its print is its line, more leave it open, and so does a new line that only shows as
/// it, as its images might have been read back otherwise; `None` where none came. A prompt noted before its print was
/// kept is judged by its shown line alone.
fn counted(thread: &Thread, view: &ThreadView, shown: &str, noted: &Noted) -> Option<Reconciled> {
    let shown_new = by_text(view, shown, noted.shown);
    let (Some(print), Some(before)) = (&noted.print, noted.printed) else {
        return shown_new;
    };
    let now = crate::agents::count_prints(thread, print);
    match now {
        now if now == before + 1 => Some(Reconciled::Arrived),
        now if now > before + 1 => Some(Reconciled::Ambiguous),
        _ => shown_new.map(|_| Reconciled::Ambiguous),
    }
}

/// What the user lines of `view` with `print` say of a prompt where only its print can tell, as after a restart,
/// with `before` of them when it went: one more is its line, more than that or an unknown count leave it open; `None`
/// where none came.
fn by_text(view: &ThreadView, print: &str, before: Option<usize>) -> Option<Reconciled> {
    let now = with_text(view, print);
    match before {
        Some(before) if now == before + 1 => Some(Reconciled::Arrived),
        Some(before) if now > before + 1 => Some(Reconciled::Ambiguous),
        None if now > 0 => Some(Reconciled::Ambiguous),
        _ => None,
    }
}

/// How many user lines of `view` show `print`, whichever command they name, as a restart forgets the names.
fn with_text(view: &ThreadView, print: &str) -> usize {
    user_lines(view).filter(|line| line.text.trim() == print.trim()).count()
}

fn user_messages(thread: &Thread) -> impl Iterator<Item = (u64, &UserMessage)> {
    (thread.entries(&Lane::Main).iter()).filter_map(|entry| match &entry.kind {
        EntryKind::UserMessage(message) => Some((entry.id.get(), message)),
        _ => None,
    })
}

fn user_lines(view: &ThreadView) -> impl Iterator<Item = &ide_companion::Line> {
    view.lines.iter().filter(|line| line.role == Role::User)
}

/// The line prompt `action` shows as, its images counted; `None` for another action.
fn print_of(action: &Action) -> Option<String> {
    let Action::Prompt { text, images, .. } = action else {
        return None;
    };
    Some(super::view::shown_user_text(text, images.len()).trim().to_owned())
}

/// The agent session prompt `action` goes to, if it is one of the server's that runs.
fn target<'a>(hub: &dyn Host, ids: &Ids, agents: &'a [Agent], action: &Action) -> Option<&'a Agent> {
    let Action::Prompt { session, .. } = action else {
        return None;
    };
    let resolved = super::names::resolve(hub, ids, agents, session);
    let id = ids.agent_of(&resolved)?;
    agents.iter().find(|agent| agent.id == id)
}

/// Carries out prompt `action` of command `command` with `carry`, its `images` fetched, noting on the disk first what
/// the lines of its session were like, so the line it becomes names the command and a reconcile after a restart can
/// count it (F8); a prompt whose note was not written does not go. Other actions just run.
pub(crate) fn noting(
    hub: &dyn Host,
    ids: &Ids,
    agents: &[Agent],
    (command, action, images): (&str, &Action, &[Attachment]),
    carry: impl FnOnce() -> Handled,
) -> Handled {
    let Action::Prompt { text, session, .. } = action else {
        return carry();
    };
    let agent = target(hub, ids, agents, action);
    let read = match agent {
        Some(agent) => super::saved::transcript_of(hub, agent),
        None => super::saved::Saved::whole(hub, ids, agents, session).map(|(thread, _)| thread),
    };
    let thread = read.as_ref().or(agent.map(|agent| &agent.thread));
    let Some(print) = note_first(hub.companion().once(), command, thread, (text, images)) else {
        return Handled::NotRun(super::run_once::unkept());
    };
    let prompted = hub.companion().prompted();
    if let Some(agent) = agent {
        prompted.note(command, agent.id, &print, &agent.thread);
    }
    let handled = carry();
    if matches!(handled, Handled::Refused(_) | Handled::NotRun(_)) {
        prompted.forget(command);
    }
    handled
}

/// Notes on the disk how many lines of `thread`, the whole thread its session had where known, showed prompt `text`
/// with `images` of command `command` before it goes, so a reconcile after a restart can count it and one without a
/// note knows it never went (F8); its print, `None` when the note could not be written, so it must not go.
pub(crate) fn note_first(
    once: &Once,
    command: &str,
    thread: Option<&Thread>,
    (text, images): (&str, &[Attachment]),
) -> Option<String> {
    let print = crate::agents::print_of(text, images);
    let shown = super::view::shown_user_text(text, images.len());
    let noted = match thread {
        Some(thread) => Noted {
            shown: Some(with_text(&super::view::view("", "", thread), &shown)),
            printed: Some(crate::agents::count_prints(thread, &print)),
            print: Some(print.clone()),
            promised: false,
        },
        None => Noted {
            print: Some(print.clone()),
            ..Noted::default()
        },
    };
    match once.note_matching(command, noted) {
        Ok(()) => Some(print),
        Err(error) => {
            ide_core::diag::report(
                "server",
                format!("an iPhone prompt was not noted, so it does not go: {error}"),
            );
            None
        }
    }
}

/// Notes `prompt` of command `command`, which waits on the disk, where the server stopped before its note: a first
/// prompt is kept before it is noted, and without a note the command would run again beside the kept prompt (E455).
pub(crate) fn note_waiting(once: &Once, command: &str, prompt: &ide_session::Prompt) {
    if !once.matching(command).none_went() {
        return;
    }
    let empty = Thread::new(ide_thread::ThreadId::from(command), "", "");
    let message = &prompt.message;
    let _ = note_first(once, command, Some(&empty), (&message.text, &message.attachments));
}

/// What became of prompt `action` of command `command`, whose outcome stayed unclear.
pub(crate) fn reconcile(hub: &dyn Host, ids: &Ids, command: &str, action: &Action) -> Reconciled {
    if hub.agents().holds_prompt(command) {
        return Reconciled::Busy;
    }
    let Some(agents) = sessions::running(hub.agents()) else {
        return Reconciled::Busy;
    };
    let Some(shown) = print_of(action) else {
        return Reconciled::Unknown;
    };
    let noted = hub.companion().once().matching(command);
    if noted.none_went() && !hub.companion().prompted().knows(command) {
        return Reconciled::Absent;
    }
    let Some(agent) = target(hub, ids, &agents, action) else {
        return stopped(hub, ids, &agents, action, (&shown, &noted));
    };
    let knows = hub.companion().prompted().knows_in(command, agent.id);
    let view = super::threads::thread_view(hub, ids, agent);
    if user_lines(&view).any(|line| line.command.as_deref() == Some(command)) {
        return Reconciled::Arrived;
    }
    let busy = matches!(view.status, Status::Running | Status::Waiting) || waits(hub, agent.id);
    if !knows {
        return unnoted(hub, agent, (&view, busy), (&shown, &noted));
    }
    if busy { Reconciled::Busy } else { Reconciled::Absent }
}

/// What running agent session `agent`, `busy` or not and shown as `view`, says of a prompt `shown` so and noted as
/// `noted` whose lines before this run of the server did not note, as after a restart: a resumed session's live thread
/// lacks the lines of earlier runs, so only its whole transcript proves the prompt missing, and without one it stays
/// unknown rather than run twice.
fn unnoted(
    hub: &dyn Host,
    agent: &Agent,
    (view, busy): (&ThreadView, bool),
    (shown, noted): (&str, &Noted),
) -> Reconciled {
    let whole = super::saved::transcript_of(hub, agent);
    let found = match &whole {
        Some(thread) => counted(thread, &super::view::view("", "", thread), shown, noted),
        None => counted(&agent.thread, view, shown, noted),
    };
    match (found, whole) {
        (Some(found), _) => found,
        _ if busy => Reconciled::Busy,
        (None, Some(_)) => Reconciled::Absent,
        (None, None) => Reconciled::Unknown,
    }
}

/// What the transcript of the tab prompt `action` went to says while no session runs it: its line arrived, two could
/// be it, or none with its print came, which proves it missing; without a transcript it stays unknown.
fn stopped(hub: &dyn Host, ids: &Ids, agents: &[Agent], action: &Action, (shown, noted): (&str, &Noted)) -> Reconciled {
    let Action::Prompt { session, .. } = action else {
        return Reconciled::Unknown;
    };
    let whole = super::saved::Saved::whole(hub, ids, agents, session);
    judged(whole.as_ref().map(|(thread, view)| (thread, view)), shown, noted)
}

/// What the whole thread of a tab nothing runs in says of a prompt `shown` so and noted as `noted` when it went: no new
/// line that could be it proves it missing; no thread proves nothing.
fn judged(whole: Option<(&Thread, &ThreadView)>, shown: &str, noted: &Noted) -> Reconciled {
    let Some((thread, view)) = whole else {
        return Reconciled::Unknown;
    };
    counted(thread, view, shown, noted).unwrap_or(Reconciled::Absent)
}

/// Whether a prompt waits in agent session `agent` for its turn.
fn waits(hub: &dyn Host, agent: u64) -> bool {
    (1..=TURNS)
        .map(|turn| {
            let turn: Option<TurnId> = serde_json::from_str(&turn.to_string()).ok();
            turn.and_then(|turn| sessions::command(hub.agents(), agent, SessionCommand::Delivery(turn)))
        })
        .take_while(|reply| !matches!(reply, Some(SessionReply::Delivery(Delivery::Unknown)) | None))
        .any(|reply| matches!(reply, Some(SessionReply::Delivery(Delivery::Waiting))))
}

/// What to do with `command`, which ended as `handled` before and came again under its id: a prompt or new thread
/// whose outcome stayed unclear is reconciled with its thread by the one way that takes it, and run again only where
/// it provably did not arrive.
pub(crate) fn again(hub: &dyn Host, ids: &Ids, command: &Command, handled: Handled) -> Again {
    if !matches!(handled, Handled::Unclear(_)) {
        return Again::Answer(Box::new(handled));
    }
    let once = hub.companion().once();
    // The prompt to look for, `None` for a new thread that opened no tab and so did nothing yet.
    let prompt = match &command.action {
        Action::Prompt { .. } => Some(command.action.clone()),
        Action::NewThread { prompt, images, .. } => match (super::open::opened_by(hub, &command.id), prompt) {
            // The list of the tabs may have lost it since, so only a note from before it opened proves it did nothing.
            (None, _) if !once.matching(&command.id).none_went() => return Again::Answer(Box::new(handled)),
            (None, _) => None,
            (Some(_), None) if images.is_empty() => {
                once.end(&command.id, &Handled::Done);
                return Again::Answer(Box::new(Handled::Done));
            }
            (Some(tab), text) => Some(Action::Prompt {
                session: ids.tab(&tab),
                text: text.clone().unwrap_or_default(),
                images: images.clone(),
            }),
        },
        _ => return Again::Answer(Box::new(handled)),
    };
    if !once.claim(&command.id) {
        if !once.taken(&command.id) {
            return Again::Answer(Box::new(handled));
        }
        return Again::Busy;
    }
    let found = prompt.map_or(Reconciled::Absent, |prompt| reconcile(hub, ids, &command.id, &prompt));
    match found {
        Reconciled::Arrived => {
            once.end(&command.id, &Handled::Done);
            Again::Answer(Box::new(Handled::Done))
        }
        Reconciled::Busy | Reconciled::Ambiguous | Reconciled::Unknown => {
            once.end(&command.id, &handled);
            Again::Answer(Box::new(handled))
        }
        Reconciled::Absent => Again::Run,
    }
}

#[cfg(test)]
mod tests;
