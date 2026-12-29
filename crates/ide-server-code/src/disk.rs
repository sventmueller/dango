//! What a server was told of the files on disk. No editor and no watcher stands behind it, so the folder is looked
//! through before every request and what differs is told: agents write files at any time, and a server has to answer for
//! their present text.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ide_core::small_file::{self, Links};
use ide_core::stamp::Stamp;
use ide_core::{Cancel, diag};
use ide_lsp::{Language, Server, agent, uri};
use ide_project::FileChange;

/// The largest file opened on a server, as for an editor.
const LARGEST: u64 = 16 << 20;
/// How many changed files are opened on the server before it answers, so that it surely holds their new text; it reads
/// the others by itself, a moment later.
const REOPENED: usize = 50;
/// How many files stay open on a server.
const OPEN: usize = 300;

/// The files of a folder as they were at one look.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Look {
    files: BTreeMap<PathBuf, Stamp>,
    /// What tells whether the installed packages changed, which ignore rules hide.
    packages: Vec<Option<Stamp>>,
}

impl Look {
    fn at(folder: &Path, root: &Path, language: &Language) -> Look {
        let listed = ide_project::file_list::files(folder, &Cancel::new());
        let files = listed.iter().flat_map(|files| files.iter());
        let stamped = files.filter_map(|file| {
            let path = folder.join(file);
            let stamp = Stamp::of(&path)?;
            Some((path, stamp))
        });
        let installed: &[&str] = match language {
            Language::TypeScript => &["node_modules", "node_modules/.package-lock.json"],
            Language::Php => &["vendor/composer/installed.json"],
            _ => &[],
        };
        let places = [root, folder];
        let packages = (places.iter()).flat_map(|place| installed.iter().map(|name| Stamp::of(&place.join(name))));
        Look {
            files: stamped.collect(),
            packages: packages.collect(),
        }
    }

    /// What became of the files between this look and the later one `now`.
    fn changes(&self, now: &Look) -> BTreeMap<PathBuf, FileChange> {
        let mut changes = BTreeMap::new();
        for (path, stamp) in &now.files {
            match self.files.get(path) {
                None => changes.insert(path.clone(), FileChange::Created),
                Some(before) if before != stamp => changes.insert(path.clone(), FileChange::Changed),
                Some(_) => None,
            };
        }
        let gone = self.files.keys().filter(|path| !now.files.contains_key(*path));
        changes.extend(gone.map(|path| (path.clone(), FileChange::Deleted)));
        changes
    }
}

/// What became of a look at the disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum News {
    Nothing,
    /// The server was told of changed files.
    Told,
    /// The installed packages changed, which the server only sees when it starts anew, so it does.
    Restarted,
}

/// The files of one server.
pub(crate) struct Disk {
    folder: PathBuf,
    root: PathBuf,
    language: Language,
    known: Look,
    /// The files opened on the server, the latest last.
    opened: Vec<PathBuf>,
}

impl Disk {
    /// The files of `folder` as a server of `language` at `root` finds them when it starts now.
    pub(crate) fn new(folder: &Path, root: &Path, language: &Language) -> Disk {
        Disk {
            folder: folder.to_path_buf(),
            root: root.to_path_buf(),
            language: language.clone(),
            known: Look::at(folder, root, language),
            opened: Vec::new(),
        }
    }

    /// Tells `server` what changed since the last look; `id_of` names the language of a file it serves.
    pub(crate) fn catch_up(&mut self, server: &Server, id_of: impl Fn(&Path) -> Option<String>) -> News {
        let now = Look::at(&self.folder, &self.root, &self.language);
        let changes = self.known.changes(&now);
        let restarts = self.known.packages != now.packages;
        self.known = now;
        let mut reopened = 0;
        for (path, change) in &changes {
            let uri = uri::from_path(path);
            if *change == FileChange::Deleted {
                server.close_borrowed(&uri);
                self.opened.retain(|opened| opened != path);
                continue;
            }
            let mine = path.starts_with(&self.root).then(|| id_of(path)).flatten();
            let Some(id) = mine else { continue };
            if server.is_borrowed(&uri) || reopened < REOPENED {
                reopened += 1;
                self.open(server, path, &id);
            }
        }
        if restarts {
            server.restart();
            return News::Restarted;
        }
        if changes.is_empty() {
            return News::Nothing;
        }
        if let Err(error) = server.files_changed(std::sync::Arc::new(changes)) {
            diag::report("telling the language server about changed files", error);
        }
        News::Told
    }

    /// Opens the file `path` with its present text on `server` under the language `id`; whether the server got that text
    /// only now, or none where the file cannot be read.
    pub(crate) fn open(&mut self, server: &Server, path: &Path, id: &str) -> Option<bool> {
        let read = small_file::read_to_string(path, LARGEST, Links::Follow);
        let text = diag::unless_missing("reading a file for the language server", path, read)?;
        let new = agent::hold(server, &uri::from_path(path), id, &text);
        self.opened.retain(|opened| opened != path);
        self.opened.push(path.to_path_buf());
        while self.opened.len() > OPEN {
            let oldest = self.opened.remove(0);
            server.close_borrowed(&uri::from_path(&oldest));
        }
        Some(new)
    }

    /// The files the server serves as `id_of` says, those written last first.
    pub(crate) fn latest(&self, id_of: impl Fn(&Path) -> Option<String>) -> Vec<(PathBuf, String)> {
        let mine = self.known.files.keys().filter(|path| path.starts_with(&self.root));
        let mut served: Vec<_> = mine
            .filter_map(|path| {
                let written = path.metadata().and_then(|metadata| metadata.modified());
                let written = diag::unless_missing("finding when a file was written", path, written)?;
                Some((std::cmp::Reverse(written), path.clone(), id_of(path)?))
            })
            .collect();
        served.sort();
        served.into_iter().map(|(_, path, id)| (path, id)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_tells_what_came_changed_and_went_and_when_packages_were_installed() {
        let scratch = ide_core::testing::scratch("code-disk");
        let folder = scratch.path().canonicalize().expect("a folder");
        let write = |name: &str, text: &str| ide_core::testing::write(folder.join(name), text);
        write(".gitignore", "node_modules/\n");
        write("a.ts", "let a = 1;\n");
        write("b.ts", "let b = 1;\n");
        let look = || Look::at(&folder, &folder, &Language::TypeScript);
        let before = look();
        assert!(before.changes(&look()).is_empty());
        write("a.ts", "let a = 22;\n");
        write("c.ts", "let c = 1;\n");
        std::fs::remove_file(folder.join("b.ts")).expect("removed");
        write("node_modules/x/index.js", "");
        let now = look();
        let changes: Vec<_> = before.changes(&now).into_iter().collect();
        assert_eq!(
            changes,
            [
                (folder.join("a.ts"), FileChange::Changed),
                (folder.join("b.ts"), FileChange::Deleted),
                (folder.join("c.ts"), FileChange::Created),
            ],
            "ignored files are no news"
        );
        assert_ne!(before.packages, now.packages);
    }
}
