//! The tab's outbox (E429): the prompts that have not gone out for sure, with their command and stage, and the
//! composer's draft beside them, as written per thread to the app's data folder so that a crash or a quit loses none.

use std::path::{Path, PathBuf};

use ide_thread::{Attachment, UserMessage};
use serde::{Deserialize, Serialize};

/// The most prompts a tab holds back at once (E435).
pub(crate) const MAX_PROMPTS: usize = 32;
/// The most bytes of text and attachments a tab holds back at once (E435).
pub(crate) const MAX_BYTES: usize = 64 << 20;
/// How long a prompt's id is asked after: well inside the six hours a server remembers ids, after which it would take
/// the id as new (F12).
pub(crate) const ASK_WITHIN: std::time::Duration = std::time::Duration::from_secs(5 * 60 * 60);

/// How far a prompt of the outbox got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Stage {
    /// It waits in the tab's queue.
    Queued,
    /// It was handed to the session, which has not said yet whether it went out.
    Sending,
    /// The session did not answer in time, so it may have gone out or not (E424).
    Unclear,
}

/// A prompt of the outbox.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Pending {
    pub(crate) message: UserMessage,
    /// The id the prompt goes out under, made before it is sent, so the server runs it at most once (E424).
    #[serde(default)]
    pub(crate) command: Option<String>,
    pub(crate) stage: Stage,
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
    /// Whether it was handed out longer ago than its id is asked after (F12).
    pub(crate) fn is_stale(&self) -> bool {
        self.stale_at(now())
    }

    fn stale_at(&self, now: u64) -> bool {
        self.since
            .is_some_and(|since| now.saturating_sub(since) >= ASK_WITHIN.as_secs())
    }
}

/// The unsaved contents of one file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Buffer {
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
    pub(crate) fn of(buffers: &[(PathBuf, Vec<u8>)]) -> Vec<Buffer> {
        (buffers.iter())
            .map(|(path, bytes)| Buffer {
                path: path.clone(),
                contents: String::from_utf8(bytes.clone())
                    .map_or_else(|error| Contents::Bytes(error.into_bytes()), Contents::Text),
            })
            .collect()
    }

    pub(crate) fn contents(buffers: &[Buffer]) -> Vec<(PathBuf, Vec<u8>)> {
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
pub(crate) struct Draft {
    pub(crate) text: String,
    #[serde(default)]
    pub(crate) attachments: Vec<Attachment>,
}

impl Draft {
    pub(crate) fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.attachments.is_empty()
    }
}

/// The outbox of one thread as its file holds it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub(crate) struct Saved {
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
}

impl Saved {
    /// Whether there is nothing to keep, so the file can go.
    pub(crate) fn is_empty(&self) -> bool {
        self.pending.is_empty() && self.draft.is_empty()
    }
}

/// What a restored outbox gives the tab back.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Restored {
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
    pub(crate) fn of(saved: Saved) -> Restored {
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
pub(crate) fn size(message: &UserMessage) -> usize {
    message.text.len()
        + message
            .attachments
            .iter()
            .map(|attachment| match attachment {
                Attachment::Image { data, .. } => data.len(),
                Attachment::File { path, .. } => path.as_os_str().len(),
                Attachment::Selection { text, .. } => text.len(),
                Attachment::External { text, label, source } => text.len() + label.len() + source.len(),
            })
            .sum::<usize>()
}

/// Whether `message` fits beside `held` within the bounds of E435.
pub(crate) fn has_room<'a>(held: impl IntoIterator<Item = &'a UserMessage>, message: &UserMessage) -> bool {
    let (count, bytes) = held
        .into_iter()
        .fold((0, 0), |(count, bytes), held| (count + 1, bytes + size(held)));
    count < MAX_PROMPTS && bytes + size(message) <= MAX_BYTES
}

/// Whether `a` and `b` say the same, whatever id each carries.
pub(crate) fn same(a: &UserMessage, b: &UserMessage) -> bool {
    a.text == b.text && a.attachments == b.attachments
}

/// The file of the outbox of the thread `thread` in `dir`; none for an id that is no plain file name.
pub(crate) fn file_in(dir: &Path, thread: &str) -> Option<PathBuf> {
    let plain = !thread.is_empty()
        && thread
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    plain.then(|| dir.join(format!("{thread}.json")))
}

/// The folder of the outboxes in the app's data folder.
pub(crate) fn dir() -> PathBuf {
    ide_thread::ThreadIndex::default_dir().join("outbox")
}

/// What a tab opening looks for among the outboxes.
#[derive(Debug, Clone)]
pub(crate) struct Wanted {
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
}

/// What a tab opening found among the outboxes.
#[derive(Debug, PartialEq)]
pub(crate) enum Found {
    Nothing,
    /// The file of its own thread.
    Own(Saved),
    /// The outbox of its session under another thread's file, to be moved to its own.
    Moved(Saved, PathBuf),
    /// Outboxes of tabs of its folder and agent that never had a session, whose prompts go back to the composer.
    Orphans(Vec<(Saved, PathBuf)>),
}

/// Looks in `dir` for what `wanted` takes in: its own file first, else what its session or, for a new conversation,
/// its folder left elsewhere. Reads the disk.
pub(crate) fn find(dir: &Path, wanted: &Wanted) -> Found {
    let Some(own) = file_in(dir, &wanted.thread) else {
        return Found::Nothing;
    };
    if let Some(saved) = read(&own) {
        return Found::Own(saved);
    }
    if wanted.session.is_none() && !wanted.fresh {
        return Found::Nothing;
    }
    let Ok(files) = ide_core::atomic_write::json_files(dir) else {
        return Found::Nothing;
    };
    let mut orphans = Vec::new();
    for path in files {
        let Some(stem) = path.file_stem() else {
            continue;
        };
        if wanted.open.iter().any(|open| stem == open.as_str()) {
            continue;
        }
        let Some(saved) = read(&path) else { continue };
        if wanted.session.is_some() && saved.session == wanted.session {
            return Found::Moved(saved, path);
        }
        let here = saved.cwd.as_deref() == Some(wanted.cwd.as_path()) && saved.agent.as_deref() == Some(&wanted.agent);
        if wanted.fresh && saved.session.is_none() && here {
            orphans.push((saved, path));
        }
    }
    if orphans.is_empty() {
        Found::Nothing
    } else {
        Found::Orphans(orphans)
    }
}

/// Reads the outbox in `file`; none when there is none or it cannot be read, which is reported.
pub(crate) fn read(file: &Path) -> Option<Saved> {
    ide_core::atomic_write::read_json(file).unwrap_or_else(|error| {
        ide_core::diag::report("reading the prompts that had not gone out", error);
        None
    })
}

/// Writes `saved` as the outbox in `file`, whole or not at all; an empty one takes the file away.
pub(crate) fn write(file: &Path, saved: &Saved) -> std::io::Result<()> {
    if saved.is_empty() {
        return ide_core::atomic_write::remove(file);
    }
    ide_core::atomic_write::write(file, &serde_json::to_vec(saved).map_err(std::io::Error::other)?)
}

impl super::State {
    /// Whether `message` fits into the tab's outbox beside what it holds (E435).
    pub(crate) fn has_room(&self, message: &UserMessage) -> bool {
        let handed = self.turn.handed.iter().map(|(_, message)| message);
        let flying = self.in_flight.iter().map(|pending| &pending.message);
        has_room(self.queue.iter().chain(handed).chain(flying), message)
    }

    /// Notes that `message` is handed to the session now under `command` with the editors' unsaved `buffers`, until
    /// it is settled.
    pub(crate) fn outbox_sending(&mut self, message: &UserMessage, command: Option<String>, buffers: Vec<Buffer>) {
        self.commands.going(message);
        self.in_flight.push(Pending {
            message: message.clone(),
            command,
            stage: Stage::Sending,
            buffers,
            since: Some(now()),
        });
    }

    /// The prompt handed out as `message` went out or was refused; either way it leaves the outbox.
    pub(crate) fn outbox_settled(&mut self, message: &UserMessage) {
        if let Some(at) = self.in_flight_of(message) {
            self.in_flight.remove(at);
        }
    }

    /// Whether the prompt handed out as `message` went out is unclear (E424): it stays, for its command to be asked
    /// after.
    pub(crate) fn outbox_unclear(&mut self, message: &UserMessage) {
        if let Some(at) = self.in_flight_of(message) {
            self.in_flight[at].stage = Stage::Unclear;
        }
    }

    /// The prompts handed out whose outcome is unclear.
    pub(crate) fn outbox_unclear_list(&self) -> Vec<Pending> {
        (self.in_flight.iter())
            .filter(|pending| pending.stage == Stage::Unclear)
            .cloned()
            .collect()
    }

    fn in_flight_of(&self, message: &UserMessage) -> Option<usize> {
        self.in_flight
            .iter()
            .position(|pending| same(&pending.message, message))
    }

    /// The outbox as its file keeps it, with `draft` beside it.
    pub(crate) fn outbox(&self, draft: Draft) -> Saved {
        let queued = self.queue.iter().map(|message| Pending {
            message: message.clone(),
            command: None,
            stage: Stage::Queued,
            buffers: Vec::new(),
            since: None,
        });
        // A server keeps what it took over a quit of the app (E424); what an in-process session took dies with it.
        let kept_elsewhere = self
            .run
            .source
            .tab_session()
            .is_some_and(crate::driven::Driven::outlives_app);
        let handed = (self.turn.handed.iter())
            .filter(|_| !kept_elsewhere)
            .filter(|(_, message)| self.in_flight_of(message).is_none())
            .map(|(_, message)| Pending {
                message: message.clone(),
                command: None,
                stage: Stage::Sending,
                buffers: Vec::new(),
                since: None,
            });
        Saved {
            pending: handed.chain(self.in_flight.iter().cloned()).chain(queued).collect(),
            draft,
            session: self.thread.session().map(str::to_string),
            cwd: Some(self.thread.cwd().to_path_buf()),
            agent: Some(self.thread.agent().to_string()),
        }
    }

    /// Takes in what the outbox kept from before a restart: its queue before what was queued since, its unclear
    /// prompts for their command to be asked after; the prompts to give back to the user, and the draft.
    pub(crate) fn restore_outbox(&mut self, saved: Saved) -> (Vec<UserMessage>, Draft) {
        let restored = Restored::of(saved);
        let since = std::mem::replace(&mut self.queue, restored.queue);
        self.queue.extend(since);
        self.in_flight.extend(restored.unclear);
        (restored.give_back, restored.draft)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(text: &str) -> UserMessage {
        UserMessage {
            text: text.into(),
            ..UserMessage::default()
        }
    }

    fn pending(text: &str, command: Option<&str>, stage: Stage) -> Pending {
        Pending {
            message: message(text),
            command: command.map(str::to_string),
            stage,
            buffers: Vec::new(),
            since: None,
        }
    }

    #[test]
    fn a_prompt_is_asked_after_only_while_the_server_remembers_its_id() {
        let mut handed = pending("a", Some("c1"), Stage::Unclear);
        assert!(
            !handed.stale_at(1_000_000),
            "an outbox that did not say when is asked after"
        );
        handed.since = Some(1_000_000);
        assert!(!handed.stale_at(1_000_000 + ASK_WITHIN.as_secs() - 1));
        assert!(
            handed.stale_at(1_000_000 + ASK_WITHIN.as_secs()),
            "then it goes back to the user (F12)"
        );
        let restored = Restored::of(Saved {
            pending: vec![pending("b", Some("c2"), Stage::Sending)],
            ..Saved::default()
        });
        assert!(
            restored.unclear[0].since.is_some(),
            "a restart starts the time of an older outbox's prompt"
        );
    }

    #[test]
    fn an_outbox_survives_its_file_with_draft_and_attachments() {
        let dir = ide_core::testing::scratch("outbox");
        let file = file_in(dir.path(), "thread-1").unwrap();
        let saved = Saved {
            pending: vec![Pending {
                message: UserMessage {
                    attachments: vec![Attachment::Image {
                        name: None,
                        media_type: "image/png".into(),
                        data: std::sync::Arc::from(&b"png"[..]),
                    }],
                    ..message("look")
                },
                command: Some("c1".into()),
                stage: Stage::Sending,
                buffers: Buffer::of(&[
                    (PathBuf::from("/work/a.rs"), b"fn main() {}".to_vec()),
                    (PathBuf::from("/work/b.bin"), vec![0xff, 0x00]),
                ]),
                since: Some(7),
            }],
            draft: Draft {
                text: "half typed".into(),
                attachments: Vec::new(),
            },
            ..Saved::default()
        };
        write(&file, &saved).unwrap();
        assert_eq!(read(&file), Some(saved));
        write(&file, &Saved::default()).unwrap();
        assert!(!file.exists(), "an empty outbox leaves no file");
        assert_eq!(read(&file), None);
    }

    #[test]
    fn a_restart_queues_what_waited_asks_after_what_has_a_command_and_gives_back_the_rest() {
        let mut waited = pending("queued", None, Stage::Queued);
        waited.message.message_id = Some("waiting-x".into());
        let restored = Restored::of(Saved {
            pending: vec![
                waited,
                pending("with command", Some("c1"), Stage::Sending),
                pending("unclear", Some("c2"), Stage::Unclear),
                pending("without command", None, Stage::Sending),
            ],
            ..Saved::default()
        });
        assert_eq!(restored.queue, vec![message("queued")]);
        let unclear: Vec<Pending> = (restored.unclear.into_iter())
            .map(|pending| Pending { since: None, ..pending })
            .collect();
        assert_eq!(
            unclear,
            vec![
                pending("with command", Some("c1"), Stage::Unclear),
                pending("unclear", Some("c2"), Stage::Unclear)
            ]
        );
        assert_eq!(restored.give_back, vec![message("without command")]);
    }

    #[test]
    fn the_outbox_is_bounded_by_count_and_bytes() {
        let held: Vec<UserMessage> = (0..MAX_PROMPTS - 1).map(|n| message(&n.to_string())).collect();
        assert!(has_room(&held, &message("one more")));
        let full: Vec<UserMessage> = (0..MAX_PROMPTS).map(|n| message(&n.to_string())).collect();
        assert!(!has_room(&full, &message("too many")));
        let big = message(&"x".repeat(MAX_BYTES));
        assert!(has_room(&[], &big));
        assert!(!has_room(&[message("a")], &big));
    }

    fn wanted(thread: &str, session: Option<&str>, fresh: bool) -> Wanted {
        Wanted {
            thread: thread.into(),
            session: session.map(str::to_string),
            fresh,
            cwd: "/p".into(),
            agent: "claude".into(),
            open: vec!["open".into()],
        }
    }

    fn kept(text: &str, session: Option<&str>, cwd: &str) -> Saved {
        Saved {
            pending: vec![pending(text, None, Stage::Queued)],
            session: session.map(str::to_string),
            cwd: Some(cwd.into()),
            agent: Some("claude".into()),
            ..Saved::default()
        }
    }

    #[test]
    fn a_tab_finds_its_outbox_by_thread_else_by_session_else_its_folders_orphans() {
        let dir = ide_core::testing::scratch("outbox-find");
        let dir = dir.path();
        assert_eq!(find(dir, &wanted("t1", Some("s1"), false)), Found::Nothing);
        let own = kept("own", Some("s1"), "/p");
        write(&file_in(dir, "t1").unwrap(), &own).unwrap();
        assert_eq!(find(dir, &wanted("t1", Some("s1"), false)), Found::Own(own.clone()));
        let other = file_in(dir, "t1").unwrap();
        assert_eq!(
            find(dir, &wanted("t2", Some("s1"), false)),
            Found::Moved(own, other.clone()),
            "the session came back under a new thread id"
        );
        assert_eq!(find(dir, &wanted("t2", Some("s9"), false)), Found::Nothing);
        write(&other, &Saved::default()).unwrap();
        let orphan = kept("never started", None, "/p");
        write(&file_in(dir, "t3").unwrap(), &orphan).unwrap();
        write(&file_in(dir, "elsewhere").unwrap(), &kept("other folder", None, "/q")).unwrap();
        write(&file_in(dir, "open").unwrap(), &kept("an open tab's", None, "/p")).unwrap();
        assert_eq!(
            find(dir, &wanted("t4", None, true)),
            Found::Orphans(vec![(orphan, file_in(dir, "t3").unwrap())])
        );
        assert_eq!(
            find(dir, &wanted("t4", None, false)),
            Found::Nothing,
            "only a new conversation takes them"
        );
    }

    #[test]
    fn only_a_plain_thread_id_names_a_file() {
        let dir = Path::new("/data");
        assert_eq!(file_in(dir, "ab-1_c"), Some(dir.join("ab-1_c.json")));
        assert_eq!(file_in(dir, "../x"), None);
        assert_eq!(file_in(dir, ""), None);
    }
}
