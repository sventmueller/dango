//! The files an agent's browser makes: downloads, pictures and PDFs lie in a folder of its own among the temporary
//! files, never in the project, and go with the agent's last tab.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use ide_core::lane::DISK;

/// The most one file and all files of an agent may hold, in bytes.
pub(super) const LARGEST: u64 = 200 << 20;
const MOST: u64 = 1 << 30;
/// The longest name of a file, in characters.
const NAME: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Still written to.
    Running,
    /// There with this many bytes.
    Done(u64),
}

pub(super) struct Files {
    folder: PathBuf,
    kept: RefCell<BTreeMap<String, State>>,
    size: Cell<u64>,
}

impl Files {
    pub(super) fn new() -> Files {
        let folder = std::env::temp_dir().join(unique());
        let made = folder.clone();
        let queued = DISK.try_run(move || {
            if let Err(error) = std::fs::DirBuilder::new().mode(0o700).create(&made) {
                ide_core::diag::report("making the folder for an agent's downloads", error);
            }
        });
        if queued.is_err() {
            ide_core::diag::report("making the folder for an agent's downloads", "the disk lane is full");
        }
        Files {
            folder,
            kept: RefCell::default(),
            size: Cell::new(0),
        }
    }

    pub(super) fn folder(&self) -> &Path {
        &self.folder
    }

    /// The path for a new file called like `name`; `None` once the folder is full.
    pub(super) fn take(&self, name: &str) -> Option<PathBuf> {
        if self.size.get() >= MOST {
            return None;
        }
        let mut kept = self.kept.borrow_mut();
        let name = free(&kept, &plain(name));
        kept.insert(name.clone(), State::Running);
        Some(self.folder.join(name))
    }

    /// The file at `path` is there with `size` bytes.
    pub(super) fn done(&self, path: &Path, size: u64) {
        if let Some(state) = self.kept.borrow_mut().get_mut(&name_of(path)) {
            *state = State::Done(size);
            self.size.set(self.size.get().saturating_add(size));
        }
    }

    /// Nothing came of the file at `path`.
    pub(super) fn gone(&self, path: &Path) {
        self.kept.borrow_mut().remove(&name_of(path));
    }

    /// Each file with its path, one per line.
    pub(super) fn text(&self) -> String {
        let kept = self.kept.borrow();
        let lines = kept.iter().map(|(name, state)| {
            let path = self.folder.join(name);
            match state {
                State::Running => format!("{} (still arrives)", path.display()),
                State::Done(size) => format!("{} ({size} bytes)", path.display()),
            }
        });
        lines.collect::<Vec<_>>().join("\n")
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let folder = std::mem::take(&mut self.folder);
        let queued = DISK.try_run(move || match std::fs::remove_dir_all(&folder) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                ide_core::diag::report("removing an agent's downloads", error);
            }
            _ => {}
        });
        if let Err(refused) = queued {
            ide_core::diag::report("removing an agent's downloads", format!("{refused:?}"));
        }
    }
}

/// A name no other folder of this Mac's user has.
fn unique() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let now = now.map_or(0, |since| since.as_nanos());
    format!("agent-browser-{}-{now:x}", std::process::id())
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `name` without what could lead out of a folder or hide the file.
fn plain(name: &str) -> String {
    let safe = |c: char| !c.is_control() && !matches!(c, '/' | '\\' | ':' | '\u{202e}' | '\u{2066}'..='\u{2069}');
    let name: String = name.chars().map(|c| if safe(c) { c } else { '_' }).collect();
    let name = name.trim().trim_start_matches('.');
    let (stem, extension) = split(name);
    let extension: String = extension.chars().take(20).collect();
    let stem: String = stem.chars().take(NAME).collect();
    if stem.is_empty() {
        return format!("download{extension}");
    }
    format!("{stem}{extension}")
}

/// `name` before and from its last dot on.
fn split(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(at) if at > 0 => name.split_at(at),
        _ => (name, ""),
    }
}

fn free(kept: &BTreeMap<String, State>, name: &str) -> String {
    let (stem, extension) = split(name);
    (1_u32..)
        .map(|number| match number {
            1 => name.to_string(),
            _ => format!("{stem}-{number}{extension}"),
        })
        // Two names that differ in case alone are one file on most disks.
        .find(|name| !kept.keys().any(|other| other.eq_ignore_ascii_case(name)))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_stays_in_the_folder_and_shows() {
        for (given, name) in [
            ("report.pdf", "report.pdf"),
            ("../../.zshrc", "_.._.zshrc"),
            (".env", "env"),
            ("", "download"),
            ("...", "download"),
            ("a/b\\c:d\n.txt", "a_b_c_d_.txt"),
        ] {
            assert_eq!(plain(given), name, "{given}");
        }
        assert!(plain(&format!("{}.tar", "ä".repeat(500))).chars().count() <= NAME + 20);
    }

    #[test]
    fn each_file_gets_a_name_of_its_own_and_is_listed() {
        let files = Files::new();
        let first = files.take("a.csv").unwrap();
        let second = files.take("A.csv").unwrap();
        assert_eq!(second.file_name().unwrap(), "A-2.csv");
        assert!(files.text().contains("(still arrives)"));
        files.done(&first, 12);
        files.gone(&second);
        assert!(!files.text().contains("(still arrives)"));
        assert_eq!(files.text(), format!("{} (12 bytes)", first.display()));
        files.done(&first, MOST);
        assert_eq!(files.take("b"), None, "the folder is full");
    }
}
