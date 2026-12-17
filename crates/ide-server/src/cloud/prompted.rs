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

use super::bridge::now_ms;
use super::carry::Handled;
use super::once::Noted;
use super::state::{self, Agent, Ids};
use crate::hub::Hub;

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
}

#[derive(Default)]
struct Book {
    pending: HashMap<String, Pending>,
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

    /// Notes prompt `print` of command `command` before it goes to agent session `agent` of `thread`.
    fn note(&self, command: &str, agent: u64, print: &str, thread: &Thread) {
        let now = now_ms();
        let mut book = self.lock();
        book.pending
            .retain(|_, pending| now - pending.sent <= COMMAND_LIFETIME_MS);
        let known = user_messages(thread).map(|(id, _)| id).collect();
        book.pending.insert(
            command.to_owned(),
            Pending {
                agent,
                print: print.to_owned(),
                known,
                sent: now,
            },
        );
    }

    fn forget(&self, command: &str) {
        self.lock().pending.remove(command);
    }

    /// Names the command at each user line of `view`, which shows `thread` of agent session `agent`, that came from
    /// one, claiming the lines of prompts that newly arrived; a prompt two new lines could be stays open.
    pub(crate) fn name_lines(&self, agent: u64, thread: &Thread, view: &mut ThreadView) {
        let mut book = self.lock();
        let Book { pending, lines } = &mut *book;
        let mut arrived = Vec::new();
        let waiting: Vec<_> = (pending.iter()).filter(|(_, prompt)| prompt.agent == agent).collect();
        if !waiting.is_empty() {
            let unclaimed: Vec<(u64, String)> = (user_messages(thread))
                .filter(|(id, _)| !lines.contains_key(&(agent, *id)))
                .map(|(id, message)| (id, crate::agents::print(message)))
                .collect();
            for (command, prompt) in waiting {
                let mut found =
                    (unclaimed.iter()).filter(|(id, print)| !prompt.known.contains(id) && *print == prompt.print);
                if let (Some((id, _)), None) = (found.next(), found.next()) {
                    arrived.push((command.clone(), *id));
                }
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

    /// Whether the server still knows which lines session `agent` had before command `command` went.
    fn knows(&self, command: &str) -> bool {
        self.lock().pending.contains_key(command)
    }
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
fn target<'a>(hub: &Hub, ids: &Ids, agents: &'a [Agent], action: &Action) -> Option<&'a Agent> {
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
    hub: &Hub,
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
    let Some(print) = note_first(hub, command, thread, (text, images)) else {
        return Handled::NotRun(super::once::unkept());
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
    hub: &Hub,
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
    match hub.companion().once().note_matching(command, noted) {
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

/// What became of prompt `action` of command `command`, whose outcome stayed unclear.
pub(crate) fn reconcile(hub: &Hub, ids: &Ids, command: &str, action: &Action) -> Reconciled {
    if hub.agents().holds_prompt(command) {
        return Reconciled::Busy;
    }
    let Some(agents) = state::running(hub) else {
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
    let knows = hub.companion().prompted().knows(command);
    let view = crate::bridge::thread_view(hub, ids, agent);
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
fn unnoted(hub: &Hub, agent: &Agent, (view, busy): (&ThreadView, bool), (shown, noted): (&str, &Noted)) -> Reconciled {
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
fn stopped(hub: &Hub, ids: &Ids, agents: &[Agent], action: &Action, (shown, noted): (&str, &Noted)) -> Reconciled {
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
fn waits(hub: &Hub, agent: u64) -> bool {
    (1..=TURNS)
        .map(|turn| {
            let turn: Option<TurnId> = serde_json::from_str(&turn.to_string()).ok();
            turn.and_then(|turn| state::command(hub, agent, &SessionCommand::Delivery(turn)))
        })
        .take_while(|reply| !matches!(reply, Some(SessionReply::Delivery(Delivery::Unknown)) | None))
        .any(|reply| matches!(reply, Some(SessionReply::Delivery(Delivery::Waiting))))
}

/// What to do with `command`, which ended as `handled` before and came again under its id: a prompt or new thread
/// whose outcome stayed unclear is reconciled with its thread by the one way that takes it, and run again only where
/// it provably did not arrive.
pub(crate) fn again(hub: &Hub, ids: &Ids, command: &Command, handled: Handled) -> Again {
    if !matches!(handled, Handled::Unclear(_)) {
        return Again::Answer(Box::new(handled));
    }
    // The prompt to look for, `None` for a new thread that opened no tab and so did nothing yet.
    let prompt = match &command.action {
        Action::Prompt { .. } => Some(command.action.clone()),
        Action::NewThread { prompt, .. } => match (super::open::opened_by(hub, &command.id), prompt) {
            (None, _) => None,
            (Some(_), None) => {
                hub.companion().once().end(&command.id, &Handled::Done);
                return Again::Answer(Box::new(Handled::Done));
            }
            (Some(tab), Some(text)) => Some(Action::Prompt {
                session: ids.tab(&tab),
                text: text.clone(),
                images: Vec::new(),
            }),
        },
        _ => return Again::Answer(Box::new(handled)),
    };
    let once = hub.companion().once();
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
mod tests {
    use ide_companion::Device;
    use ide_thread::ThreadId;
    use ide_wire::{Call, ClientKind, Reply};

    use super::*;
    use crate::cloud::carry;
    use crate::cloud::once::Begun;
    use crate::cloud::snapshot::tests::{identity, start_claude};

    fn prompt(id: &str, session: &str, text: &str) -> Command {
        Command {
            id: id.into(),
            sent: now_ms(),
            action: Action::Prompt {
                session: session.into(),
                text: text.into(),
                images: Vec::new(),
            },
        }
    }

    fn direct(hub: &Hub, command: &Command) -> ide_companion::Answered {
        let call = Call::CompanionCommand(ide_companion::to_json(command));
        match crate::bridge::answer(hub, 9, Some(ClientKind::Phone), call) {
            Reply::Companion(json) => ide_companion::from_json(&json).expect("an answer"),
            other => panic!("no answer: {other:?}"),
        }
    }

    /// Records command `command` as taken with an outcome that stayed unclear.
    fn unclear(hub: &Hub, command: &Command) {
        let once = hub.companion().once();
        if !once.taken(&command.id) {
            once.begin(&command.id, command.sent, now_ms(), true);
        }
        once.end(&command.id, &carry::unknown());
    }

    #[test]
    fn an_unclear_prompt_is_found_in_its_thread_waits_for_its_turn_or_runs_now() {
        let dir = ide_core::testing::Scratch::new("server-reconcile");
        let hub = Hub::new("9.9.9", |_| {});
        hub.set_companion_identity(identity(Device::Mac));
        let ids = identity(Device::Mac).ids();
        let session = ids.agent(start_claude(&hub, dir.path()));

        let absent = prompt("c-absent", &session, "never arrived");
        unclear(&hub, &absent);
        assert_eq!(
            reconcile(&hub, &ids, &absent.id, &absent.action),
            Reconciled::Absent,
            "taken but never noted, it never went (F8)"
        );
        hub.companion()
            .once()
            .note_matching(&absent.id, shown_before(0))
            .expect("noted");
        assert_eq!(
            reconcile(&hub, &ids, &absent.id, &absent.action),
            Reconciled::Unknown,
            "noted in a run before, a resumed session's live thread lacks that run's lines and proves nothing"
        );
        let agents = state::running(&hub).expect("the agents answer");
        noting(&hub, &ids, &agents, (&absent.id, &absent.action, &[]), carry::unknown);
        assert_eq!(reconcile(&hub, &ids, &absent.id, &absent.action), Reconciled::Absent);
        assert_eq!(again(&hub, &ids, &absent, carry::unknown()), Again::Run, "it runs now");
        assert_eq!(
            hub.companion().once().begin(&absent.id, absent.sent, now_ms(), true),
            Begun::Running
        );
        hub.companion().once().drop_it(&absent.id);

        let sent = prompt("c-sent", &session, "went out");
        assert_eq!(direct(&hub, &sent).outcome, ide_companion::Outcome::Done);
        let agents = state::running(&hub).expect("the agents answer");
        let view = crate::bridge::thread_view(&hub, &ids, &agents[0]);
        let named: Vec<_> = user_lines(&view).map(|line| line.command.as_deref()).collect();
        assert_eq!(named, [Some("c-sent")], "the line names its command");
        unclear(&hub, &sent);
        assert_eq!(reconcile(&hub, &ids, &sent.id, &sent.action), Reconciled::Arrived);
        assert_eq!(
            again(&hub, &ids, &sent, carry::unknown()),
            Again::Answer(Box::new(Handled::Done))
        );
        assert_eq!(
            hub.companion().once().begin(&sent.id, sent.sent, now_ms(), true),
            Begun::Ended(Box::new(Handled::Done), false),
            "the resolved outcome is kept"
        );

        let waiting = prompt("c-waiting", &session, "behind the running turn");
        unclear(&hub, &waiting);
        let agents = state::running(&hub).expect("the agents answer");
        noting(&hub, &ids, &agents, (&waiting.id, &waiting.action, &[]), carry::unknown);
        assert_eq!(
            reconcile(&hub, &ids, &waiting.id, &waiting.action),
            Reconciled::Busy,
            "the turn of the prompt before still runs"
        );
        assert!(matches!(
            again(&hub, &ids, &waiting, carry::unknown()),
            Again::Answer(handled) if matches!(*handled, Handled::Unclear(_))
        ));
        let elsewhere = prompt("c-gone", &ids.agent(999), "to no session");
        assert_eq!(
            reconcile(&hub, &ids, &elsewhere.id, &elsewhere.action),
            Reconciled::Unknown,
            "a session that does not run, without a transcript to read, proves nothing missing (C4, F6)"
        );
    }

    #[test]
    fn after_a_restart_only_one_new_line_with_its_text_counts_as_arrived() {
        let dir = ide_core::testing::Scratch::new("server-reconcile-text");
        let hub = Hub::new("9.9.9", |_| {});
        hub.set_companion_identity(identity(Device::Mac));
        let ids = identity(Device::Mac).ids();
        let number = start_claude(&hub, dir.path());
        let session = ids.agent(number);
        // A line whose command the server no longer names, as after a restart.
        let send = SessionCommand::Send(ide_session::Prompt::new("same words"));
        assert!(matches!(
            state::command(&hub, number, &send),
            Some(SessionReply::Sent(Ok(_)))
        ));

        let unknown = prompt("c-unknown", &session, "same words");
        unclear(&hub, &unknown);
        let unbased = Noted {
            print: Some(crate::agents::print_of("same words", &[])),
            ..Noted::default()
        };
        hub.companion()
            .once()
            .note_matching(&unknown.id, unbased)
            .expect("noted");
        assert_eq!(
            reconcile(&hub, &ids, &unknown.id, &unknown.action),
            Reconciled::Ambiguous,
            "how many lines had the text before is not known"
        );
        assert!(matches!(
            again(&hub, &ids, &unknown, carry::unknown()),
            Again::Answer(handled) if matches!(*handled, Handled::Unclear(_))
        ));

        let counted = prompt("c-counted", &session, "same words");
        unclear(&hub, &counted);
        hub.companion()
            .once()
            .note_matching(&counted.id, shown_before(0))
            .expect("noted");
        assert_eq!(reconcile(&hub, &ids, &counted.id, &counted.action), Reconciled::Arrived);

        let earlier = prompt("c-earlier", &session, "same words");
        unclear(&hub, &earlier);
        hub.companion()
            .once()
            .note_matching(&earlier.id, shown_before(1))
            .expect("noted");
        assert_eq!(
            reconcile(&hub, &ids, &earlier.id, &earlier.action),
            Reconciled::Busy,
            "the line was there before it; the turn still runs"
        );
    }

    /// Noted as a prompt noted before its print was kept, with `count` lines that showed as it.
    fn shown_before(count: usize) -> Noted {
        Noted {
            shown: Some(count),
            ..Noted::default()
        }
    }

    fn image(data: &[u8]) -> Attachment {
        Attachment::Image {
            name: None,
            media_type: "image/png".into(),
            data: std::sync::Arc::from(data.to_vec()),
        }
    }

    /// A thread of the user messages `messages`, each its text and images, with the view the iPhone gets of it.
    fn sent(messages: &[(&str, &[Attachment])]) -> (Thread, ThreadView) {
        let mut thread = Thread::new(ThreadId::from("t"), "claude", "/tmp");
        for (at, (text, attachments)) in messages.iter().enumerate() {
            let entry = EntryKind::UserMessage(UserMessage {
                text: (*text).into(),
                attachments: attachments.to_vec(),
                message_id: None,
            });
            thread.apply(ide_thread::Update::Put {
                lane: Lane::Main,
                key: Some(format!("u{at}")),
                at: std::time::SystemTime::UNIX_EPOCH,
                entry,
            });
        }
        let view = crate::cloud::view::view("s", "w", &thread);
        (thread, view)
    }

    fn thread(texts: &[(Role, &str)]) -> ThreadView {
        let lines = (texts.iter().enumerate())
            .map(|(at, (role, text))| ide_companion::Line {
                id: at as u64,
                role: *role,
                text: (*text).into(),
                tool: None,
                streaming: false,
                command: None,
            })
            .collect();
        ThreadView {
            lines,
            ..ThreadView::default()
        }
    }

    #[test]
    fn two_new_lines_with_its_text_leave_a_prompt_unclear() {
        let two = thread(&[
            (Role::User, "same words"),
            (Role::Agent, "done"),
            (Role::User, "same words"),
            (Role::User, "other words"),
        ]);
        assert_eq!(by_text(&two, "same words", Some(0)), Some(Reconciled::Ambiguous));
        assert_eq!(by_text(&two, "same words", Some(1)), Some(Reconciled::Arrived));
        assert_eq!(by_text(&two, "same words", Some(2)), None, "no new line");
        assert_eq!(by_text(&two, "same words", None), Some(Reconciled::Ambiguous));
        assert_eq!(by_text(&two, "never sent", None), None);
        let three = thread(&[(Role::User, "same words"); 3]);
        assert_eq!(by_text(&three, "same words", Some(0)), Some(Reconciled::Ambiguous));
    }

    #[test]
    fn a_stopped_tab_proves_a_prompt_missing_only_from_its_whole_transcript() {
        let (thread, view) = sent(&[("fix it", &[])]);
        let whole = Some((&thread, &view));
        assert_eq!(
            judged(None, "fix it", &shown_before(1)),
            Reconciled::Unknown,
            "no transcript proves nothing (C4)"
        );
        assert_eq!(
            judged(whole, "fix it", &shown_before(1)),
            Reconciled::Absent,
            "no new line: it never arrived"
        );
        assert_eq!(
            judged(whole, "fix it", &shown_before(0)),
            Reconciled::Arrived,
            "one new line is its line (F6)"
        );
        assert_eq!(judged(whole, "other", &Noted::default()), Reconciled::Absent);
        assert_eq!(judged(whole, "fix it", &Noted::default()), Reconciled::Ambiguous);
    }

    #[test]
    fn a_line_is_claimed_by_its_text_with_its_images_and_two_candidates_leave_it_open() {
        let prompted = Prompted::default();
        let (empty, _) = sent(&[]);
        let print = crate::agents::print_of("look", &[image(b"a")]);
        prompted.note("c-image", 7, &print, &empty);
        let (thread, mut other_image) = sent(&[("look", &[])]);
        prompted.name_lines(7, &thread, &mut other_image);
        assert_eq!(
            other_image.lines[0].command, None,
            "the same text without its image is another prompt (C20)"
        );
        let (thread, mut both) = sent(&[("look", &[image(b"a")]), ("look", &[image(b"a")])]);
        prompted.name_lines(7, &thread, &mut both);
        assert!(
            both.lines.iter().all(|line| line.command.is_none()),
            "two lines could be it, so neither is claimed"
        );
        let (thread, mut one) = sent(&[("look", &[image(b"a")])]);
        prompted.name_lines(7, &thread, &mut one);
        assert_eq!(one.lines[0].command.as_deref(), Some("c-image"));
        let shown = print_of(&Action::Prompt {
            session: "s".into(),
            text: " look ".into(),
            images: vec![ide_companion::Image {
                name: None,
                field: "image0".into(),
                media_type: "image/png".into(),
                data: None,
            }],
        });
        assert_eq!(shown.as_deref(), Some(one.lines[0].text.as_str()));
    }

    #[test]
    fn two_prompts_of_the_same_text_and_image_count_are_told_apart_by_their_images() {
        let prompted = Prompted::default();
        let (empty, _) = sent(&[]);
        let red = crate::agents::print_of("which is better?", &[image(b"red")]);
        let blue = crate::agents::print_of("which is better?", &[image(b"blue")]);
        prompted.note("c-red", 7, &red, &empty);
        prompted.note("c-blue", 7, &blue, &empty);
        let (thread, mut view) = sent(&[("which is better?", &[image(b"blue")])]);
        prompted.name_lines(7, &thread, &mut view);
        assert_eq!(
            view.lines[0].command.as_deref(),
            Some("c-blue"),
            "the line with the blue image is the blue prompt's, though it shows as the red one's too"
        );

        // As after a restart, only what the once entry kept tells them apart.
        let noted = |print: &str| Noted {
            shown: Some(0),
            print: Some(print.to_owned()),
            printed: Some(0),
            promised: true,
        };
        let shown = view.lines[0].text.clone();
        assert_eq!(
            counted(&thread, &view, &shown, &noted(&blue)),
            Some(Reconciled::Arrived)
        );
        assert_eq!(
            counted(&thread, &view, &shown, &noted(&red)),
            Some(Reconciled::Ambiguous),
            "a line that only shows as it might be it, read back otherwise, so it does not run again"
        );
        let after_blue = Noted {
            shown: Some(1),
            ..noted(&red)
        };
        assert_eq!(
            counted(&thread, &view, &shown, &after_blue),
            None,
            "sent after the blue one arrived, the red one did not arrive"
        );
        assert_eq!(judged(Some((&thread, &view)), &shown, &after_blue), Reconciled::Absent);
        let (twice, twice_view) = sent(&[
            ("which is better?", &[image(b"blue")]),
            ("which is better?", &[image(b"blue")]),
        ]);
        assert_eq!(
            counted(&twice, &twice_view, &shown, &noted(&blue)),
            Some(Reconciled::Ambiguous)
        );
    }
}
