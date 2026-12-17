//! The prompts the server answered for while they still waited for their agent (C1): each is on the disk before its
//! answer leaves, one file per prompt with its images beside it, and goes once its agent took it. After a restart
//! they wait for their conversation to start again, which the server does itself for a kept tab, and go out in their
//! order. A prompt the server cannot keep is taken back and refused as not run; there is a bound on how many and how
//! large, past which new ones are refused, never old ones dropped (docs/phase-30.md, stage 5).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_session::{Delivery, Prompt, TurnId};
use ide_thread::{Attachment, EntryKind, Lane, Thread, UserMessage};
use serde::{Deserialize, Serialize};

/// How many prompts may wait at most, over all sessions.
pub(crate) const PROMPTS: usize = 128;

/// How many bytes the prompts that wait may hold together.
pub(crate) const PROMPT_BYTES: usize = 128 << 20;

/// Why a prompt was taken back: the server could not keep it.
pub(crate) const UNKEPT: &str = "the server could not keep the prompt on its disk, so it did not go; try again";

/// Why a prompt was taken back: as many prompts wait as the server keeps.
pub(crate) const FULL: &str = "too many prompts wait on the server, so this one did not go; try again later";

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
    /// The prompt, its images' bytes in the files beside it.
    prompt: Prompt,
}

#[derive(Debug, Clone)]
struct Waiting {
    head: Head,
    bytes: usize,
    /// The session and turn it waits in, in this run of the server.
    queued: Option<(u64, TurnId)>,
}

/// Where a prompt goes: its conversation or tab, either of which finds it after a restart.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) conversation: Option<String>,
    pub(crate) tab: Option<String>,
}

/// The prompts that wait, locked; each change leaves them whole, so a panic leaves nothing to repair.
pub(crate) fn lock(kept: &std::sync::Mutex<Kept>) -> std::sync::MutexGuard<'_, Kept> {
    ide_core::LockRepairing::lock_repairing(kept, "the waiting prompts", |_| {})
}

/// The prompts that wait.
#[derive(Default)]
pub(crate) struct Kept {
    dir: Option<PathBuf>,
    waiting: Vec<Waiting>,
    next: u64,
    /// The folder could not be read, so no prompt is kept until it can.
    blind: bool,
}

impl Kept {
    /// Keeps the prompts in `dir` from now on, taking in those it holds.
    pub(crate) fn keep_in(&mut self, dir: PathBuf) {
        match ide_core::atomic_write::json_files(&dir) {
            Ok(files) => {
                self.waiting = files.iter().filter_map(|file| read(file)).collect();
                self.waiting.sort_by_key(|waiting| waiting.head.order);
                self.next = self.waiting.last().map_or(0, |waiting| waiting.head.order);
                self.blind = false;
            }
            Err(error) => {
                ide_core::diag::report("server", format!("the waiting prompts could not be read: {error}"));
                self.blind = true;
            }
        }
        self.dir = Some(dir);
    }

    /// Keeps prompt `prompt` of call `key`, which waits in turn `turn` of session `session` going to `place`, on the
    /// disk; why not where it cannot.
    pub(crate) fn add(
        &mut self,
        key: &str,
        place: Place,
        prompt: &Prompt,
        (session, turn): (u64, TurnId),
    ) -> Result<(), &'static str> {
        if self.blind {
            return Err(UNKEPT);
        }
        let bytes = weight(prompt);
        let held: usize = self.waiting.iter().map(|waiting| waiting.bytes).sum();
        if self.waiting.len() >= PROMPTS || (held > 0 && held + bytes > PROMPT_BYTES) {
            return Err(FULL);
        }
        self.next += 1;
        let head = Head {
            key: key.to_owned(),
            order: self.next,
            conversation: place.conversation,
            tab: place.tab,
            prompt: prompt.clone(),
        };
        if let Some(dir) = &self.dir
            && let Err(error) = write(dir, &head)
        {
            ide_core::diag::report("server", format!("a waiting prompt was not kept: {error}"));
            remove(dir, &head);
            return Err(UNKEPT);
        }
        self.waiting.push(Waiting {
            head,
            bytes,
            queued: Some((session, turn)),
        });
        Ok(())
    }

    /// Lets go of the prompts of session `session` that no longer wait, as `delivery` tells.
    pub(crate) fn heard(&mut self, session: u64, delivery: impl Fn(TurnId) -> Delivery) {
        self.let_go(|waiting| match waiting.queued {
            Some((queued, turn)) if queued == session => delivery(turn) != Delivery::Waiting,
            _ => false,
        });
    }

    /// Lets go of the prompts that wait in session `session`, which ended.
    pub(crate) fn ended(&mut self, session: u64) {
        self.let_go(|waiting| waiting.queued.is_some_and(|(queued, _)| queued == session));
    }

    fn let_go(&mut self, done: impl Fn(&Waiting) -> bool) {
        let (gone, kept): (Vec<Waiting>, Vec<Waiting>) = std::mem::take(&mut self.waiting).into_iter().partition(done);
        self.waiting = kept;
        if let Some(dir) = &self.dir {
            for waiting in gone {
                remove(dir, &waiting.head);
            }
        }
    }

    /// The prompts that wait for `place` to start again, in their order, with their calls' keys.
    pub(crate) fn due(&self, place: &Place) -> Vec<(String, Prompt)> {
        let matches = |head: &Head| {
            (place.conversation.is_some() && head.conversation == place.conversation)
                || (place.tab.is_some() && head.tab == place.tab)
        };
        (self.waiting.iter())
            .filter(|waiting| waiting.queued.is_none() && matches(&waiting.head))
            .map(|waiting| (waiting.head.key.clone(), waiting.head.prompt.clone()))
            .collect()
    }

    /// Notes that the prompt of call `key` waits in turn `turn` of session `session` now.
    pub(crate) fn queued(&mut self, key: &str, session: u64, turn: TurnId) {
        if let Some(waiting) = self.waiting.iter_mut().find(|waiting| waiting.head.key == key) {
            waiting.queued = Some((session, turn));
        }
    }

    /// Whether the prompt of call `key` waits, here or for its conversation to start again.
    pub(crate) fn holds(&self, key: &str) -> bool {
        self.waiting.iter().any(|waiting| waiting.head.key == key)
    }

    /// The session the prompt of call `key` waits in, in this run of the server.
    #[cfg(test)]
    pub(crate) fn queued_in(&self, key: &str) -> Option<u64> {
        let waiting = self.waiting.iter().find(|waiting| waiting.head.key == key)?;
        waiting.queued.map(|(session, _)| session)
    }

    /// Where the prompts go that wait for their conversation to start again, each place once, oldest first.
    pub(crate) fn places(&self) -> Vec<Place> {
        let mut places: Vec<Place> = Vec::new();
        for waiting in self.waiting.iter().filter(|waiting| waiting.queued.is_none()) {
            let place = Place {
                conversation: waiting.head.conversation.clone(),
                tab: waiting.head.tab.clone(),
            };
            if !places.contains(&place) {
                places.push(place);
            }
        }
        places
    }
}

fn head_file(dir: &Path, order: u64) -> PathBuf {
    dir.join(format!("{order}.json"))
}

fn image_file(dir: &Path, order: u64, image: usize) -> PathBuf {
    dir.join(format!("{order}-{image}.image"))
}

/// Writes `head`, its images first, so a head on the disk always has them.
fn write(dir: &Path, head: &Head) -> std::io::Result<()> {
    let mut bare = head.clone();
    for (at, attachment) in bare.prompt.message.attachments.iter_mut().enumerate() {
        if let Attachment::Image { data, .. } = attachment {
            ide_core::atomic_write::write(&image_file(dir, head.order, at), data)?;
            *data = Arc::from(Vec::new());
        }
    }
    ide_core::atomic_write::write_json(&head_file(dir, head.order), &bare)
}

fn remove(dir: &Path, head: &Head) {
    let _ = ide_core::atomic_write::remove(&head_file(dir, head.order));
    for at in 0..head.prompt.message.attachments.len() {
        let _ = ide_core::atomic_write::remove(&image_file(dir, head.order, at));
    }
}

/// The prompt kept in `file` with its images; `None`, after a report, for one damaged or missing an image.
fn read(file: &Path) -> Option<Waiting> {
    let dir = file.parent()?;
    let mut head: Head = match ide_core::atomic_write::read_json(file) {
        Ok(head) => head?,
        Err(error) => {
            ide_core::diag::report("server", format!("a waiting prompt could not be read: {error}"));
            return None;
        }
    };
    for (at, attachment) in head.prompt.message.attachments.iter_mut().enumerate() {
        if let Attachment::Image { data, .. } = attachment {
            match std::fs::read(image_file(dir, head.order, at)) {
                Ok(bytes) => *data = Arc::from(bytes),
                Err(error) => {
                    ide_core::diag::report("server", format!("an image of a waiting prompt was lost: {error}"));
                    return None;
                }
            }
        }
    }
    let bytes = weight(&head.prompt);
    Some(Waiting {
        head,
        bytes,
        queued: None,
    })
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
mod tests {
    use super::*;

    fn turn(n: u64) -> TurnId {
        serde_json::from_str(&n.to_string()).expect("a turn")
    }

    fn with_image(text: &str, data: &[u8]) -> Prompt {
        let mut prompt = Prompt::new(text);
        prompt.message.attachments.push(Attachment::Image {
            name: None,
            media_type: "image/png".into(),
            data: Arc::from(data.to_vec()),
        });
        prompt
    }

    #[test]
    fn a_waiting_prompt_outlives_a_restart_with_its_images_and_goes_once_its_agent_took_it() {
        let scratch = ide_core::testing::Scratch::new("server-kept-prompts");
        let dir = scratch.path().join("server-prompts");
        let place = Place {
            conversation: Some("conv".into()),
            tab: Some("t1".into()),
        };
        let mut before = Kept::default();
        before.keep_in(dir.clone());
        let first = with_image("look", b"png bytes");
        before.add("c-1", place.clone(), &first, (1, turn(2))).unwrap();
        before
            .add("c-2", place.clone(), &Prompt::new("then this"), (1, turn(3)))
            .unwrap();
        before
            .add("c-3", place.clone(), &Prompt::new("went"), (1, turn(1)))
            .unwrap();
        before.heard(1, |asked| {
            if asked == turn(1) {
                Delivery::Sent(None)
            } else {
                Delivery::Waiting
            }
        });
        assert!(!before.holds("c-3"), "one its agent took is let go");
        drop(before);

        let mut after = Kept::default();
        after.keep_in(dir.clone());
        assert_eq!(after.places(), std::slice::from_ref(&place));
        let by_tab = Place {
            conversation: None,
            tab: Some("t1".into()),
        };
        let due = after.due(&by_tab);
        let keys: Vec<&str> = due.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(keys, ["c-1", "c-2"], "in their order");
        assert_eq!(due[0].1, first, "with the image's bytes");
        after.queued("c-1", 7, turn(1));
        after.queued("c-2", 7, turn(2));
        assert!(after.due(&place).is_empty(), "queued once only");
        after.heard(7, |_| Delivery::Sent(None));
        assert!(!after.holds("c-1") && !after.holds("c-2"));
        let mut again = Kept::default();
        again.keep_in(dir);
        assert!(again.places().is_empty(), "nothing is left on the disk");
    }

    #[test]
    fn a_prompt_the_server_cannot_keep_is_refused_and_none_is_dropped_for_room() {
        let mut kept = Kept::default();
        for n in 0..PROMPTS {
            kept.add(
                &format!("c-{n}"),
                Place::default(),
                &Prompt::new("x"),
                (1, turn(n as u64)),
            )
            .unwrap();
        }
        assert_eq!(
            kept.add("more", Place::default(), &Prompt::new("x"), (1, turn(999))),
            Err(FULL)
        );
        assert!(kept.holds("c-0"), "no older prompt went for room");

        let scratch = ide_core::testing::Scratch::new("server-kept-prompts-unwritable");
        let locked = scratch.path().join("prompts");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(0o500)).unwrap();
        let mut unwritable = Kept::default();
        unwritable.keep_in(locked);
        let refused = unwritable.add("c", Place::default(), &Prompt::new("x"), (1, turn(1)));
        assert_eq!(refused, Err(UNKEPT));
        assert!(!unwritable.holds("c"));
    }

    #[test]
    fn a_print_tells_images_apart() {
        let a = with_image("same", b"a");
        let b = with_image("same", b"b");
        assert_ne!(print(&a.message), print(&b.message));
        assert_eq!(print(&Prompt::new(" same ").message), "same");
    }
}
