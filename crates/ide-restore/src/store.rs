//! The stored windows on disk: written whole over the last state, read once at start through what the app seals them
//! with, and a state that no longer opens set aside before the next write goes over it.

use std::path::{Path, PathBuf};

use ide_core::diag::unless_missing;

use crate::{Saved, read};

/// Why a [`Sealer`] could not open a state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// What it needs, such as a key from the keychain, has not come yet; the state stays for the next start.
    NotNow,
    /// It does not open, for good.
    Failed(String),
}

/// What seals the state on disk, as the app wants it; [`Plain`] seals nothing.
pub trait Sealer {
    fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, String>;

    fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, Refused>;
}

/// A state stored as it is.
#[derive(Debug, Clone, Copy, Default)]
pub struct Plain;

impl Sealer for Plain {
    fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        Ok(plain.to_vec())
    }

    fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, Refused> {
        Ok(sealed.to_vec())
    }
}

/// The state could not be opened yet, so it stays as it is.
#[derive(Debug, PartialEq)]
pub struct NotNow;

/// The stored windows as read: none stored, or none readable for good, is `Ok(None)`; `Err` keeps the file for the
/// next start.
pub type Stored = Result<Option<Saved>, NotNow>;

pub fn write(path: &Path, saved: &Saved, sealer: &dyn Sealer) -> Result<(), String> {
    let plain = serde_json::to_vec(saved).map_err(|error| error.to_string())?;
    let sealed = sealer.seal(&plain)?;
    ide_core::atomic_write::write(path, &sealed).map_err(|error| error.to_string())
}

/// The state in file `file` of `folder`, opened by `sealer`; one that does not open is set aside as the next
/// `file.unreadable-<n>`, the newest `kept` of those staying, as the next write would go over it and what opens it may
/// come back. One that cannot be opened yet stays.
pub fn load(folder: &Path, file: &str, sealer: &dyn Sealer, kept: usize) -> Stored {
    let path = folder.join(file);
    let saved = match std::fs::read(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => Err(error.to_string()),
        Ok(sealed) => match sealer.open(&sealed) {
            Err(Refused::NotNow) => return Err(NotNow),
            Err(Refused::Failed(error)) => Err(error),
            Ok(plain) => read(&plain),
        },
    };
    let error = match saved {
        Ok(saved) => return Ok(Some(saved)),
        Err(error) => error,
    };
    let kept = match set_aside(folder, file, kept) {
        Ok(target) => format!("kept as {}", target.display()),
        Err(why) => format!("it could not be set aside: {why}"),
    };
    ide_core::diag::report("restoring the windows", format!("{error}; {kept}"));
    Ok(None)
}

fn set_aside(folder: &Path, file: &str, keep: usize) -> std::io::Result<PathBuf> {
    let prefix = format!("{file}.unreadable-");
    let mut kept: Vec<u32> = ide_core::atomic_write::entries(folder)?
        .iter()
        .filter_map(|path| path.file_name()?.to_str()?.strip_prefix(&prefix)?.parse().ok())
        .collect();
    kept.sort_unstable();
    let next = kept.last().map_or(1, |last| last + 1);
    let target = folder.join(format!("{prefix}{next}"));
    std::fs::rename(folder.join(file), &target)?;
    kept.push(next);
    let surplus = kept.len().saturating_sub(keep);
    for old in &kept[..surplus] {
        let old = folder.join(format!("{prefix}{old}"));
        unless_missing(
            "removing an old unreadable state of the windows",
            &old,
            std::fs::remove_file(&old),
        );
    }
    Ok(target)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::VERSION;

    /// Seals by flipping every bit, which opens only what it sealed as JSON.
    pub(crate) struct Flipped;

    impl Sealer for Flipped {
        fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
            Ok(plain.iter().map(|byte| !byte).collect())
        }

        fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, Refused> {
            Ok(sealed.iter().map(|byte| !byte).collect())
        }
    }

    struct Refusing(Refused);

    impl Sealer for Refusing {
        fn seal(&self, _plain: &[u8]) -> Result<Vec<u8>, String> {
            Err("refused".into())
        }

        fn open(&self, _sealed: &[u8]) -> Result<Vec<u8>, Refused> {
            Err(self.0.clone())
        }
    }

    const FILE: &str = "restore.sealed";
    const KEPT: usize = 3;

    #[test]
    fn a_state_that_no_longer_opens_is_set_aside_before_anything_writes_over_it() {
        let dir = ide_core::testing::scratch("restore-unreadable");
        let saved = Saved {
            version: VERSION,
            windows: Vec::new(),
        };
        let unreadable = |n: u32| dir.join(format!("{FILE}.unreadable-{n}"));

        assert_eq!(load(&dir, FILE, &Flipped, KEPT), Ok(None), "nothing stored yet");
        assert_eq!(std::fs::read_dir(&*dir).unwrap().count(), 0);
        write(&dir.join(FILE), &saved, &Flipped).unwrap();
        let sealed = std::fs::read(dir.join(FILE)).unwrap();
        assert_eq!(load(&dir, FILE, &Flipped, KEPT), Ok(Some(saved.clone())));
        assert!(dir.join(FILE).exists(), "a state that opens stays");
        assert_eq!(load(&dir, FILE, &Refusing(Refused::NotNow), KEPT), Err(NotNow));
        assert!(dir.join(FILE).exists(), "what has not answered yet leaves it");

        for _ in 0..KEPT + 1 {
            std::fs::write(dir.join(FILE), &sealed).unwrap();
            assert_eq!(load(&dir, FILE, &Plain, KEPT), Ok(None));
            assert!(!dir.join(FILE).exists(), "the next write finds no file to go over");
        }
        assert_eq!(std::fs::read(unreadable(4)).unwrap(), sealed);
        assert!(unreadable(2).exists() && unreadable(3).exists());
        assert!(!unreadable(1).exists(), "only the newest few are kept");
        std::fs::write(dir.join(FILE), &sealed).unwrap();
        let refused = Refusing(Refused::Failed("SecItemCopyMatching -25308".into()));
        assert_eq!(load(&dir, FILE, &refused, KEPT), Ok(None));
        assert_eq!(
            std::fs::read(unreadable(5)).unwrap(),
            sealed,
            "a sealer that refuses for good sets it aside too"
        );
        assert!(write(&dir.join(FILE), &saved, &refused).is_err());
    }

    #[test]
    fn a_plain_state_reads_back_as_written() {
        let dir = ide_core::testing::scratch("restore-plain");
        let mut saved = Saved {
            version: VERSION,
            windows: Vec::new(),
        };
        saved.windows.push(crate::SavedWindow {
            frame: None,
            workspaces: vec![crate::SavedWorkspace::new("/src".into())],
            selected: Some(0),
            sidebar_hidden: false,
            sidebar_width: None,
            without_scratch: true,
            grouped: false,
        });
        write(&dir.join("windows.json"), &saved, &Plain).unwrap();
        assert_eq!(load(&dir, "windows.json", &Plain, KEPT), Ok(Some(saved)));
    }
}
