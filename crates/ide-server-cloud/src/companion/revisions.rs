//! The revision of each thread the iPhone reads (E419): the same for the same text on the direct way and in iCloud,
//! and higher for a newer text, so the iPhone never takes an older thread for a newer one.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ide_companion::THREAD_BYTES;
use ide_core::LockRepairing;

/// What a thread's JSON may take, leaving room for the revision in front.
pub(crate) const FIT_BYTES: usize = THREAD_BYTES - 40;

/// How many threads are remembered before those not read for a while are forgotten.
const KEPT: usize = 256;
/// How long a thread not read is remembered beyond [`KEPT`].
const UNREAD: Duration = Duration::from_secs(24 * 60 * 60);

struct Known {
    hash: u64,
    revision: u64,
    read: Instant,
}

/// The revision each thread has, by the id the iPhone reads it by.
#[derive(Default)]
pub(crate) struct Revisions {
    known: Mutex<HashMap<String, Known>>,
}

impl Revisions {
    /// `json`, the thread record of `session` as `fit` gave it, with its revision in front, as
    /// [`ide_companion::whole_json`] writes it; `now` in milliseconds since 1970 is the revision of a changed text.
    fn stamped(&self, session: &str, json: &str, now: u64) -> String {
        let revision = self.revision(session, json, now);
        match json.strip_prefix('{') {
            Some("}") => format!("{{\"revision\":{revision}}}"),
            Some(rest) => format!("{{\"revision\":{revision},{rest}"),
            None => json.to_owned(),
        }
    }

    /// Has the next stamp of `session` be a new one though its text is the same, so that whoever waits for it sees it
    /// was written.
    pub(crate) fn renew(&self, session: &str) {
        let mut known = self
            .known
            .lock_repairing("the revisions of the threads", |known| known.clear());
        if let Some(entry) = known.get_mut(session) {
            entry.hash = !entry.hash;
        }
    }

    /// [`Self::stamped`] at the current time.
    pub(crate) fn stamped_now(&self, session: &str, json: &str) -> String {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a time in milliseconds since 1970, far inside u64"
        )]
        let now = ide_core::clock::now_ms_f64().max(0.0) as u64;
        self.stamped(session, json, now)
    }

    fn revision(&self, session: &str, json: &str, now: u64) -> u64 {
        let mut hasher = DefaultHasher::new();
        json.hash(&mut hasher);
        let hash = hasher.finish();
        let mut known = self
            .known
            .lock_repairing("the revisions of the threads", |known| known.clear());
        let read = Instant::now();
        if known.len() >= KEPT {
            known.retain(|_, entry| read.duration_since(entry.read) < UNREAD);
        }
        let entry = known.entry(session.to_owned()).or_insert(Known {
            hash,
            revision: now,
            read,
        });
        if entry.hash != hash {
            entry.hash = hash;
            entry.revision = now.max(entry.revision + 1);
        }
        entry.read = read;
        entry.revision
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_companion::{ThreadView, fit, to_json, whole_json};

    fn view(title: &str) -> ThreadView {
        ThreadView {
            session: "p-a1".into(),
            title: title.into(),
            ..ThreadView::default()
        }
    }

    #[test]
    fn the_same_text_keeps_its_revision_and_a_new_one_gets_a_higher() {
        let revisions = Revisions::default();
        let mut first = view("a");
        let json = fit(&mut first, FIT_BYTES);
        assert_eq!(revisions.stamped("p-a1", &json, 100), whole_json(&first, 100));
        assert_eq!(
            revisions.stamped("p-a1", &json, 200),
            whole_json(&first, 100),
            "read again, unchanged"
        );
        let changed = to_json(&view("b"));
        assert_eq!(revisions.stamped("p-a1", &changed, 300), whole_json(&view("b"), 300));
        assert_eq!(
            revisions.stamped("p-a1", &to_json(&view("c")), 250),
            whole_json(&view("c"), 301),
            "a clock that went back still counts up"
        );
        assert_eq!(revisions.stamped("other", "{}", 5), "{\"revision\":5}");
    }
}
