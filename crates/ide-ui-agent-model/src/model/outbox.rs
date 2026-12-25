//! The tab's outbox (E429): the prompts that have not gone out for sure, with their command and stage, and the
//! composer's draft beside them, as written per thread to the app's data folder so that a crash or a quit loses none.

use std::path::{Path, PathBuf};

pub use ide_agent_host::reach::ASK_WITHIN;
use ide_thread::{Attachment, UserMessage};
use serde::{Deserialize, Serialize};

/// The most prompts a tab holds back at once (E435).
pub const MAX_PROMPTS: usize = 32;
/// The most bytes of text and attachments a tab holds back at once (E435).
pub const MAX_BYTES: usize = 64 << 20;

/// What a failed read is reported as.
pub const READING: &str = "reading the prompts that had not gone out";

/// What the composer holds once `message`, which did not go out, is back in it, before the text `typed` and the
/// attachments `attached` since.
pub fn returned(message: &UserMessage, typed: &str, attached: Vec<Attachment>) -> (String, Vec<Attachment>) {
    let text = match (message.text.trim().is_empty(), typed.trim().is_empty()) {
        (_, true) => message.text.clone(),
        (true, false) => typed.to_string(),
        (false, false) => format!("{}\n\n{typed}", message.text),
    };
    let mut attachments = message.attachments.clone();
    attachments.extend(attached.into_iter().filter(|a| !message.attachments.contains(a)));
    (text, attachments)
}

/// How far a prompt of the outbox got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// It waits in the tab's queue.
    Queued,
    /// It was handed to the session, which has not said yet whether it went out.
    Sending,
    /// The session did not answer in time, so it may have gone out or not (E424).
    Unclear,
}

/// A prompt of the outbox.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pending {
    pub(crate) message: UserMessage,
    /// The id the prompt goes out under, made before it is sent, so the server runs it at most once (E424).
    #[serde(default)]
    pub(crate) command: Option<String>,
    pub(crate) stage: Stage,
    /// Whether it was sent into the turn that ran, so asking again sends it there again (E457); an outbox that did not
    /// say counts as a prompt of its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) steered: bool,
    /// The editors' unsaved contents the checkpoint before the prompt keeps, so that sending it again after a restart
    /// keeps them too (E424).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) buffers: Vec<Buffer>,
    /// When it was first handed out, in seconds since 1970; `None` where an older outbox did not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) since: Option<u64>,
}

/// Now in seconds since 1970.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

impl Pending {
    /// Whether it was handed out longer ago than its id is asked after, which is `within` (F12).
    pub fn is_stale(&self, within: std::time::Duration) -> bool {
        self.stale_at(now(), within)
    }

    fn stale_at(&self, now: u64, within: std::time::Duration) -> bool {
        self.since
            .is_some_and(|since| now.saturating_sub(since) >= within.as_secs())
    }
}

/// The unsaved contents of one file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Buffer {
    path: PathBuf,
    contents: Contents,
}

/// A buffer's contents: text where they are UTF-8, which keeps the file small, and bytes otherwise.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum Contents {
    Text(String),
    Bytes(Vec<u8>),
}

impl Buffer {
    pub fn of(buffers: &[(PathBuf, Vec<u8>)]) -> Vec<Buffer> {
        (buffers.iter())
            .map(|(path, bytes)| Buffer {
                path: path.clone(),
                contents: String::from_utf8(bytes.clone())
                    .map_or_else(|error| Contents::Bytes(error.into_bytes()), Contents::Text),
            })
            .collect()
    }

    pub fn contents(buffers: &[Buffer]) -> Vec<(PathBuf, Vec<u8>)> {
        (buffers.iter())
            .map(|buffer| {
                let bytes = match &buffer.contents {
                    Contents::Text(text) => text.clone().into_bytes(),
                    Contents::Bytes(bytes) => bytes.clone(),
                };
                (buffer.path.clone(), bytes)
            })
            .collect()
    }
}

/// What the user typed and attached in the composer and has not sent.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Draft {
    pub(crate) text: String,
    #[serde(default)]
    pub(crate) attachments: Vec<Attachment>,
}

impl Draft {
    pub fn new(text: String, attachments: Vec<Attachment>) -> Draft {
        Draft { text, attachments }
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.attachments.is_empty()
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn attachments(&self) -> &[Attachment] {
        &self.attachments
    }
}

/// The outbox of one thread as its file holds it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Saved {
    #[serde(default)]
    pub(crate) pending: Vec<Pending>,
    #[serde(default)]
    pub(crate) draft: Draft,
    /// The agent's id for the session, which finds the outbox again when the thread comes back under another id.
    #[serde(default)]
    pub(crate) session: Option<String>,
    #[serde(default)]
    pub(crate) cwd: Option<PathBuf>,
    #[serde(default)]
    pub(crate) agent: Option<String>,
    /// The tab's folder on this Mac, which tells the copies of two machines' folders apart where `cwd` is the folder
    /// there; an older outbox names none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) folder: Option<PathBuf>,
}

impl Pending {
    pub fn message(&self) -> &UserMessage {
        &self.message
    }
}

impl Saved {
    /// `self` as kept by the tab whose folder on this Mac is `folder`.
    pub fn in_folder(self, folder: PathBuf) -> Saved {
        Saved {
            folder: Some(folder),
            ..self
        }
    }

    pub fn pending(&self) -> &[Pending] {
        &self.pending
    }

    pub fn draft(&self) -> &Draft {
        &self.draft
    }
}

impl Saved {
    /// Whether it is of the folder and the agent of `wanted`.
    fn is_of(&self, wanted: &Wanted) -> bool {
        self.folder.as_ref().or(self.cwd.as_ref()) == Some(&wanted.cwd) && self.agent.as_ref() == Some(&wanted.agent)
    }

    /// This one's prompts and draft before those of `since`, which says whose they are.
    fn and(mut self, since: Saved) -> Saved {
        self.pending.extend(since.pending);
        self.draft.text = match (self.draft.text.trim().is_empty(), since.draft.text.trim().is_empty()) {
            (true, _) => since.draft.text,
            (false, true) => self.draft.text,
            (false, false) => format!("{}\n\n{}", self.draft.text, since.draft.text),
        };
        self.draft.attachments.extend(since.draft.attachments);
        Saved {
            pending: self.pending,
            draft: self.draft,
            session: since.session.or(self.session),
            cwd: since.cwd.or(self.cwd),
            agent: since.agent.or(self.agent),
            folder: since.folder.or(self.folder),
        }
    }
    /// Whether there is nothing to keep, so the file can go.
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty() && self.draft.is_empty()
    }
}

/// What a restored outbox gives the tab back.
#[derive(Debug, Default, PartialEq)]
pub struct Restored {
    /// Prompts for the head of the queue, in their order.
    pub(crate) queue: Vec<UserMessage>,
    /// Prompts handed out under a command whose outcome the server is asked for (E424, E426).
    pub(crate) unclear: Vec<Pending>,
    /// Prompts handed out without a command: whether they went out cannot be asked, so they go back to the user
    /// rather than out a second time.
    pub(crate) give_back: Vec<UserMessage>,
    pub(crate) draft: Draft,
}

impl Restored {
    /// Sorts what `saved` held by what can be done with it after a restart.
    pub fn of(saved: Saved) -> Restored {
        let mut restored = Restored {
            draft: saved.draft,
            ..Restored::default()
        };
        for mut pending in saved.pending {
            match (pending.stage, &pending.command) {
                (Stage::Queued, _) => {
                    // The id of a message that waited for its start names an entry of the timeline before the restart.
                    pending.message.message_id = None;
                    restored.queue.push(pending.message);
                }
                (_, Some(_)) => {
                    pending.stage = Stage::Unclear;
                    pending.since.get_or_insert_with(now);
                    restored.unclear.push(pending);
                }
                (_, None) => restored.give_back.push(pending.message),
            }
        }
        restored
    }
}

/// The bytes `message` holds, as the bound on the outbox counts them.
pub fn size(message: &UserMessage) -> usize {
    message.text.len()
        + message
            .attachments
            .iter()
            .map(|attachment| match attachment {
                Attachment::Image { data, .. } => data.len(),
                Attachment::File { path, .. } => path.as_os_str().len(),
                Attachment::Selection { text, .. } => text.len(),
                Attachment::External { text, label, source } => text.len() + label.len() + source.len(),
                Attachment::Unknown(came) => came.value().to_string().len(),
            })
            .sum::<usize>()
}

/// Whether `message` fits beside `held` within the bounds a thread's outbox keeps, so that it cannot grow without end
/// (E435).
pub fn has_room<'a>(held: impl IntoIterator<Item = &'a UserMessage>, message: &UserMessage) -> bool {
    let (count, bytes) = held
        .into_iter()
        .fold((0, 0), |(count, bytes), held| (count + 1, bytes + size(held)));
    count < MAX_PROMPTS && bytes + size(message) <= MAX_BYTES
}

/// The file of the outbox of the thread `thread` in `dir`; none for an id that is no plain file name.
pub fn file_in(dir: &Path, thread: &str) -> Option<PathBuf> {
    let plain = !thread.is_empty()
        && thread
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    plain.then(|| dir.join(format!("{thread}.json")))
}

/// The folder of the outboxes in the app's data folder.
pub fn dir() -> PathBuf {
    ide_thread::ThreadIndex::default_dir().join("outbox")
}

/// What a tab opening looks for among the outboxes.
#[derive(Debug, Clone)]
pub struct Wanted {
    /// The tab's thread, whose file is its own.
    pub(crate) thread: String,
    /// The agent's session the tab continues, whose outbox may lie under the id an earlier tab gave its thread.
    pub(crate) session: Option<String>,
    /// The tab starts a new conversation: it takes in what tabs of its folder and agent kept that never had a
    /// session, which the layout does not open again.
    pub(crate) fresh: bool,
    pub(crate) cwd: PathBuf,
    pub(crate) agent: String,
    /// The threads of the tabs open now, whose outboxes are theirs.
    pub(crate) open: Vec<String>,
    /// Nobody looks again, so a file of its own that cannot be read is put aside for a later start.
    pub(crate) last: bool,
}

impl Wanted {
    /// What the tab of `thread` looks for, which continues `session` or starts `fresh` in `cwd` with `agent` while
    /// the tabs of `open` are open; `last` where nobody looks again.
    pub fn new(
        thread: String,
        session: Option<String>,
        fresh: bool,
        (cwd, agent): (PathBuf, String),
        open: Vec<String>,
        last: bool,
    ) -> Wanted {
        Wanted {
            thread,
            session,
            fresh,
            cwd,
            agent,
            open,
            last,
        }
    }

    /// `self` where nobody looks again.
    pub fn at_last(self) -> Wanted {
        Wanted { last: true, ..self }
    }
}

/// What a tab opening found among the outboxes.
#[derive(Debug, PartialEq)]
pub enum Found {
    Nothing,
    /// The file of its own thread.
    Own(Saved),
    /// The outbox of its session under another thread's file, to be moved to its own.
    Moved(Saved, PathBuf),
    /// Outboxes of tabs of its folder and agent that never had a session, whose prompts go back to the composer.
    Orphans(Vec<(Saved, PathBuf)>),
    /// The file of its own thread is there and cannot be read, so nothing may take its place.
    Unreadable,
}

/// Looks in `dir` for what `wanted` takes in: its own file first, with what was put aside before, else what its session
/// or, for a new conversation, its folder left elsewhere. Reads the disk.
pub fn find(dir: &Path, wanted: &Wanted) -> Found {
    let Some(own) = file_in(dir, &wanted.thread) else {
        return Found::Nothing;
    };
    let aside = aside(&own);
    let before = read(&aside).unwrap_or_else(|error| {
        ide_core::diag::report(READING, error);
        None
    });
    match (read_own(&own, &aside, wanted.last), before) {
        (Ok(saved), Some(before)) => return Found::Moved(before.and(saved.unwrap_or_default()), aside),
        (Ok(Some(saved)), None) => return Found::Own(saved),
        (Ok(None), None) => {}
        (Err(error), _) => {
            ide_core::diag::report(READING, error);
            return Found::Unreadable;
        }
    }
    if wanted.session.is_none() && !wanted.fresh {
        return Found::Nothing;
    }
    let files = match ide_core::atomic_write::json_files(dir) {
        Ok(files) => files,
        Err(error) => {
            ide_core::diag::report(READING, error);
            return Found::Nothing;
        }
    };
    let mut orphans = Vec::new();
    for path in files {
        let Some(stem) = path.file_stem() else {
            continue;
        };
        if wanted.open.iter().any(|open| stem == open.as_str()) {
            continue;
        }
        let saved = match read(&path) {
            Ok(Some(saved)) => saved,
            Ok(None) => continue,
            Err(error) => {
                ide_core::diag::report(READING, error);
                continue;
            }
        };
        // A copied history has the same session in another folder or on another machine, whose prompts stay there.
        if !saved.is_of(wanted) {
            continue;
        }
        if wanted.session.is_some() && saved.session == wanted.session {
            return Found::Moved(saved, path);
        }
        if wanted.fresh && saved.session.is_none() {
            orphans.push((saved, path));
        }
    }
    if orphans.is_empty() {
        Found::Nothing
    } else {
        Found::Orphans(orphans)
    }
}

/// Reads the outbox in `file`, `None` when there is none.
pub fn read(file: &Path) -> std::io::Result<Option<Saved>> {
    ide_core::atomic_write::read_json(file)
}

/// Reads the tab's own outbox `own`. A damaged one, or with `last` one that cannot be read, goes out of the way of the
/// next write: the damaged one to the copy `read_json` keeps, the other to `aside`.
fn read_own(own: &Path, aside: &Path, last: bool) -> std::io::Result<Option<Saved>> {
    ide_core::main_guard::blocking("reading a kept prompt");
    let error = match read(own) {
        Ok(saved) => return Ok(saved),
        Err(error) => error,
    };
    let to = match error.kind() {
        std::io::ErrorKind::InvalidData => own.with_extension("json.bad"),
        _ if last && !aside.exists() => aside.to_path_buf(),
        _ => return Err(error),
    };
    ide_core::atomic_write::set_aside(own, &to)?;
    ide_core::diag::report(READING, format!("{error}; it is in {} now", to.display()));
    Ok(None)
}

/// Where an outbox that could not be read waits for a later start.
fn aside(own: &Path) -> PathBuf {
    own.with_extension("json.unread")
}

/// Adds `saved` to what the outbox of `wanted` holds, for a tab that ends before it read that back.
pub fn add(dir: &Path, wanted: &Wanted, saved: Saved) -> std::io::Result<()> {
    let Some(own) = file_in(dir, &wanted.thread) else {
        return Ok(());
    };
    match find(dir, wanted) {
        Found::Own(before) => write(&own, &before.and(saved)),
        Found::Moved(before, from) => {
            write(&own, &before.and(saved))?;
            ide_core::atomic_write::remove(&from)
        }
        Found::Nothing | Found::Orphans(_) => write(&own, &saved),
        Found::Unreadable => Err(std::io::Error::other("the outbox from before cannot be read")),
    }
}

/// Writes `saved` as the outbox in `file`, whole or not at all; an empty one takes the file away.
pub fn write(file: &Path, saved: &Saved) -> std::io::Result<()> {
    if saved.is_empty() {
        return ide_core::atomic_write::remove(file);
    }
    let bytes = serde_json::to_vec(saved).map_err(std::io::Error::other)?;
    ide_core::atomic_write::write(file, &bytes)
}

impl super::State {
    /// Whether `message` fits into the tab's outbox beside what it holds (E435).
    pub fn has_room(&self, message: &UserMessage) -> bool {
        let handed = self.turn.outgoing.held().map(|held| &held.message);
        let flying = self.in_flight.iter().map(|pending| &pending.message);
        has_room(self.queue.iter().chain(handed).chain(flying), message)
    }

    /// Notes that `message` is handed to the session now under `command` with the editors' unsaved `buffers`, until
    /// it is settled.
    pub fn outbox_sending(&mut self, message: &UserMessage, command: Option<String>, buffers: Vec<Buffer>) {
        if let Some(command) = &command {
            self.commands.going(command);
        }
        self.in_flight.push(Pending {
            message: message.clone(),
            command,
            stage: Stage::Sending,
            steered: false,
            buffers,
            since: Some(now()),
        });
    }

    /// Notes that `message` is handed into the turn that runs now under `command`, until it is settled.
    pub fn outbox_steering(&mut self, message: &UserMessage, command: String) {
        self.outbox_sending(message, Some(command), Vec::new());
        if let Some(pending) = self.in_flight.last_mut() {
            pending.steered = true;
        }
    }

    /// Notes that the prompt under `command` goes out only once the outbox on the disk holds it (E475).
    pub fn outbox_holding(&mut self, command: &str) {
        self.held.push(command.to_owned());
    }

    /// The outbox with the prompt under `command` was written: whether the prompt is still to go out, which it is not
    /// where the session it was meant for was taken off the tab meanwhile.
    pub fn outbox_released(&mut self, command: &str) -> bool {
        let held = self.held.len();
        self.held.retain(|held| held != command);
        self.held.len() < held
    }

    /// Puts the prompts that did not go out yet back at the head of the queue, in their order.
    pub(super) fn requeue_held(&mut self) {
        if self.held.is_empty() {
            return;
        }
        let held = std::mem::take(&mut self.held);
        let (back, gone) = (std::mem::take(&mut self.in_flight).into_iter())
            .partition(|pending| pending.command.as_ref().is_some_and(|command| held.contains(command)));
        self.in_flight = gone;
        let back: Vec<Pending> = back;
        self.commands.put_before(back.len());
        for (place, pending) in back.iter().enumerate() {
            if let Some(command) = &pending.command {
                self.commands.back(command, place);
            }
        }
        self.queue.splice(0..0, back.into_iter().map(|pending| pending.message));
        self.turn.outgoing.settle();
    }

    /// The prompt handed out under `command` went out or was refused; either way it leaves the outbox.
    pub fn outbox_settled(&mut self, command: &str) {
        if let Some(at) = self.in_flight_of(command) {
            self.in_flight.remove(at);
        }
    }

    /// Whether the prompt handed out under `command` went out is unclear (E424): it stays, for its command to be asked
    /// after.
    pub fn outbox_unclear(&mut self, command: &str) {
        if let Some(at) = self.in_flight_of(command) {
            self.in_flight[at].stage = Stage::Unclear;
        }
    }

    /// The prompts handed out whose outcome is unclear.
    pub fn outbox_unclear_list(&self) -> Vec<Pending> {
        (self.in_flight.iter())
            .filter(|pending| pending.stage == Stage::Unclear)
            .cloned()
            .collect()
    }

    /// Whether prompts wait, are on their way or have an outcome that is unclear.
    pub fn holds_prompts(&self) -> bool {
        !self.queue.is_empty() || self.turn.outgoing.held().is_some() || !self.in_flight.is_empty()
    }

    /// The prompt under `command`: two prompts may say the same, but each has an id of its own.
    fn in_flight_of(&self, command: &str) -> Option<usize> {
        (self.in_flight.iter()).position(|pending| pending.command.as_deref() == Some(command))
    }

    /// The outbox as its file keeps it, with `draft` beside it.
    pub fn outbox(&self, draft: Draft) -> Saved {
        let queued = self.queue.iter().map(|message| Pending {
            message: message.clone(),
            command: None,
            stage: Stage::Queued,
            steered: false,
            buffers: Vec::new(),
            since: None,
        });
        // A server keeps what it took over a quit of the app (E424); what an in-process session took dies with it.
        let kept_elsewhere = self
            .run
            .source
            .tab_session()
            .is_some_and(crate::driven::Driven::outlives_app);
        let handed = (self.turn.outgoing.held())
            .filter(|_| !kept_elsewhere)
            .map(|held| Pending {
                message: held.message.clone(),
                command: None,
                stage: Stage::Sending,
                steered: false,
                buffers: Vec::new(),
                since: None,
            });
        Saved {
            pending: (handed.into_iter())
                .chain(self.in_flight.iter().cloned())
                .chain(queued)
                .collect(),
            draft,
            session: self.thread.session().map(str::to_string),
            cwd: Some(self.thread.cwd().to_path_buf()),
            agent: Some(self.thread.agent().to_string()),
            folder: None,
        }
    }

    /// Takes in what the outbox kept from before a restart: its queue before what was queued since, its unclear
    /// prompts for their command to be asked after; the prompts to give back to the user, and the draft.
    pub fn restore_outbox(&mut self, saved: Saved) -> (Vec<UserMessage>, Draft) {
        let restored = Restored::of(saved);
        self.commands.put_before(restored.queue.len());
        let since = std::mem::replace(&mut self.queue, restored.queue);
        self.queue.extend(since);
        self.in_flight.extend(restored.unclear);
        (restored.give_back, restored.draft)
    }
}

#[cfg(test)]
mod tests;
