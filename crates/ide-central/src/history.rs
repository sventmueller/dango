//! The conversation of the central agent (docs/phase-43.md, E630): one for the user, kept in parts, as the agent begins
//! anew each night with little of what came before.

use std::collections::BTreeSet;
use std::io;
use std::sync::Arc;

use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use splat_i18n::t;

use crate::seal::{Vault, random};
use crate::wire::{
    CardState, DraftAttachment, Entries, ExportedFile, Marks, ProjectRef, Said, Spent, TalkEntry, TaskState, WorkFile,
};

/// How many entries a part may have; an entry's id tells its part.
const SPAN: u64 = 1_000_000;
/// How many entries an answer holds.
pub const PAGE: usize = 100;
/// How long a call of a client is known again, in seconds: a phone repeats one until it gets an answer.
const KNOWN_FOR: u64 = 365 * 24 * 60 * 60;
/// The most calls that are known again, as each change of a part writes all of them.
const KNOWN: usize = 10_000;
/// The hour of the night at which a new day begins for it, in seconds.
const NIGHT: u64 = 4 * 60 * 60;

/// How long the conversation is kept unless the user says otherwise.
pub const DAYS: u32 = 365;

/// A call that said something, by the start of its hash, and when it came, in seconds since 1970.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct Known(u64, u64);

impl Known {
    fn new(once: &str, now: u64) -> Known {
        let hash = digest(&SHA256, once.as_bytes());
        let start = hash.as_ref().iter().take(8);
        Known(start.fold(0, |mark, byte| mark << 8 | u64::from(*byte)), now)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Part {
    number: u64,
    /// In seconds since 1970.
    began: u64,
    /// What the agent was told of the part before.
    summary: String,
    marks: Marks,
    spent: Spent,
    /// The entries of earlier parts that still change: open cards and work under way.
    follows: Vec<u64>,
    /// What the user said before this part began and got no answer to yet.
    #[serde(default)]
    carried: Vec<TalkEntry>,
    /// The calls that said something, as parts kept them before `known`.
    #[serde(default)]
    once: Vec<String>,
    #[serde(default)]
    known: Vec<Known>,
    entries: Vec<TalkEntry>,
}

fn name(number: u64) -> String {
    format!("talk-{number:08}")
}

fn number(name: &str) -> Option<u64> {
    name.strip_prefix("talk-")?.parse().ok()
}

/// Whether `name` is that of a part.
pub(crate) fn is_part(name: &str) -> bool {
    number(name).is_some_and(|number| self::name(number) == name)
}

/// What the name of a file the user attached begins with.
const ATTACHED: &str = "said-";

fn attached(number: u64) -> String {
    format!("{ATTACHED}{number:08}-")
}

/// Whether `name` is that of a file the user attached.
pub(crate) fn is_attached(name: &str) -> bool {
    let parts = name.strip_prefix(ATTACHED).and_then(|rest| rest.split_once('-'));
    parts.is_some_and(|(number, id)| {
        let is_id = (1..=64).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_alphanumeric());
        is_id && number.parse().is_ok_and(|number| attached(number) + id == name)
    })
}

/// How the agent names the file `id` of `entry`, wherever in the conversation that stands.
pub fn handle(entry: u64, id: &str) -> String {
    format!("{entry}-{id}")
}

/// The entry and the id of the file `handle` names.
pub fn of_handle(handle: &str) -> Option<(u64, &str)> {
    let (entry, id) = handle.trim().split_once('-')?;
    Some((entry.parse().ok()?, id))
}

/// What the part `name` with `content` keeps, as it goes to another server: nothing in it changes any more.
pub(crate) fn carried(name: &str, content: &[u8]) -> serde_json::Result<Vec<u8>> {
    let mut part: Part = serde_json::from_slice(content)?;
    let is_own = |entry: &TalkEntry| entry.id / SPAN == part.number;
    if number(name) != Some(part.number) || !part.entries.iter().all(is_own) {
        return Err(serde::de::Error::custom("a part of the conversation is another one"));
    }
    part.follows.clear();
    for entry in &mut part.entries {
        match &mut entry.said {
            Said::Agent { writes, .. } => *writes = false,
            Said::Task(task) => task.state = TaskState::Closed,
            Said::Card(card) if card.state == CardState::Taken => card.state = CardState::Unclear,
            Said::Card(card) if card.state == CardState::Open => {
                card.state = CardState::Discarded;
                t("Verfallen, als die Zentrale umgezogen ist.").clone_into(&mut card.note);
            }
            _ => {}
        }
    }
    serde_json::to_vec(&part)
}

/// The last thing the user said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    pub id: u64,
    pub text: String,
    pub project: Option<ProjectRef>,
    pub spoken: bool,
    pub files: Vec<WorkFile>,
}

pub struct History {
    vault: Arc<Vault>,
    /// The parts there are.
    parts: BTreeSet<u64>,
    now: Part,
    revision: u64,
    /// The revision a client has to know at least to be told of changes alone.
    floor: u64,
    /// Entries of earlier parts that changed since then.
    touched: BTreeSet<u64>,
}

fn full() -> io::Error {
    io::Error::other("this part of the conversation has as many entries as it may")
}

impl History {
    /// What `vault` keeps at the time `now`, in seconds, with revisions from `revision` on; an error where that cannot
    /// be read, so that nothing is written over it.
    pub fn open(vault: Arc<Vault>, now: u64, revision: u64) -> io::Result<History> {
        let parts: BTreeSet<u64> = vault.names()?.iter().filter_map(|name| number(name)).collect();
        let last = parts.last().copied();
        let mut kept: Option<Part> = last.map(|last| vault.read(&name(last))).transpose()?.flatten();
        if let Some(part) = &mut kept {
            let earlier = part.once.drain(..).map(|once| Known::new(&once, now));
            part.known.extend(earlier);
        }
        let mut history = History {
            vault,
            parts,
            now: kept.unwrap_or_else(|| Part {
                number: last.unwrap_or_default() + 1,
                began: now,
                ..Part::default()
            }),
            revision,
            floor: revision,
            touched: BTreeSet::new(),
        };
        history.settle()?;
        Ok(history)
    }

    /// Notes what the end of the server left half done.
    fn settle(&mut self) -> io::Result<()> {
        for id in self.follows() {
            self.change(id, |said| {
                if let Said::Card(card) = said
                    && card.state == CardState::Taken
                {
                    card.state = CardState::Unclear;
                }
            })?;
        }
        let half: Vec<u64> = (self.now.entries.iter())
            .filter(|entry| matches!(entry.said, Said::Agent { writes: true, .. }))
            .map(|entry| entry.id)
            .collect();
        for id in half {
            self.change(id, |said| {
                if let Said::Agent { writes, .. } = said {
                    *writes = false;
                }
            })?;
        }
        Ok(())
    }

    /// Changes the running part once that is saved.
    fn save<T>(&mut self, change: impl FnOnce(&mut Part) -> io::Result<T>) -> io::Result<T> {
        let mut next = self.now.clone();
        let done = change(&mut next)?;
        self.vault.write(&name(next.number), &next)?;
        self.parts.insert(next.number);
        self.now = next;
        Ok(done)
    }

    fn part(&self, number: u64) -> io::Result<Option<Part>> {
        if number == self.now.number {
            return Ok(Some(self.now.clone()));
        }
        if !self.parts.contains(&number) {
            return Ok(None);
        }
        self.vault.read(&name(number))
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Something beside the entries changed, such as that the agent works.
    pub fn stir(&mut self) {
        self.revision += 1;
    }

    pub fn spent(&self) -> Spent {
        self.now.spent
    }

    pub fn marks(&self) -> Marks {
        self.now.marks
    }

    pub fn summary(&self) -> &str {
        &self.now.summary
    }

    /// The entries since the conversation began anew.
    pub fn entries(&self) -> &[TalkEntry] {
        &self.now.entries
    }

    /// What the agent has before it: the entries since it began anew, after those that waited for it then.
    pub fn before_it(&self) -> Vec<TalkEntry> {
        self.now.carried.iter().chain(&self.now.entries).cloned().collect()
    }

    /// The last thing the agent is to answer: what the user said or a search brought.
    pub fn last_asked(&self) -> Option<u64> {
        let asked = self.now.carried.iter().chain(&self.now.entries).rev();
        asked.filter(|entry| asks(&entry.said)).map(|entry| entry.id).next()
    }

    /// What a client that knows `since` lacks, and whether that is all it is to have.
    pub fn since(&self, since: Option<u64>) -> io::Result<(Entries, bool)> {
        let Some(since) = since.filter(|since| (self.floor..=self.revision).contains(since)) else {
            return Ok((self.before(u64::MAX, PAGE)?, true));
        };
        let mut entries = Vec::new();
        for id in &self.touched {
            entries.extend(self.get(*id)?);
        }
        entries.extend(self.now.entries.iter().cloned());
        entries.retain(|entry| entry.revision > since);
        let earlier = false;
        Ok((Entries { entries, earlier }, false))
    }

    /// The last `most` entries before the one with the id `before`.
    pub fn before(&self, before: u64, most: usize) -> io::Result<Entries> {
        let mut found: Vec<TalkEntry> = Vec::new();
        let numbers = self.parts.iter().copied().chain([self.now.number]);
        let numbers: BTreeSet<u64> = numbers.filter(|number| number * SPAN < before).collect();
        for number in numbers.into_iter().rev() {
            let Some(part) = self.part(number)? else { continue };
            for entry in part.entries.into_iter().rev().filter(|entry| entry.id < before) {
                if found.len() == most {
                    found.reverse();
                    return Ok(Entries {
                        entries: found,
                        earlier: true,
                    });
                }
                found.push(entry);
            }
        }
        found.reverse();
        Ok(Entries {
            entries: found,
            earlier: false,
        })
    }

    /// The latest entries that hold `text`, and whose content stands in the parts they are from.
    pub fn search(&self, text: &str) -> io::Result<(Entries, Marks)> {
        let text = text.trim().to_lowercase();
        let (mut found, mut marks) = (Entries::default(), Marks::default());
        if text.is_empty() {
            return Ok((found, marks));
        }
        let numbers: BTreeSet<u64> = self.parts.iter().copied().chain([self.now.number]).collect();
        for number in numbers.into_iter().rev() {
            let Some(part) = self.part(number)? else { continue };
            let holds = |entry: &TalkEntry| words(&entry.said).to_lowercase().contains(&text);
            for entry in part.entries.into_iter().rev().filter(holds) {
                if found.entries.len() == PAGE {
                    found.earlier = true;
                    return Ok((found, marks));
                }
                found.entries.push(entry);
                marks = marks.with(part.marks);
            }
        }
        Ok((found, marks))
    }

    pub fn get(&self, id: u64) -> io::Result<Option<TalkEntry>> {
        let number = id / SPAN;
        if number == self.now.number {
            return Ok(self.now.entries.iter().find(|entry| entry.id == id).cloned());
        }
        let part = self.part(number)?;
        Ok(part.and_then(|part| part.entries.into_iter().find(|entry| entry.id == id)))
    }

    /// Adds `said` at the time `now`; its id.
    pub fn add(&mut self, said: Said, now: u64) -> io::Result<u64> {
        let revision = self.revision + 1;
        let id = self.save(|part| {
            let id = part.entries.last().map_or(part.number * SPAN, |last| last.id) + 1;
            (id / SPAN == part.number).then_some(()).ok_or_else(full)?;
            part.entries.push(TalkEntry {
                id,
                at: now,
                revision,
                said,
            });
            Ok(id)
        })?;
        self.revision = revision;
        Ok(id)
    }

    /// Adds `input`, what the user says, unless the call `once` did already; its id then.
    pub fn say(&mut self, once: &str, input: Said, now: u64) -> io::Result<Option<u64>> {
        let call = Known::new(once, now);
        let known = &mut self.now.known;
        if known.iter().any(|known| known.0 == call.0) {
            return Ok(None);
        }
        // Saved together with the entry.
        known.retain(|known| now.saturating_sub(known.1) <= KNOWN_FOR);
        known.push(call);
        let surplus = known.len().saturating_sub(KNOWN);
        known.drain(..surplus);
        let added = self.add(input, now);
        if added.is_err() {
            self.now.known.pop();
        }
        added.map(Some)
    }

    /// [`History::say`] with `files`, each by its name and content, which are sealed before the entry that names them.
    pub fn say_with(
        &mut self,
        once: &str,
        mut input: Said,
        files: Vec<(String, Vec<u8>)>,
        now: u64,
    ) -> io::Result<Option<u64>> {
        let call = Known::new(once, now);
        if self.now.known.iter().any(|known| known.0 == call.0) {
            return Ok(None);
        }
        let mut sealed = Vec::new();
        let said = self.seal(files, &mut sealed).and_then(|named| {
            if let Said::User { files, .. } = &mut input {
                *files = named;
            }
            self.say(once, input, now)
        });
        if said.is_err() {
            for name in sealed {
                if let Err(error) = self.vault.remove(&name) {
                    ide_core::diag::report("dropping a file of a message that was not kept", error);
                }
            }
        }
        said
    }

    /// Seals `files` beside the running part; `sealed` gets the name of each once it may be there.
    fn seal(&self, files: Vec<(String, Vec<u8>)>, sealed: &mut Vec<String>) -> io::Result<Vec<DraftAttachment>> {
        let mut named = Vec::new();
        for (name, content) in files {
            let id = random::<8>()?;
            let size = u64::try_from(content.len()).unwrap_or(u64::MAX);
            let kept = attached(self.now.number) + &id;
            sealed.push(kept.clone());
            self.vault.write_bytes(&kept, content)?;
            named.push(DraftAttachment { id, name, size });
        }
        Ok(named)
    }

    /// The file `id` the user attached to what they said in `entry`, with its content; none where either is gone.
    pub fn file(&self, entry: u64, id: &str) -> io::Result<Option<(DraftAttachment, Vec<u8>)>> {
        let Some(TalkEntry {
            said: Said::User { files, .. },
            ..
        }) = self.get(entry)?
        else {
            return Ok(None);
        };
        let Some(file) = files.into_iter().find(|file| file.id == id) else {
            return Ok(None);
        };
        let content = self.vault.read_bytes(&(attached(entry / SPAN) + id))?;
        Ok(content.map(|content| (file, content)))
    }

    /// Removes what the user attached in the part `number`, before that goes itself, so that an error leaves nothing
    /// nobody would remove.
    fn drop_files(&self, number: u64) -> io::Result<()> {
        let of_part = attached(number);
        for name in self.vault.names()? {
            if name.starts_with(&of_part) {
                self.vault.remove(&name)?;
            }
        }
        Ok(())
    }

    /// Changes the entry `id` where it still is one; whether that made a difference.
    pub fn change(&mut self, id: u64, change: impl FnOnce(&mut Said)) -> io::Result<bool> {
        let Some(entry) = self.get(id)? else {
            return Ok(false);
        };
        let mut next = entry.clone();
        change(&mut next.said);
        if next == entry {
            return Ok(false);
        }
        next.revision = self.revision + 1;
        let revision = next.revision;
        let put = |part: &mut Part| {
            if let Some(kept) = part.entries.iter_mut().find(|entry| entry.id == id) {
                *kept = next;
            }
        };
        let number = id / SPAN;
        if number == self.now.number {
            self.save(|part| {
                put(part);
                Ok(())
            })?;
        } else {
            let Some(mut part) = self.part(number)? else {
                return Ok(false);
            };
            put(&mut part);
            self.vault.write(&name(number), &part)?;
            self.touched.insert(id);
        }
        self.revision = revision;
        Ok(true)
    }

    /// Shows `text` as what the agent wrote so far in the entry `id`, which is saved once it is done.
    pub fn show(&mut self, id: u64, text: &str) {
        self.revision += 1;
        let revision = self.revision;
        let entry = self.now.entries.iter_mut().find(|entry| entry.id == id);
        if let Some(entry) = entry
            && let Said::Agent { text: shown, .. } = &mut entry.said
        {
            text.clone_into(shown);
            entry.revision = revision;
        }
    }

    /// The last thing the user said since the conversation began anew.
    pub fn last_input(&self) -> Option<Input> {
        let all = self.now.carried.iter().chain(&self.now.entries);
        all.rev().find_map(|entry| match &entry.said {
            Said::User {
                text,
                project,
                spoken,
                files,
            } => Some(Input {
                id: entry.id,
                text: text.clone(),
                project: project.clone(),
                spoken: *spoken,
                files: (files.iter().cloned())
                    .map(|file| WorkFile { entry: entry.id, file })
                    .collect(),
            }),
            _ => None,
        })
    }

    /// Whether the agent still owes an answer to something the user said or a search brought.
    pub fn is_unanswered(&self) -> bool {
        let all = self.now.carried.iter().chain(&self.now.entries);
        let answers = all.rev().find_map(|entry| match entry.said {
            Said::User { .. } | Said::Found { .. } => Some(true),
            Said::Agent { .. } | Said::Notice { .. } => Some(false),
            _ => None,
        });
        answers.unwrap_or_default()
    }

    /// The last answer of the agent, or notice that none came; what was asked after it still waits.
    pub fn answered(&self) -> u64 {
        let mut all = self.now.entries.iter().rev();
        let last = all.find(|entry| matches!(entry.said, Said::Agent { .. } | Said::Notice { .. }));
        last.map_or(0, |entry| entry.id)
    }

    /// Notes that content with `marks` comes before the agent.
    pub fn mark(&mut self, marks: Marks) -> io::Result<()> {
        let next = self.now.marks.with(marks);
        if next == self.now.marks {
            return Ok(());
        }
        self.revision += 1;
        self.save(|part| {
            part.marks = next;
            Ok(())
        })
    }

    pub fn spend(&mut self, spent: Spent) -> io::Result<()> {
        self.revision += 1;
        self.save(|part| {
            part.spent.add(spent);
            Ok(())
        })
    }

    /// The entries that may still change by themselves: open cards, work that was given.
    pub fn follows(&self) -> Vec<u64> {
        let own = self.now.entries.iter().filter(|entry| moves(&entry.said));
        self.now
            .follows
            .iter()
            .copied()
            .chain(own.map(|entry| entry.id))
            .collect()
    }

    /// Whether a night passed since this part began, so that it is time to begin anew.
    pub fn is_due(&self, now: u64) -> bool {
        self.has_talk() && day(now) != day(self.now.began)
    }

    /// Whether it is so long ago that the agent cannot go on with it.
    pub fn is_overdue(&self, now: u64) -> bool {
        self.is_due(now) && now.saturating_sub(self.now.began) > 3 * 24 * 60 * 60
    }

    fn has_talk(&self) -> bool {
        (self.now.entries.iter()).any(|entry| !matches!(entry.said, Said::Anew { .. }))
    }

    /// Begins anew with `summary` of what came before, whose marks it takes over, and `marks` of what else the agent
    /// begins with. What still goes on is followed further, and what was asked after the entry `heard` stays to be
    /// answered.
    pub fn begin(&mut self, (summary, marks): (String, Marks), heard: u64, now: u64) -> io::Result<()> {
        let mut follows = Vec::new();
        for id in self.follows() {
            if self.get(id)?.is_some_and(|entry| moves(&entry.said)) {
                follows.push(id);
            }
        }
        let carried = self.before_it().into_iter();
        let carried: Vec<TalkEntry> = carried.filter(|entry| entry.id > heard && asks(&entry.said)).collect();
        let marks = if summary.is_empty() && carried.is_empty() {
            marks
        } else {
            marks.with(self.now.marks)
        };
        let next = Part {
            number: self.now.number + 1,
            began: now,
            summary: summary.clone(),
            marks,
            follows,
            carried,
            // A call that is repeated later must not count twice.
            known: self.now.known.clone(),
            ..Part::default()
        };
        self.start(next)?;
        self.add(Said::Anew { summary }, now).map(drop)
    }

    fn start(&mut self, part: Part) -> io::Result<()> {
        self.vault.write(&name(part.number), &part)?;
        // What changed in the part before is told as a change of an earlier one.
        self.touched.extend(self.now.entries.iter().map(|entry| entry.id));
        self.parts.insert(part.number);
        self.now = part;
        self.revision += 1;
        Ok(())
    }

    /// Deletes all of it. After an error what could not be deleted is still there, for the user and the next attempt.
    pub fn clear(&mut self, now: u64) -> io::Result<()> {
        let gone = self.parts.clone();
        self.start(Part {
            number: self.now.number + 1,
            began: now,
            known: self.now.known.clone(),
            ..Part::default()
        })?;
        self.touched.clear();
        self.floor = self.revision;
        let mut done = Ok(());
        for number in gone {
            match self.drop_files(number).and_then(|()| self.vault.remove(&name(number))) {
                Ok(()) => drop(self.parts.remove(&number)),
                Err(error) => done = done.and(Err(error)),
            }
        }
        done
    }

    /// Deletes the parts that ended more than `days` ago.
    pub fn prune(&mut self, days: u32, now: u64) -> io::Result<()> {
        let oldest = now.saturating_sub(u64::from(days) * 24 * 60 * 60);
        for number in self.parts.clone() {
            if number == self.now.number {
                break;
            }
            let part = self.part(number)?;
            let last = part.map(|part| part.entries.last().map_or(part.began, |entry| entry.at));
            if last.is_some_and(|last| last >= oldest) {
                break;
            }
            self.drop_files(number)?;
            self.vault.remove(&name(number))?;
            self.parts.remove(&number);
            self.touched.retain(|id| id / SPAN != number);
            self.revision += 1;
            self.floor = self.revision;
        }
        Ok(())
    }

    /// The part `number`, or the first after it, as a file in Markdown, and the number of the one after that.
    pub fn export(&self, number: u64) -> io::Result<(Option<ExportedFile>, Option<u64>)> {
        let mut rest = self.parts.range(number..).copied();
        let Some(number) = rest.next() else {
            return Ok((None, None));
        };
        let file = self.part(number)?.map(|part| ExportedFile {
            name: format!("{}-{number}.md", date(part.began)),
            text: markdown(&part.entries),
        });
        Ok((file, rest.next()))
    }
}

/// `entries` as a document for the user.
fn markdown(entries: &[TalkEntry]) -> String {
    let told = entries.iter().filter_map(|entry| match &entry.said {
        Said::User { text, files, .. } => {
            let names = files.iter().map(|file| format!("*{}*", file.name));
            let parts = Some(text.clone())
                .filter(|text| !text.is_empty())
                .into_iter()
                .chain(names);
            Some(format!("**›** {}", parts.collect::<Vec<_>>().join("\n\n")))
        }
        Said::Agent { text, agent, .. } if !text.is_empty() => Some(format!("**{agent}:** {text}")),
        Said::Task(task) => Some(format!("**{} · {}:** {}", task.project.name, task.agent, task.text)),
        Said::Found { connection, text, .. } => Some(format!("**{connection}:** {text}")),
        Said::Notice { text } | Said::Step { text, .. } | Said::Noted { text, .. } | Said::Barred { text, .. } => {
            Some(format!("*{text}*"))
        }
        Said::Drafted { title, .. } => Some(format!("*{title}*")),
        Said::Anew { .. } | Said::Card(_) | Said::Agent { .. } | Said::Unknown => None,
    });
    told.collect::<Vec<_>>().join("\n\n") + "\n"
}

/// Whether an entry wants an answer of the agent.
fn asks(said: &Said) -> bool {
    matches!(said, Said::User { .. } | Said::Found { .. })
}

/// Whether an entry may still change by itself.
fn moves(said: &Said) -> bool {
    match said {
        Said::Card(card) => matches!(card.state, CardState::Open | CardState::Taken),
        Said::Task(task) => task.state != TaskState::Closed,
        _ => false,
    }
}

/// The words of an entry a search looks through.
fn words(said: &Said) -> String {
    match said {
        Said::User { text, files, .. } => {
            let names = files.iter().map(|file| file.name.as_str());
            std::iter::once(text.as_str())
                .chain(names)
                .collect::<Vec<_>>()
                .join("\n")
        }
        Said::Agent { text, .. }
        | Said::Step { text, .. }
        | Said::Noted { text, .. }
        | Said::Notice { text }
        | Said::Found { text, .. }
        | Said::Drafted { title: text, .. }
        | Said::Barred { text, .. }
        | Said::Anew { summary: text } => text.clone(),
        Said::Task(task) => format!("{}\n{}\n{}\n{}", task.project.name, task.title, task.text, task.line),
        Said::Card(card) => match &card.ask {
            crate::wire::CardAsk::Work { text, project, .. } => {
                format!("{}\n{text}", project.as_ref().map_or("", |project| &project.name))
            }
            crate::wire::CardAsk::Search {
                connection, arguments, ..
            } => format!("{connection}\n{arguments}"),
            crate::wire::CardAsk::Calendar { question, text, .. } => format!("{question}\n{text}"),
            crate::wire::CardAsk::Unknown => String::new(),
        },
        Said::Unknown => String::new(),
    }
}

/// The day `seconds` falls on in the user's time zone, where the night still counts to the day before.
fn day(seconds: u64) -> Option<(i32, i32)> {
    let tm = ide_core::clock::local_tm(seconds.saturating_sub(NIGHT))?;
    Some((tm.tm_year, tm.tm_yday))
}

fn date(seconds: u64) -> String {
    ide_core::clock::local_tm(seconds).map_or_else(String::new, |tm| {
        format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday)
    })
}

#[cfg(test)]
mod tests;
