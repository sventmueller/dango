//! What proves that a program of the tools was started for the thread it names, where its process does not tell: the
//! threads of Codex's shared server all have theirs below that one process (docs/phase-40.md, R223).

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ide_core::{LockRepairing, atomic_write, diag};
use ide_server_common::latest::Latest;
use serde::{Deserialize, Serialize};

/// The threads remembered, the newest last.
const KEPT: usize = 500;

/// The secret of each thread. They are kept over a restart, since Codex's shared server goes on with its threads and
/// with the environment it was given for them.
#[derive(Default)]
pub(crate) struct Proofs {
    kept: Mutex<Option<Vec<Proof>>>,
    /// The file they are in, if not the usual one.
    file: Option<PathBuf>,
    writer: Latest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Proof {
    thread: String,
    secret: String,
    /// Whether a program showed it already, so that one without it is not the thread's.
    #[serde(default)]
    shown: bool,
}

impl Proofs {
    /// The secret of `thread`, made if it has none; none where the system gives no random numbers.
    pub(crate) fn issue(&self, thread: &str) -> Option<String> {
        self.with(|proofs, path| {
            if let Some(known) = proofs.iter().find(|proof| proof.thread == thread) {
                return Some(known.secret.clone());
            }
            let secret = (random().inspect_err(|error| diag::report("making the secret of a thread", error))).ok()?;
            proofs.drain(..(proofs.len() + 1).saturating_sub(KEPT));
            proofs.push(Proof {
                thread: thread.to_owned(),
                secret: secret.clone(),
                shown: false,
            });
            self.write(path, proofs);
            Some(secret)
        })
    }

    /// Whether a program that shows `shown` may speak for `thread`. One that shows nothing may while no program of the
    /// thread showed the secret, as programs before this version know of none.
    pub(crate) fn holds(&self, thread: &str, shown: Option<&str>) -> bool {
        self.with(|proofs, path| {
            let Some(known) = proofs.iter_mut().find(|proof| proof.thread == thread) else {
                return true;
            };
            let right = shown.map(|shown| shown == known.secret);
            if right == Some(true) && !known.shown {
                known.shown = true;
                self.write(path, proofs);
                return true;
            }
            right.unwrap_or(!known.shown)
        })
    }

    fn with<R>(&self, run: impl FnOnce(&mut Vec<Proof>, &Path) -> R) -> R {
        let path = self.file.clone().unwrap_or_else(path);
        let mut kept = self.kept.lock_repairing("the secrets of the threads", |_| {});
        let proofs = kept.get_or_insert_with(|| {
            let read = atomic_write::read_json(&path).inspect_err(|error| diag::report("reading the secrets", error));
            read.ok().flatten().unwrap_or_default()
        });
        run(proofs, &path)
    }

    /// Keeps `proofs` soon: the agents' thread issues them, which every session waits for.
    fn write(&self, path: &Path, proofs: &[Proof]) {
        let (path, proofs) = (path.to_path_buf(), proofs.to_vec());
        self.writer.soon(move || {
            if let Err(error) = atomic_write::write_json(&path, &proofs) {
                diag::report("keeping the secrets of the threads", error);
            }
        });
    }

    /// Returns once they are on the disk, as before the server ends.
    pub(crate) fn flush(&self) {
        self.writer.flush();
    }
}

/// In the folder no sandboxed agent reads.
fn path() -> PathBuf {
    ide_core::data_dir().join(ide_mcp::FOLDER).join("proofs.json")
}

/// 32 random hexadecimal digits.
pub(crate) fn random() -> io::Result<String> {
    let mut bytes = [0_u8; 16];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(format!("{:032x}", u128::from_ne_bytes(bytes)))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// In file `name` of the data folder, as only there a new file is the user's alone.
    fn kept_as(name: &str, kept: Option<Vec<Proof>>) -> Proofs {
        ide_core::paths::set_home(ide_core::testing::scratch("tool-proofs-home").keep());
        Proofs {
            kept: Mutex::new(kept),
            file: Some(path().with_file_name(name)),
            writer: Latest::default(),
        }
    }

    #[test]
    fn a_thread_is_proven_by_its_own_secret_also_after_a_restart() {
        let proofs = kept_as("restarted.json", None);
        let (one, other) = (proofs.issue("one").expect("made"), proofs.issue("other").expect("made"));
        assert_ne!(one, other);
        assert_eq!(proofs.issue("one"), Some(one.clone()), "it stays the same");
        assert!(proofs.holds("one", None), "an older program shows none");
        assert!(!proofs.holds("one", Some(&other)), "that of another thread");
        assert!(proofs.holds("one", Some(&one)));
        assert!(!proofs.holds("one", None), "its program knows the secret");
        assert!(proofs.holds("begun before", None));

        proofs.flush();
        let restarted = kept_as("restarted.json", None);
        assert!(restarted.holds("one", Some(&one)));
        assert!(!restarted.holds("one", None) && !restarted.holds("one", Some(&other)));
        let mode = std::fs::metadata(path().with_file_name("restarted.json"))
            .expect("written")
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "only the user reads it");
    }

    #[test]
    fn only_the_newest_threads_are_remembered() {
        let proofs: Vec<Proof> = (0..KEPT)
            .map(|number| Proof {
                thread: number.to_string(),
                secret: "s".into(),
                shown: true,
            })
            .collect();
        let kept = kept_as("newest.json", Some(proofs));
        kept.issue("new").expect("made");
        let held = kept.kept.lock_repairing("the test", |_| {}).clone().expect("read");
        assert_eq!(held.len(), KEPT);
        assert_eq!((held[0].thread.as_str(), held[KEPT - 1].thread.as_str()), ("1", "new"));
    }
}
