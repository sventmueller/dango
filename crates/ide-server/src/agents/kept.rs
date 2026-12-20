//! The prompts the server answers for (C1, E474): each is on the disk before its answer leaves, one file per prompt
//! with its images beside it, and is noted there as handed over right before it goes to its agent; it goes once the
//! agent shows that it took it. Where the agent or the server ends before that, the prompt waits for its conversation
//! to run again, which the server sees to itself for a kept tab, and `waiting` then tells whether it goes again. A
//! prompt the server cannot keep is taken back and refused as not run; there is a bound on how many and how large,
//! past which new ones are refused, never old ones dropped (docs/phase-30.md, stage 5). One whose client hands it back
//! to the user as its agent ends is let go only once that client heard so (`handed_back`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use ide_process::ProcessId;
use ide_session::{Prompt, TurnId};
use ide_thread::{Attachment, EntryKind, Lane, Thread, UserMessage};
use ide_wire::{Refusal, refusal};
use serde::{Deserialize, Serialize};
use splat_i18n::t;

mod disk;
mod handed_back;

use disk::{Left, store, store_unclear};
pub(crate) use handed_back::TakenBack;

/// How many prompts may wait for an agent that runs at most, over all sessions.
pub(crate) const PROMPTS: usize = 128;

/// How many prompts may be kept at most with those that wait for their conversation to run again.
const KEPT: usize = 8 * PROMPTS;

/// How many bytes the prompts that wait may hold together.
pub(crate) const PROMPT_BYTES: usize = 128 << 20;

/// How many bytes all kept prompts may hold together.
const KEPT_BYTES: usize = 4 * PROMPT_BYTES;

/// Why a prompt was taken back: the server could not keep it (E477).
pub(crate) fn unkept() -> Refusal {
    Refusal::coded(
        refusal::PROMPTS_UNKEPT,
        t(
            "Der Server konnte die Nachricht nicht auf seiner Festplatte sichern, deshalb ging sie nicht hinaus. Prüfe dort den freien Speicherplatz und sende sie noch einmal.",
        ),
    )
}

/// Why a prompt was taken back: as many prompts wait as the server keeps.
pub(crate) fn full() -> Refusal {
    Refusal::coded(
        refusal::PROMPTS_FULL,
        t("Auf dem Server warten zu viele Nachrichten, deshalb ging diese nicht hinaus. Sende sie später noch einmal."),
    )
}

/// Why a kept prompt goes on waiting: that it goes to its agent now could not be noted.
pub(crate) fn held_back() -> &'static str {
    t("Der Server kann nicht auf seine Festplatte schreiben. Die Nachricht geht hinaus, sobald dort wieder Platz ist.")
}

/// A process known for good: its number and when it started, as a number is handed out again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Process {
    pid: u32,
    started: u64,
}

/// How far two reads of one process's start lie apart at most, in microseconds, as Linux counts from the boot.
const DRIFT: u64 = 2_000_000;

impl Process {
    pub(crate) fn of(pid: u32) -> Option<Process> {
        let started = ide_core::system::start_time(pid)?;
        Some(Process { pid, started })
    }

    /// Whether it still runs, and so may still take what it was handed.
    pub(crate) fn runs(self) -> bool {
        ide_core::system::status(self.pid)
            .is_some_and(|status| !status.zombie && status.started.abs_diff(self.started) <= DRIFT)
    }
}

/// That a prompt was about to go to its agent, noted before it went.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Handed {
    pub(crate) at: SystemTime,
    #[serde(default)]
    pub(crate) agent: Option<Process>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Head {
    key: String,
    order: u64,
    /// The agent's id of the conversation, which a start resuming it names.
    #[serde(default)]
    conversation: Option<String>,
    /// The server's id of the tab it went to.
    #[serde(default)]
    tab: Option<String>,
    /// The id of the thread it went to, which its client names as it starts the session again.
    #[serde(default)]
    thread: Option<String>,
    /// Set from right before it went to its agent until the agent shows that it took it (E474).
    #[serde(default)]
    handed: Option<Handed>,
    /// Nobody can tell whether its agent took it: it never goes again by itself.
    #[serde(default)]
    unclear: bool,
    /// The prompt, its images' bytes in the files beside it.
    prompt: Prompt,
}

#[derive(Debug, Clone)]
struct Waiting {
    head: Head,
    /// The name of its file.
    file: String,
    bytes: usize,
    /// The session and turn it goes to, in this run of the server.
    queued: Option<(u64, TurnId)>,
    /// The client that takes its text back where the session ends before it went; none for the iPhone's and the
    /// messages into a turn.
    asker: Option<Asker>,
    /// Set once its session ended and its client was to take it back.
    back: Option<Back>,
    /// The session whose thread tells that it is unclear.
    told: Option<u64>,
    /// Whether the disk holds it.
    written: bool,
    /// The disk holds it as it was before.
    stale: bool,
    /// Its file was damaged, so only its place is known.
    damaged: bool,
    /// No session that starts again would find it, so the next one that starts tells of it.
    stray: bool,
}

/// The client that sent a prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Asker {
    client: u64,
    /// Whether it is still connected.
    here: bool,
}

/// A prompt that waited as its agent ended, so its client gives its text back to the user as it hears of the end.
#[derive(Debug, Clone, Copy)]
struct Back {
    session: u64,
    turn: TurnId,
    /// When the answer that tells the client of the end went out.
    heard: Option<Instant>,
}

impl Waiting {
    fn of(&self, session: u64) -> bool {
        self.queued.is_some_and(|(queued, _)| queued == session)
    }

    /// The session it waits in, or waited in as it ended.
    fn session(&self) -> Option<u64> {
        (self.queued.map(|(session, _)| session)).or_else(|| self.back.map(|back| back.session))
    }

    /// Whether its client is about to take it back.
    fn is_awaited(&self) -> bool {
        self.back.is_some() && self.asker.is_some_and(|asker| asker.here)
    }
}

/// Where a prompt goes: its conversation or tab, either of which finds it after a restart, or where its agent had no
/// id for the conversation yet, its thread.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) conversation: Option<String>,
    pub(crate) tab: Option<String>,
    pub(crate) thread: Option<String>,
}

impl Place {
    fn holds(&self, head: &Head) -> bool {
        // A copy of a conversation may go by the same thread, so that counts only where nothing else names the place.
        let unnamed = head.conversation.is_none() && head.tab.is_none();
        (self.conversation.is_some() && head.conversation == self.conversation)
            || (self.tab.is_some() && head.tab == self.tab)
            || (unnamed && self.thread.is_some() && head.thread == self.thread)
    }
}

/// Where a prompt stands in its session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stand {
    /// It was not handed to the agent.
    Waits,
    /// It goes to the agent just now, or is tried again.
    Goes,
    /// The agent has it and showed nothing of it yet.
    Open,
    Taken,
    /// It goes nowhere any more, which its client heard.
    Over,
    /// Nobody can tell whether the agent took it.
    Unclear,
    /// The agent provably did not take it.
    Absent,
}

/// A kept prompt whose conversation runs again.
#[derive(Debug, Clone)]
pub(crate) struct Due {
    pub(crate) key: String,
    pub(crate) prompt: Prompt,
    pub(crate) conversation: Option<String>,
    pub(crate) handed: Option<Handed>,
    pub(crate) unclear: bool,
    /// Its file was damaged, so its text is not known.
    pub(crate) damaged: bool,
}

/// The kept prompts, locked; each change leaves them whole, so a panic leaves nothing to repair.
pub(crate) fn lock(kept: &std::sync::Mutex<Kept>) -> std::sync::MutexGuard<'_, Kept> {
    ide_core::LockRepairing::lock_repairing(kept, "the waiting prompts", |_| {})
}

/// The prompts the server answers for until their agents show that they took them.
#[derive(Default)]
pub(crate) struct Kept {
    dir: Option<PathBuf>,
    waiting: Vec<Waiting>,
    /// The files of prompts let go that could not be removed yet.
    left: Vec<Left>,
    next: u64,
    /// The folder could not be read, so no prompt is kept until it can.
    blind: bool,
    /// The processes of the sessions' agents, by session.
    agents: HashMap<u64, (ProcessId, Option<Process>)>,
    /// The client and session of each feed opened under a key, by that key, which a client that connects again opens
    /// its feed under anew.
    feeds: HashMap<String, (u64, u64)>,
}

impl Kept {
    /// Keeps the prompts in `dir` from now on, taking in those it holds.
    pub(crate) fn keep_in(&mut self, dir: PathBuf) {
        match disk::read_all(&dir) {
            Ok((waiting, last)) => {
                self.waiting = waiting;
                self.next = last;
                self.blind = false;
            }
            Err(error) => {
                ide_core::diag::report("server", format!("the waiting prompts could not be read: {error}"));
                self.blind = true;
            }
        }
        self.dir = Some(dir);
    }

    /// Has the next session that starts tell of each prompt whose file nothing touched since `before` and that goes to
    /// no tab `is_open` knows, as nobody seems to come back to its conversation.
    pub(crate) fn give_up(&mut self, before: SystemTime, is_open: impl Fn(&str) -> bool) {
        let Some(dir) = self.dir.as_deref() else { return };
        for waiting in &mut self.waiting {
            let open = waiting.head.tab.as_deref().is_some_and(&is_open);
            let touched = std::fs::metadata(dir.join(&waiting.file)).and_then(|file| file.modified());
            let nowhere =
                waiting.head.tab.is_none() && waiting.head.conversation.is_none() && waiting.head.thread.is_none();
            waiting.stray = !open && (nowhere || touched.is_ok_and(|touched| touched < before));
        }
    }

    /// Answers for prompt `prompt` of call `key` going to `place` from now on, in the session and turn `queued` names
    /// or in one next, for `asker`; it is on the disk with [`Kept::write`] or [`Kept::hand`]. Why not where there is
    /// no room or one under `key` waits already. An earlier one under `key` that stayed unclear gives way.
    pub(crate) fn add(
        &mut self,
        key: &str,
        place: Place,
        prompt: &Prompt,
        (queued, asker): (Option<(u64, TurnId)>, Option<u64>),
    ) -> Result<(), Refusal> {
        if self.blind {
            return Err(unkept());
        }
        if self.holds(key) {
            return Err(Refusal::of(refusal::RUNNING));
        }
        let bytes = weight(prompt);
        let others = || (self.waiting.iter()).filter(|waiting| waiting.head.key != key);
        // One that waits for its conversation to run again may do so for good, and would hold up all others.
        let live = || others().filter(|waiting| waiting.queued.is_some());
        let held: usize = live().map(|waiting| waiting.bytes).sum();
        let kept: usize = others().map(|waiting| waiting.bytes).sum();
        let no_room = live().count() >= PROMPTS || (held > 0 && held + bytes > PROMPT_BYTES);
        if no_room || others().count() >= KEPT || (kept > 0 && kept + bytes > KEPT_BYTES) {
            return Err(full());
        }
        self.forget(key);
        self.next += 1;
        let head = Head {
            key: key.to_owned(),
            order: self.next,
            conversation: place.conversation,
            tab: place.tab,
            thread: place.thread,
            handed: None,
            unclear: false,
            prompt: prompt.clone(),
        };
        self.waiting.push(Waiting {
            file: disk::name_of(&head),
            head,
            bytes,
            queued,
            asker: asker.map(|client| Asker { client, here: true }),
            back: None,
            told: None,
            written: false,
            stale: false,
            damaged: false,
            stray: false,
        });
        Ok(())
    }

    /// Has the prompt of call `key` on the disk; one that cannot be is let go, and why.
    pub(crate) fn write(&mut self, key: &str) -> Result<(), Refusal> {
        let dir = self.dir.as_deref();
        let Some(waiting) = self.waiting.iter_mut().find(|waiting| waiting.head.key == key) else {
            return Ok(());
        };
        if waiting.written || store(dir, waiting) {
            return Ok(());
        }
        self.forget(key);
        Err(unkept())
    }

    /// Notes on the disk that the prompt of `turn` in session `session` goes to its agent now, in one write with the
    /// prompt where that is not there yet; why it has to wait where it cannot.
    pub(crate) fn hand(&mut self, session: u64, turn: TurnId) -> Result<(), &'static str> {
        let (dir, agent) = (
            self.dir.as_deref(),
            self.agents.get(&session).and_then(|(_, agent)| *agent),
        );
        let Some(waiting) = (self.waiting.iter_mut()).find(|waiting| waiting.queued == Some((session, turn))) else {
            return Ok(());
        };
        if waiting.head.handed.is_some() {
            return Ok(());
        }
        let stale = waiting.stale;
        waiting.head.handed = Some(Handed {
            at: SystemTime::now(),
            agent,
        });
        if store(dir, waiting) {
            return Ok(());
        }
        waiting.head.handed = None;
        waiting.stale = stale;
        Err(held_back())
    }

    /// The agent of session `session` runs as `id`, whose process `process` finds where it is another than before.
    pub(crate) fn runs_as(&mut self, session: u64, id: ProcessId, process: impl FnOnce() -> Option<Process>) {
        if self.agents.get(&session).is_none_or(|(known, _)| *known != id) {
            self.agents.insert(session, (id, process()));
        }
    }

    /// Session `session` goes by `conversation`, which its prompts are found by later.
    pub(crate) fn named(&mut self, session: u64, conversation: &str) {
        let dir = self.dir.as_deref();
        for waiting in self.waiting.iter_mut().filter(|waiting| waiting.of(session)) {
            if waiting.head.conversation.is_none() {
                waiting.head.conversation = Some(conversation.to_owned());
                if waiting.written {
                    store(dir, waiting);
                }
            }
        }
    }

    /// Takes in where the prompts of session `session` stand, whose agent runs; once the agent took another prompt,
    /// what its thread told as unclear is the user's to send again.
    pub(crate) fn heard(&mut self, session: u64, stand: impl Fn(TurnId) -> Stand) {
        let dir = self.dir.as_deref();
        let mut went_on = false;
        for waiting in &mut self.waiting {
            let Some((_, turn)) = waiting.queued.filter(|(queued, _)| *queued == session) else {
                continue;
            };
            match stand(turn) {
                Stand::Waits if waiting.head.handed.is_some() => {
                    waiting.head.handed = None;
                    store(dir, waiting);
                }
                Stand::Unclear => unclear(dir, waiting, session),
                Stand::Taken => went_on = true,
                _ => {}
            }
        }
        self.let_go(|waiting| match waiting.queued {
            Some((queued, turn)) if queued == session => {
                matches!(stand(turn), Stand::Taken | Stand::Over | Stand::Absent)
            }
            _ => went_on && waiting.head.unclear && waiting.told == Some(session),
        });
    }

    /// Takes in where the prompts of session `session` stood as its agent went away by itself: those it took are let go,
    /// those whose client `follows` the session or lost its connection go back to it ([`Kept::heard_end`]), the others
    /// wait for their conversation to run again; whether one of them may have been taken.
    pub(crate) fn gone(
        &mut self,
        session: u64,
        stand: impl Fn(TurnId) -> Stand,
        follows: impl Fn(u64) -> bool,
    ) -> bool {
        let dir = self.dir.as_deref();
        let mut open = false;
        let mut over = Vec::new();
        for waiting in &mut self.waiting {
            let Some((_, turn)) = waiting.queued.filter(|(queued, _)| *queued == session) else {
                continue;
            };
            match stand(turn) {
                Stand::Taken | Stand::Over => over.push(waiting.head.key.clone()),
                Stand::Unclear => unclear(dir, waiting, session),
                Stand::Open => {
                    open = true;
                    waiting.queued = None;
                }
                Stand::Waits | Stand::Goes
                    if (waiting.asker).is_some_and(|asker| !asker.here || follows(asker.client)) =>
                {
                    waiting.queued = None;
                    waiting.back = Some(Back {
                        session,
                        turn,
                        heard: None,
                    });
                    waiting.head.handed = None;
                    // A client that comes back may hand it to the user, so it never goes again by itself.
                    waiting.head.unclear = true;
                    store_unclear(dir, waiting);
                }
                Stand::Waits | Stand::Goes | Stand::Absent => {
                    waiting.queued = None;
                    if waiting.head.handed.take().is_some() || !waiting.written {
                        store(dir, waiting);
                    }
                }
            }
        }
        self.let_go(|waiting| over.contains(&waiting.head.key));
        self.agents.remove(&session);
        open
    }

    /// Lets go of the prompts of session `session`, which the user ended, also of those client `by` takes back with it.
    pub(crate) fn ended(&mut self, session: u64, by: Option<u64>) {
        self.let_go(|waiting| {
            let taken = waiting.back.is_some() && waiting.asker.is_some_and(|asker| Some(asker.client) == by);
            waiting.session() == Some(session) && (waiting.queued.is_some() || taken)
        });
        for waiting in self
            .waiting
            .iter_mut()
            .filter(|waiting| waiting.session() == Some(session))
        {
            waiting.asker = None;
        }
        self.agents.remove(&session);
        self.feeds.retain(|_, (_, followed)| *followed != session);
    }

    /// Lets go of the prompts for `place`, whose tab the user closed.
    pub(crate) fn closed(&mut self, place: &Place) {
        self.let_go(|waiting| place.holds(&waiting.head));
    }

    /// Lets go of the prompt of call `key`.
    pub(crate) fn forget(&mut self, key: &str) {
        self.let_go(|waiting| waiting.head.key == key);
    }

    /// The kept prompts by the keys of their calls.
    pub(crate) fn prompts(&self) -> impl Iterator<Item = (&str, &Prompt)> {
        (self.waiting.iter())
            .filter(|waiting| !waiting.damaged)
            .map(|waiting| (waiting.head.key.as_str(), &waiting.head.prompt))
    }

    fn let_go(&mut self, done: impl Fn(&Waiting) -> bool) {
        if !self.waiting.iter().any(&done) {
            return;
        }
        let (gone, kept): (Vec<Waiting>, Vec<Waiting>) = std::mem::take(&mut self.waiting).into_iter().partition(done);
        self.waiting = kept;
        if let Some(dir) = &self.dir {
            let written = gone.iter().filter(|waiting| waiting.written);
            self.left
                .extend(written.filter_map(|waiting| disk::let_go(dir, waiting)));
        }
    }

    /// Brings the disk up to where the prompts stand, where it did not take that before.
    pub(crate) fn catch_up(&mut self) {
        let dir = self.dir.as_deref();
        for waiting in self.waiting.iter_mut().filter(|waiting| waiting.stale) {
            store_unclear(dir, waiting);
        }
        if let Some(dir) = dir {
            self.left.retain(|left| left.remove(dir).is_err());
        }
    }

    /// The thread of session `session`, which nobody saw, told of no unclear prompt.
    pub(crate) fn untold(&mut self, session: u64) {
        for waiting in self.waiting.iter_mut().filter(|waiting| waiting.told == Some(session)) {
            waiting.told = None;
        }
    }

    /// The prompts for `place`, which runs again, in their order, each once, with those nobody comes back to.
    pub(crate) fn due(&self, place: &Place) -> Vec<Due> {
        (self.waiting.iter())
            .filter(|waiting| waiting.queued.is_none() && waiting.told.is_none() && !waiting.is_awaited())
            .filter(|waiting| place.holds(&waiting.head) || waiting.stray)
            .map(|waiting| Due {
                key: waiting.head.key.clone(),
                prompt: waiting.head.prompt.clone(),
                conversation: waiting.head.conversation.clone(),
                handed: waiting.head.handed.clone(),
                unclear: waiting.head.unclear || !place.holds(&waiting.head),
                damaged: waiting.damaged,
            })
            .collect()
    }

    /// Notes that the prompt of call `key` goes as turn `turn` of session `session` now, for the first time or again;
    /// `None` takes that back.
    pub(crate) fn queued(&mut self, key: &str, queued: Option<(u64, TurnId)>) {
        if let Some(waiting) = self.waiting.iter_mut().find(|waiting| waiting.head.key == key) {
            waiting.queued = queued;
            if queued.is_some() {
                waiting.head.handed = None;
            }
        }
    }

    /// Corrects the session and turn the prompt of call `key` goes as.
    pub(crate) fn queued_as(&mut self, key: &str, queued: (u64, TurnId)) {
        if let Some(waiting) = self.waiting.iter_mut().find(|waiting| waiting.head.key == key) {
            waiting.queued = Some(queued);
        }
    }

    /// Counts the prompt of call `key` as unclear, which the thread of session `session` tells.
    pub(crate) fn unclear(&mut self, key: &str, session: u64) {
        let dir = self.dir.as_deref();
        if let Some(waiting) = self.waiting.iter_mut().find(|waiting| waiting.head.key == key) {
            unclear(dir, waiting, session);
        }
    }

    /// Whether the server answers for the prompt of call `key`: it waits, goes out or is found out about; not one that
    /// stayed unclear.
    pub(crate) fn holds(&self, key: &str) -> bool {
        (self.waiting.iter()).any(|waiting| waiting.head.key == key && !waiting.head.unclear)
    }

    /// Whether the prompt of call `key` stayed unclear.
    pub(crate) fn is_unclear(&self, key: &str) -> bool {
        (self.waiting.iter()).any(|waiting| waiting.head.key == key && waiting.head.unclear)
    }

    /// Whether the prompt of call `key` with `print` stayed unclear, `None` where none is kept; a server of 1.0.48 kept it
    /// under the client's id alone, which an iPhone's command may share.
    pub(crate) fn is_unclear_as(&self, key: &str, print: &str) -> Option<bool> {
        let bare = key.split_once(':').map(|(_, once)| once);
        let found = (self.waiting.iter()).find(|waiting| {
            let head = &waiting.head;
            head.key == key
                || (Some(head.key.as_str()) == bare && noted_print(self::print(&head.prompt.message)) == print)
        })?;
        Some(found.head.unclear)
    }

    /// The session the prompt of call `key` waits in, in this run of the server.
    #[cfg(test)]
    pub(crate) fn queued_in(&self, key: &str) -> Option<u64> {
        let waiting = self.waiting.iter().find(|waiting| waiting.head.key == key)?;
        waiting.queued.map(|(session, _)| session)
    }

    /// Where the prompts go that wait for their conversation to run again, each place once, oldest first, with the
    /// agents that may still take one of them.
    pub(crate) fn places(&self) -> Vec<(Place, Vec<Process>)> {
        let mut places: Vec<(Place, Vec<Process>)> = Vec::new();
        for waiting in (self.waiting.iter()).filter(|waiting| waiting.queued.is_none() && !waiting.head.unclear) {
            let place = Place {
                conversation: waiting.head.conversation.clone(),
                tab: waiting.head.tab.clone(),
                thread: waiting.head.thread.clone(),
            };
            let agent = waiting.head.handed.as_ref().and_then(|handed| handed.agent);
            match places.iter_mut().find(|(known, _)| *known == place) {
                Some((_, agents)) => agents.extend(agent),
                None => places.push((place, agent.into_iter().collect())),
            }
        }
        places
    }
}

/// Counts `waiting` as unclear, which the thread of session `session` tells.
fn unclear(dir: Option<&Path>, waiting: &mut Waiting, session: u64) {
    waiting.queued = None;
    waiting.told = Some(session);
    if !std::mem::replace(&mut waiting.head.unclear, true) {
        store_unclear(dir, waiting);
    }
}

/// The bytes `prompt` holds, as the bound counts them.
fn weight(prompt: &Prompt) -> usize {
    let images: usize = (prompt.message.attachments.iter())
        .map(|attachment| match attachment {
            Attachment::Image { data, .. } => data.len(),
            _ => 0,
        })
        .sum();
    let buffers: usize = prompt.buffers.iter().map(|(_, bytes)| bytes.len()).sum();
    prompt.message.text.len() + images + buffers
}

/// What tells a user message from another: its text and its images' bytes (C20).
pub(crate) fn print(message: &UserMessage) -> String {
    print_of(&message.text, &message.attachments)
}

/// The [`print`] of a user message with `text` and `attachments`.
pub(crate) fn print_of(text: &str, attachments: &[Attachment]) -> String {
    let mut print = text.trim().to_owned();
    for attachment in attachments {
        if let Attachment::Image { media_type, data, .. } = attachment {
            print.push_str(&format!("\n{media_type}:{:016x}", fnv(data)));
        }
    }
    print
}

/// The longest [`print`] noted with its call as it is.
const NOTED: usize = 1024;

/// `print` as it is noted with its call, where a long one is only its length and its hash.
pub(crate) fn noted_print(print: String) -> String {
    match print.len() > NOTED {
        true => format!("{}:{:016x}", print.len(), fnv(print.as_bytes())),
        false => print,
    }
}

/// How many user messages of `thread` have the [`noted_print`] `noted`, or the whole print an earlier server noted.
pub(super) fn count_noted(thread: &Thread, noted: &str) -> usize {
    (thread.entries(&Lane::Main).iter())
        .filter(|entry| match &entry.kind {
            EntryKind::UserMessage(message) => {
                let print = print(message);
                print == noted || noted_print(print) == noted
            }
            _ => false,
        })
        .count()
}

/// How many user messages of `thread` have `print`.
pub(crate) fn count_prints(thread: &Thread, print: &str) -> usize {
    (thread.entries(&Lane::Main).iter())
        .filter(|entry| matches!(&entry.kind, EntryKind::UserMessage(message) if self::print(message) == print))
        .count()
}

/// A hash that stays the same across builds, as a kept print is compared after an update.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests;
