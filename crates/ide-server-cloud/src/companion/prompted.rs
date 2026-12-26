//! The prompts the iPhone sent and the user lines of the sessions they became.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use ide_companion::{COMMAND_LIFETIME_MS, Role, ThreadView};
use ide_core::LockRepairing;
use ide_core::clock::now_ms_f64 as now_ms;
use ide_thread::{EntryKind, Lane, Thread, UserMessage};

/// A prompt handed to an agent session whose line has not been found yet.
struct Pending {
    agent: u64,
    /// Its text with its images' bytes, as [`ide_server_agents::agents::print`] tells user messages apart.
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
pub struct Prompted {
    book: Mutex<Book>,
}

impl Prompted {
    /// Each change is one map operation, so a panic leaves nothing half done.
    fn lock(&self) -> std::sync::MutexGuard<'_, Book> {
        self.book.lock_repairing("the prompts the iPhone sent", |_| {})
    }

    /// Notes prompt `print` of command `command` before it goes to agent session `agent` of `thread`; a session the prompt
    /// itself started, or one that takes it up after a restart, notes it when it has its thread.
    pub fn note(&self, command: &str, agent: u64, print: &str, thread: &Thread) {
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

    /// Forgets command `command`, whose prompt did not go.
    pub(crate) fn forget(&self, command: &str) {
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
                .map(|(id, message)| (id, ide_server_agents::agents::print(message)))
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
    pub(crate) fn knows(&self, command: &str) -> bool {
        self.lock().pending.contains_key(command)
    }

    /// [`Self::knows`] of agent session `agent`, as what an ended session had tells nothing of the one after it.
    pub(crate) fn knows_in(&self, command: &str, agent: u64) -> bool {
        (self.lock().pending.get(command)).is_some_and(|pending| pending.agent == agent)
    }
}

/// The lines of `unclaimed` that `same`, prompts with one print in the order they went, became; none where one is left
/// over that could be theirs too.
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

fn user_messages(thread: &Thread) -> impl Iterator<Item = (u64, &UserMessage)> {
    (thread.entries(&Lane::Main).iter()).filter_map(|entry| match &entry.kind {
        EntryKind::UserMessage(message) => Some((entry.id.get(), message)),
        _ => None,
    })
}
