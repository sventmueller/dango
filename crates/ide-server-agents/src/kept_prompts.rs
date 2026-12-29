//! The prompts the server answers for (C1, E474): each is on the disk before its answer leaves, one file per prompt
//! with its images beside it, and is noted there as handed over right before it goes to its agent; it goes once the
//! agent shows that it took it. Where the agent or the server ends before that, the prompt waits for its conversation
//! to run again, which the server sees to itself for a kept tab, and `prompt_handover` then tells whether it goes
//! again. A prompt the server cannot keep is taken back and refused as not run; there is a bound on how many and how
//! large, past which new ones are refused, never old ones dropped (docs/phase-30.md, stage 5). One whose client hands
//! it back to the user as its agent ends is let go only once that client heard so (`handed_back`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use ide_core::explain::Explained;
use ide_process::ProcessId;
use ide_session::{Prompt, TurnId, Wait};
use ide_thread::{Attachment, EntryKind, Lane, Thread, UserMessage};
use ide_wire::{Refusal, refusal};
use serde::{Deserialize, Serialize};
use splat_i18n::t;

mod ahead;
mod delivery;
mod disk;
mod handed_back;

use ahead::Noting;
pub use ahead::{Ahead, Noted};
use delivery::{Delivery, OnDisk};
use disk::{Left, store, store_unclear};
pub use handed_back::TakenBack;

/// How many prompts may wait for an agent that runs at most, over all sessions.
pub const PROMPTS: usize = 128;

/// How many prompts may be kept at most with those that wait for their conversation to run again.
const KEPT: usize = 8 * PROMPTS;

/// How many bytes the prompts that wait may hold together.
pub const PROMPT_BYTES: usize = 128 << 20;

/// How many bytes all kept prompts may hold together.
const KEPT_BYTES: usize = 4 * PROMPT_BYTES;

/// Why a prompt was taken back: the server could not keep it.
pub fn unkept() -> Refusal {
    Refusal::coded(
        refusal::PROMPTS_UNKEPT,
        t(
            "Der Server konnte die Nachricht nicht auf seiner Festplatte sichern, deshalb ging sie nicht hinaus. Prüfe dort den freien Speicherplatz und sende sie noch einmal.",
        ),
    )
}

/// Why a prompt was taken back: as many prompts wait as the server keeps.
pub fn full() -> Refusal {
    Refusal::coded(
        refusal::PROMPTS_FULL,
        t("Auf dem Server warten zu viele Nachrichten, deshalb ging diese nicht hinaus. Sende sie später noch einmal."),
    )
}

/// Why a kept prompt goes on waiting: that it goes to its agent now could not be noted.
pub fn held_back() -> &'static str {
    t("Der Server kann nicht auf seine Festplatte schreiben. Die Nachricht geht hinaus, sobald dort wieder Platz ist.")
}

/// A process known for good: its number and when it started, as a number is handed out again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Process {
    pid: u32,
    started: u64,
}

/// How far two reads of one process's start lie apart at most, in microseconds, as Linux counts from the boot.
const DRIFT: u64 = 2_000_000;

impl Process {
    pub fn of(pid: u32) -> Option<Process> {
        let started = ide_core::system::start_time(pid)?;
        Some(Process { pid, started })
    }

    /// Whether it still runs, and so may still take what it was handed.
    pub fn runs(self) -> bool {
        ide_core::system::status(self.pid)
            .is_some_and(|status| !status.zombie && status.started.abs_diff(self.started) <= DRIFT)
    }
}

/// That a prompt was about to go to its agent, noted before it went.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Handed {
    pub at: SystemTime,
    #[serde(default)]
    pub agent: Option<Process>,
}

#[derive(Debug, Clone)]
struct Head {
    key: String,
    order: u64,
    /// The agent's id of the conversation, which a start resuming it names.
    conversation: Option<String>,
    /// The server's id of the tab it went to.
    tab: Option<String>,
    /// The id of the thread it went to, which its client names as it starts the session again.
    thread: Option<String>,
    /// Set from right before it went to its agent until the agent shows that it took it.
    handed: Option<Handed>,
    prompt: Prompt,
}

impl Head {
    fn new(key: &str, order: u64, place: Place, prompt: &Prompt) -> Head {
        Head {
            key: key.to_owned(),
            order,
            conversation: place.conversation,
            tab: place.tab,
            thread: place.thread,
            handed: None,
            prompt: prompt.clone(),
        }
    }

    /// Whether `other` is the same prompt for the same place.
    fn is_same(&self, other: &Head) -> bool {
        (&self.conversation, &self.tab, &self.thread) == (&other.conversation, &other.tab, &other.thread)
            && self.prompt == other.prompt
    }
}

#[derive(Debug, Clone)]
struct Waiting {
    head: Head,
    file: String,
    bytes: usize,
    delivery: Delivery,
    disk: OnDisk,
    /// That the disk already says it was handed over, though it was not yet.
    ahead: Option<Handed>,
    noting: Option<Noting>,
    /// No session that starts again would find it, so the next one that starts tells of it.
    stray: bool,
}

/// Where a prompt goes: its conversation or tab, either of which finds it after a restart, or where its agent had no
/// id for the conversation yet, its thread.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Place {
    pub conversation: Option<String>,
    pub tab: Option<String>,
    pub thread: Option<String>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stand {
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
pub struct Due {
    pub key: String,
    pub prompt: Prompt,
    pub conversation: Option<String>,
    pub handed: Option<Handed>,
    pub unclear: bool,
    /// Its file was damaged, so its text is not known.
    pub damaged: bool,
}

/// The kept prompts, locked; each change leaves them whole, so a panic leaves nothing to repair.
pub fn lock(kept: &std::sync::Mutex<Kept>) -> std::sync::MutexGuard<'_, Kept> {
    ide_core::LockRepairing::lock_repairing(kept, "the waiting prompts", |_| {})
}

/// The prompts the server answers for until their agents show that they took them.
#[derive(Default)]
pub struct Kept {
    dir: Option<PathBuf>,
    waiting: Vec<Waiting>,
    /// The files of prompts let go that could not be removed yet.
    left: Vec<Left>,
    next: u64,
    /// The folder could not be read, so no prompt is kept until it can.
    blind: bool,
    agents: HashMap<u64, (ProcessId, Option<Process>)>,
    /// The client and session of each feed opened under a key, by that key, which a client that connects again opens
    /// its feed under anew.
    feeds: HashMap<String, (u64, u64)>,
    /// Told of each note that is on the disk, while such notes are put off.
    noted: Option<Noted>,
}

impl Kept {
    /// Keeps the prompts in `dir` from now on, taking in those it holds.
    pub fn keep_in(&mut self, dir: PathBuf) {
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
    pub fn give_up(&mut self, before: SystemTime, is_open: impl Fn(&str) -> bool) {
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
    pub fn add(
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
        let live = || others().filter(|waiting| waiting.delivery.is_queued());
        let held: usize = live().map(|waiting| waiting.bytes).sum();
        let kept: usize = others().map(|waiting| waiting.bytes).sum();
        let no_room = live().count() >= PROMPTS || (held > 0 && held + bytes > PROMPT_BYTES);
        if no_room || others().count() >= KEPT || (kept > 0 && kept + bytes > KEPT_BYTES) {
            return Err(full());
        }
        self.forget(key);
        self.next += 1;
        let head = Head::new(key, self.next, place, prompt);
        self.waiting.push(Waiting {
            file: disk::name_of(&head),
            head,
            bytes,
            delivery: Delivery::new(queued, asker),
            disk: OnDisk::Nothing,
            ahead: None,
            noting: None,
            stray: false,
        });
        Ok(())
    }

    /// Has the prompt of call `key` on the disk; one that cannot be is let go, and why.
    pub fn write(&mut self, key: &str) -> Result<(), Refusal> {
        let dir = self.dir.as_deref();
        let Some(waiting) = self.waiting.iter_mut().find(|waiting| waiting.head.key == key) else {
            return Ok(());
        };
        waiting.settle();
        if (waiting.disk.has_file() && waiting.ahead.is_none()) || store(dir, waiting) {
            return Ok(());
        }
        self.forget(key);
        Err(unkept())
    }

    /// Notes on the disk that the prompt of `turn` in session `session` goes to its agent now, in one write with the
    /// prompt where that is not there yet; why it has to wait where it cannot, or while the note is put off.
    pub fn hand(&mut self, session: u64, turn: TurnId) -> Result<(), Wait> {
        let (dir, handed) = (self.dir.as_deref(), self.handed_now(session));
        let Some(waiting) = (self.waiting.iter_mut()).find(|waiting| waiting.delivery.turn_in(session) == Some(turn))
        else {
            return Ok(());
        };
        if waiting.noting.as_ref().is_some_and(Noting::is_under_way) && self.noted.is_some() {
            return Err(Wait::Noting);
        }
        let was_noting = waiting.noting.is_some();
        let before = waiting.disk;
        waiting.settle();
        if waiting.head.handed.is_some() {
            return Ok(());
        }
        let refused = || Wait::Told(Explained(held_back().to_owned()));
        if was_noting {
            waiting.disk = before;
            return Err(refused());
        }
        if let Some(ahead) = waiting.ahead.take_if(|ahead| ahead.agent == handed.agent) {
            waiting.head.handed = Some(ahead);
            return Ok(());
        }
        if let (Some(dir), Some(noted)) = (dir, &self.noted) {
            waiting.note(dir, handed, session, Noted::clone(noted));
            return Err(Wait::Noting);
        }
        waiting.head.handed = Some(handed);
        if store(dir, waiting) {
            return Ok(());
        }
        waiting.head.handed = None;
        waiting.disk = before;
        Err(refused())
    }

    /// That a prompt goes to the agent of session `session` now.
    fn handed_now(&self, session: u64) -> Handed {
        Handed {
            at: SystemTime::now(),
            agent: self.agents.get(&session).and_then(|(_, agent)| *agent),
        }
    }

    /// The agent of session `session` runs as `id`, whose process `process` finds where it is another than before.
    pub fn runs_as(&mut self, session: u64, id: ProcessId, process: impl FnOnce() -> Option<Process>) {
        if self.agents.get(&session).is_none_or(|(known, _)| *known != id) {
            self.agents.insert(session, (id, process()));
        }
    }

    /// Session `session` goes by `conversation`, which its prompts are found by later.
    pub fn named(&mut self, session: u64, conversation: &str) {
        let dir = self.dir.as_deref();
        for waiting in &mut self.waiting {
            if waiting.delivery.turn_in(session).is_some() && waiting.head.conversation.is_none() {
                waiting.settle();
                waiting.head.conversation = Some(conversation.to_owned());
                if waiting.disk.has_file() {
                    store(dir, waiting);
                }
            }
        }
    }

    /// Takes in where the prompts of session `session` stand, whose agent runs; once the agent took another prompt,
    /// what its thread told as unclear is the user's to send again.
    pub fn heard(&mut self, session: u64, stand: impl Fn(TurnId) -> Stand) {
        let dir = self.dir.as_deref();
        let mut went_on = false;
        for waiting in &mut self.waiting {
            let Some(turn) = waiting.delivery.turn_in(session) else {
                continue;
            };
            let stand = stand(turn);
            if stand != Stand::Goes {
                waiting.settle();
            }
            match stand {
                Stand::Waits if waiting.head.handed.is_some() => {
                    waiting.head.handed = None;
                    store(dir, waiting);
                }
                Stand::Unclear => unclear(dir, waiting, session),
                Stand::Taken => went_on = true,
                _ => {}
            }
        }
        self.let_go(|waiting| match waiting.delivery.turn_in(session) {
            Some(turn) => matches!(stand(turn), Stand::Taken | Stand::Over | Stand::Absent),
            None => went_on && waiting.delivery.is_told_in(session),
        });
    }

    /// Takes in where the prompts of session `session` stood as its agent went away by itself: those it took are let go,
    /// those whose client `follows` the session or lost its connection go back to it ([`Kept::heard_end`]), the others
    /// wait for their conversation to run again; whether one of them may have been taken.
    pub fn gone(&mut self, session: u64, stand: impl Fn(TurnId) -> Stand, follows: impl Fn(u64) -> bool) -> bool {
        let dir = self.dir.as_deref();
        let mut open = false;
        let mut over = Vec::new();
        for waiting in &mut self.waiting {
            let Some(turn) = waiting.delivery.turn_in(session) else {
                continue;
            };
            waiting.settle();
            match stand(turn) {
                Stand::Taken | Stand::Over => over.push(waiting.head.key.clone()),
                Stand::Unclear => unclear(dir, waiting, session),
                Stand::Open => {
                    open = true;
                    waiting.delivery.rest();
                }
                // A client that comes back may hand it to the user, so it never goes again by itself.
                Stand::Waits | Stand::Goes if waiting.delivery.hand_back(&follows) => {
                    waiting.head.handed = None;
                    store_unclear(dir, waiting);
                }
                Stand::Waits | Stand::Goes | Stand::Absent => {
                    waiting.delivery.rest();
                    let is_noted = waiting.head.handed.take().is_some() || waiting.ahead.is_some();
                    if is_noted || !waiting.disk.has_file() {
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
    pub fn ended(&mut self, session: u64, by: Option<u64>) {
        self.let_go(|waiting| {
            let back = waiting.delivery.back().filter(|back| back.session == session);
            waiting.delivery.turn_in(session).is_some() || back.is_some_and(|back| Some(back.asker.client) == by)
        });
        for waiting in &mut self.waiting {
            waiting.delivery.drop_back(session, None);
        }
        self.agents.remove(&session);
        self.feeds.retain(|_, (_, followed)| *followed != session);
    }

    /// Lets go of the prompts for `place`, whose tab the user closed.
    pub fn closed(&mut self, place: &Place) {
        self.let_go(|waiting| place.holds(&waiting.head));
    }

    /// Lets go of the prompt of call `key`.
    pub fn forget(&mut self, key: &str) {
        self.let_go(|waiting| waiting.head.key == key);
    }

    /// The kept prompts by the keys of their calls.
    pub fn prompts(&self) -> impl Iterator<Item = (&str, &Prompt)> {
        (self.waiting.iter())
            .filter(|waiting| !waiting.disk.is_damaged())
            .map(|waiting| (waiting.head.key.as_str(), &waiting.head.prompt))
    }

    fn let_go(&mut self, done: impl Fn(&Waiting) -> bool) {
        if !self.waiting.iter().any(&done) {
            return;
        }
        let (mut gone, kept): (Vec<Waiting>, Vec<Waiting>) =
            std::mem::take(&mut self.waiting).into_iter().partition(done);
        gone.iter_mut().for_each(Waiting::settle);
        self.waiting = kept;
        if let Some(dir) = &self.dir {
            let written = gone.iter().filter(|waiting| waiting.disk.has_file());
            self.left
                .extend(written.filter_map(|waiting| disk::let_go(dir, waiting)));
        }
    }

    /// Brings the disk up to where the prompts stand, where it did not take that before.
    pub fn catch_up(&mut self) {
        let dir = self.dir.as_deref();
        for waiting in self.waiting.iter_mut().filter(|waiting| waiting.disk.is_behind()) {
            store_unclear(dir, waiting);
        }
        if let Some(dir) = dir {
            self.left.retain(|left| left.remove(dir).is_err());
        }
    }

    /// The thread of session `session`, which nobody saw, told of no unclear prompt.
    pub fn untold(&mut self, session: u64) {
        for waiting in &mut self.waiting {
            waiting.delivery.untell(session);
        }
    }

    /// The prompts for `place`, which runs again, in their order, each once, with those nobody comes back to.
    pub fn due(&self, place: &Place) -> Vec<Due> {
        (self.waiting.iter())
            .filter(|waiting| waiting.delivery.is_due())
            .filter(|waiting| place.holds(&waiting.head) || waiting.stray)
            .map(|waiting| Due {
                key: waiting.head.key.clone(),
                prompt: waiting.head.prompt.clone(),
                conversation: waiting.head.conversation.clone(),
                handed: waiting.head.handed.clone(),
                unclear: waiting.delivery.is_unclear() || !place.holds(&waiting.head),
                damaged: waiting.disk.is_damaged(),
            })
            .collect()
    }

    /// Notes that the prompt of call `key` goes as turn `turn` of session `session` now, for the first time or again;
    /// `None` takes that back.
    pub fn queued(&mut self, key: &str, queued: Option<(u64, TurnId)>) {
        if let Some(waiting) = self.waiting.iter_mut().find(|waiting| waiting.head.key == key) {
            match queued {
                Some(queued) if waiting.delivery.queue(queued) => waiting.head.handed = None,
                Some(_) => {}
                None => waiting.delivery.rest(),
            }
        }
    }

    /// Corrects the session and turn the prompt of call `key` goes as.
    pub fn queued_as(&mut self, key: &str, queued: (u64, TurnId)) {
        if let Some(waiting) = self.waiting.iter_mut().find(|waiting| waiting.head.key == key) {
            waiting.delivery.queue(queued);
        }
    }

    /// Counts the prompt of call `key` as unclear, which the thread of session `session` tells.
    pub fn unclear(&mut self, key: &str, session: u64) {
        let dir = self.dir.as_deref();
        if let Some(waiting) = self.waiting.iter_mut().find(|waiting| waiting.head.key == key) {
            unclear(dir, waiting, session);
        }
    }

    /// Whether the server answers for the prompt of call `key`: it waits, goes out or is found out about; not one that
    /// stayed unclear.
    pub fn holds(&self, key: &str) -> bool {
        (self.waiting.iter()).any(|waiting| waiting.head.key == key && !waiting.delivery.is_unclear())
    }

    pub fn is_unclear(&self, key: &str) -> bool {
        (self.waiting.iter()).any(|waiting| waiting.head.key == key && waiting.delivery.is_unclear())
    }

    /// Whether the prompt of call `key` with `print` stayed unclear, `None` where none is kept; a server of 1.0.48 kept it
    /// under the client's id alone, which an iPhone's command may share.
    pub fn is_unclear_as(&self, key: &str, print: &str) -> Option<bool> {
        let bare = key.split_once(':').map(|(_, once)| once);
        let found = (self.waiting.iter()).find(|waiting| {
            let head = &waiting.head;
            head.key == key
                || (Some(head.key.as_str()) == bare && noted_print(self::print(&head.prompt.message)) == print)
        })?;
        Some(found.delivery.is_unclear())
    }

    /// The turn the prompt of call `key` waits as in session `session`.
    pub fn queued_as_in(&self, key: &str, session: u64) -> Option<TurnId> {
        let waiting = self.waiting.iter().find(|waiting| waiting.head.key == key)?;
        waiting.delivery.turn_in(session)
    }

    /// The session the prompt of call `key` waits in, in this run of the server.
    #[cfg(any(test, feature = "testing"))]
    pub fn queued_in(&self, key: &str) -> Option<u64> {
        let waiting = self.waiting.iter().find(|waiting| waiting.head.key == key)?;
        match waiting.delivery {
            Delivery::Queued { session, .. } => Some(session),
            Delivery::Resting { .. } | Delivery::Unclear { .. } => None,
        }
    }

    /// Where the prompts go that wait for their conversation to run again, each place once, oldest first, with the
    /// agents that may still take one of them.
    pub fn places(&self) -> Vec<(Place, Vec<Process>)> {
        let mut places: Vec<(Place, Vec<Process>)> = Vec::new();
        for waiting in (self.waiting.iter()).filter(|waiting| waiting.delivery.is_resting()) {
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
    if waiting.delivery.tell_unclear(session) {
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

/// What tells a user message from another: its text and its images' bytes.
pub fn print(message: &UserMessage) -> String {
    print_of(&message.text, &message.attachments)
}

pub fn print_of(text: &str, attachments: &[Attachment]) -> String {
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
pub fn noted_print(print: String) -> String {
    match print.len() > NOTED {
        true => format!("{}:{:016x}", print.len(), fnv(print.as_bytes())),
        false => print,
    }
}

/// How many user messages of `thread` have the [`noted_print`] `noted`, or the whole print an earlier server noted.
pub fn count_noted(thread: &Thread, noted: &str) -> usize {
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

pub fn count_prints(thread: &Thread, print: &str) -> usize {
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
