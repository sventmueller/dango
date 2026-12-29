//! The reading program's own log: who asked what and how much came back, before it goes out. The name of a chat and the
//! text of a search are sealed with a key only this program reads.

use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ide_core::{LockRepairing, atomic_write};
use ide_secrets::SecretStore;
use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};

use crate::wire::{By, Refused};

const KEY_ACCOUNT: &str = "mac-sources.log-key";
/// At this size the log starts anew, and the one before it stays.
const LARGEST: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// In seconds since 1970.
    pub at: i64,
    pub by: By,
    /// The kind of the query or change.
    pub what: String,
    /// How many messages, events or the like went out.
    pub count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<Refused>,
    /// Which chat, which text was searched for or which title was written.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

pub struct Log {
    file: PathBuf,
    writing: Mutex<()>,
}

impl Log {
    /// The log in the program's own data folder.
    pub fn in_dir(dir: &Path) -> Log {
        Log {
            file: dir.join("queries.jsonl"),
            writing: Mutex::new(()),
        }
    }

    pub fn write(&self, entry: &Entry, secrets: &dyn SecretStore) -> Result<(), Refused> {
        let _turn = self.writing.lock_repairing("the log of the queries", |()| {});
        let mut entry = entry.clone();
        if !entry.detail.is_empty() {
            entry.detail = seal(&key(secrets)?, &entry.detail)?;
        }
        let mut line = serde_json::to_vec(&entry).map_err(|_| Refused::NotLogged)?;
        line.push(b'\n');
        let full = std::fs::metadata(&self.file).is_ok_and(|file| file.len() > LARGEST);
        if full {
            std::fs::rename(&self.file, self.earlier()).map_err(|_| Refused::NotLogged)?;
        }
        if full || !self.file.exists() {
            let folder = self.file.parent().ok_or(Refused::NotLogged)?;
            let made = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder);
            made.and_then(|()| atomic_write::write_private(&self.file, &line))
                .map_err(|_| Refused::NotLogged)
        } else {
            atomic_write::append(&self.file, &line).map_err(|_| Refused::NotLogged)
        }
    }

    /// The latest `most` entries, the latest first.
    pub fn latest(&self, most: usize, secrets: &dyn SecretStore) -> Vec<Entry> {
        let key = key(secrets).inspect_err(|why| told(&why.told())).ok();
        let mut lines = Vec::new();
        for file in [self.earlier(), self.file.clone()] {
            let text = atomic_write::read(&file).inspect_err(|why| told(why)).ok().flatten();
            let text = text.unwrap_or_default();
            lines.extend(String::from_utf8_lossy(&text).lines().map(str::to_owned));
        }
        (lines.iter().rev())
            .filter_map(|line| serde_json::from_str::<Entry>(line).inspect_err(|why| told(why)).ok())
            .take(most)
            .map(|mut entry| {
                let open = key.as_ref().and_then(|key| open(key, &entry.detail));
                entry.detail = open.unwrap_or_default();
                entry
            })
            .collect()
    }

    fn earlier(&self) -> PathBuf {
        self.file.with_extension("1.jsonl")
    }
}

fn told(why: &dyn std::fmt::Display) {
    ide_core::diag::report("reading the log of the queries", why);
}

fn key(secrets: &dyn SecretStore) -> Result<LessSafeKey, Refused> {
    let _turn = secrets.turn(KEY_ACCOUNT);
    let kept = secrets.get(KEY_ACCOUNT).map_err(|_| Refused::NotKept)?;
    let bytes = match kept {
        Some(text) => STANDARD.decode(text).map_err(|_| Refused::NotKept)?,
        None => {
            let mut bytes = vec![0; CHACHA20_POLY1305.key_len()];
            SystemRandom::new().fill(&mut bytes).map_err(|_| Refused::NotKept)?;
            secrets
                .set(KEY_ACCOUNT, &STANDARD.encode(&bytes))
                .map_err(|_| Refused::NotKept)?;
            bytes
        }
    };
    let key = UnboundKey::new(&CHACHA20_POLY1305, &bytes).map_err(|_| Refused::NotKept)?;
    Ok(LessSafeKey::new(key))
}

fn seal(key: &LessSafeKey, text: &str) -> Result<String, Refused> {
    let mut nonce = [0; NONCE_LEN];
    SystemRandom::new().fill(&mut nonce).map_err(|_| Refused::NotLogged)?;
    let mut sealed = text.as_bytes().to_vec();
    key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut sealed)
        .map_err(|_| Refused::NotLogged)?;
    Ok(STANDARD.encode([nonce.as_slice(), &sealed].concat()))
}

fn open(key: &LessSafeKey, sealed: &str) -> Option<String> {
    let bytes = STANDARD.decode(sealed).ok()?;
    let (nonce, sealed) = bytes.split_first_chunk::<NONCE_LEN>()?;
    let mut sealed = sealed.to_vec();
    let text = key
        .open_in_place(Nonce::assume_unique_for_key(*nonce), Aad::empty(), &mut sealed)
        .ok()?;
    String::from_utf8(text.to_vec()).ok()
}

#[cfg(test)]
mod tests {
    use ide_core::testing::scratch;
    use ide_secrets::Memory;

    use super::*;

    fn entry(detail: &str) -> Entry {
        Entry {
            at: 1,
            by: By::Central,
            what: "search_messages".into(),
            count: 3,
            refused: None,
            detail: detail.into(),
        }
    }

    #[test]
    fn a_query_is_kept_with_its_text_sealed() {
        let dir = scratch("mac-sources-log");
        let (log, secrets) = (Log::in_dir(dir.path()), Memory::default());
        log.write(&entry("Weihnachten"), &secrets).unwrap();
        log.write(&entry(""), &secrets).unwrap();
        let file = std::fs::read_to_string(dir.path().join("queries.jsonl")).unwrap();
        assert!(file.contains("search_messages") && !file.contains("Weihnachten"));
        let latest = log.latest(10, &secrets);
        assert_eq!(latest, [entry(""), entry("Weihnachten")]);
        assert_eq!(log.latest(10, &Memory::default()).get(1).unwrap().detail, "");
    }

    #[test]
    fn a_log_that_cannot_be_written_is_an_error() {
        let dir = scratch("mac-sources-log");
        std::fs::write(dir.path().join("file"), "").unwrap();
        let log = Log::in_dir(&dir.path().join("file"));
        assert_eq!(log.write(&entry(""), &Memory::default()), Err(Refused::NotLogged));
    }

    #[test]
    fn a_full_log_starts_anew_and_keeps_the_one_before() {
        let dir = scratch("mac-sources-log");
        let (log, secrets) = (Log::in_dir(dir.path()), Memory::default());
        log.write(&entry("früher"), &secrets).unwrap();
        let padding = vec![b'\n'; usize::try_from(LARGEST).unwrap()];
        atomic_write::append(&dir.path().join("queries.jsonl"), &padding).unwrap();
        log.write(&entry("später"), &secrets).unwrap();
        let details: Vec<_> = log.latest(5, &secrets).into_iter().map(|entry| entry.detail).collect();
        assert_eq!(details, ["später", "früher"]);
    }
}
