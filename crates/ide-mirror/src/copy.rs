//! The only code that writes into a copy (E207): files read-only and never executable, folders read-only too between
//! two rounds, so nothing else of the app can write there by mistake; each file marked with its mode there
//! (`crate::copy_mark`) and moved into place whole. No path through a link: a folder on the way that is a link stops
//! the write.

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::manifest::Here;

/// The mode of a file of the copy.
const FILE_MODE: u32 = 0o444;
/// The mode of a folder of the copy between two rounds.
const FOLDER_MODE: u32 = 0o555;
/// The mode of a folder of the copy while a round writes in it.
const OPEN_MODE: u32 = 0o755;

/// Makes the copy's folder `root` where there is none, read-only like every folder of the copy.
pub fn prepare(root: &Path) -> io::Result<()> {
    fs::create_dir_all(root)?;
    fs::set_permissions(root, fs::Permissions::from_mode(FOLDER_MODE))
}

/// Removes `dir`, a remote workspace's folder on this Mac with its copy, the read-only folders of the copy included.
pub fn remove(dir: &Path) -> io::Result<()> {
    open_all(dir);
    match fs::remove_dir_all(dir) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Makes every folder below `dir` writable for its owner again, without following links.
fn open_all(dir: &Path) {
    let Ok(meta) = fs::symlink_metadata(dir) else { return };
    if !meta.is_dir() {
        return;
    }
    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(OPEN_MODE));
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            open_all(&entry.path());
        }
    }
}

/// One round of writes into the copy at `root`, with its files staged in `staging` on the same volume. The folders
/// it opened close again when it ends.
pub(crate) struct Round {
    root: PathBuf,
    staging: PathBuf,
    opened: Vec<PathBuf>,
    next: u64,
}

impl Round {
    pub(crate) fn new(root: &Path, staging: &Path) -> io::Result<Round> {
        fs::create_dir_all(staging)?;
        Ok(Round {
            root: root.to_path_buf(),
            staging: staging.to_path_buf(),
            opened: Vec::new(),
            next: 0,
        })
    }

    /// Lets this round write in `dir`, a folder of the copy.
    fn open(&mut self, dir: &Path) -> io::Result<()> {
        if !self.opened.iter().any(|open| open == dir) {
            fs::set_permissions(dir, fs::Permissions::from_mode(OPEN_MODE))?;
            self.opened.push(dir.to_path_buf());
        }
        Ok(())
    }

    /// The folder `rel` of the copy, made where it is missing; an error where a part of it is a link or a file.
    fn folder(&mut self, rel: &str) -> io::Result<PathBuf> {
        let mut dir = self.root.clone();
        for part in rel.split('/').filter(|part| !part.is_empty()) {
            let next = dir.join(part);
            match fs::symlink_metadata(&next) {
                Ok(meta) if meta.is_dir() => {}
                Ok(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::NotADirectory,
                        format!("{} is no folder of the copy", next.display()),
                    ));
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    self.open(&dir)?;
                    fs::create_dir(&next)?;
                    self.opened.push(next.clone());
                }
                Err(error) => return Err(error),
            }
            dir = next;
        }
        Ok(dir)
    }

    fn staged(&mut self) -> PathBuf {
        self.next += 1;
        self.staging.join(format!("{}-{}", std::process::id(), self.next))
    }

    /// Puts `staged` at `rel` in place of what is there, a folder of the copy included.
    fn place(&mut self, staged: &Path, rel: &str) -> io::Result<Here> {
        let (dir, name) = rel.rsplit_once('/').unwrap_or(("", rel));
        let dir = self.folder(dir)?;
        self.open(&dir)?;
        let target = dir.join(name);
        if fs::symlink_metadata(&target).is_ok_and(|meta| meta.is_dir()) {
            open_all(&target);
            fs::remove_dir_all(&target)?;
        }
        fs::rename(staged, &target)?;
        Here::of(&target).ok_or_else(|| io::Error::other("the file went at once"))
    }

    /// Writes `bytes` as the file `rel`, whose mode there is `mode`.
    pub(crate) fn file(&mut self, rel: &str, bytes: &[u8], mode: u32) -> io::Result<Here> {
        let staged = self.staged();
        let written = (|| {
            fs::write(&staged, bytes)?;
            crate::copy_mark::set(&staged, mode)?;
            fs::set_permissions(&staged, fs::Permissions::from_mode(FILE_MODE))
        })();
        let placed = written.and_then(|()| self.place(&staged, rel));
        if placed.is_err() {
            let _ = fs::remove_file(&staged);
        }
        placed
    }

    /// Makes `rel` a link to `target`, which `archive::link_stays_inside` checked.
    pub(crate) fn link(&mut self, rel: &str, target: &str) -> io::Result<Here> {
        let staged = self.staged();
        std::os::unix::fs::symlink(target, &staged)?;
        let placed = self.place(&staged, rel);
        if placed.is_err() {
            let _ = fs::remove_file(&staged);
        }
        placed
    }

    /// Removes the file or link `rel` and the folders it leaves empty.
    pub(crate) fn delete(&mut self, rel: &str) -> io::Result<()> {
        let target = self.root.join(rel);
        let Some(dir) = target.parent().map(Path::to_path_buf) else {
            return Ok(());
        };
        match fs::symlink_metadata(&target) {
            Ok(meta) if meta.is_dir() => return Ok(()),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        }
        if !self.inside_without_links(&dir) {
            return Ok(());
        }
        self.open(&dir)?;
        fs::remove_file(&target)?;
        let mut dir = dir;
        while dir != self.root && fs::read_dir(&dir).is_ok_and(|mut entries| entries.next().is_none()) {
            let Some(parent) = dir.parent().map(Path::to_path_buf) else {
                break;
            };
            self.open(&parent)?;
            fs::remove_dir(&dir)?;
            self.opened.retain(|open| *open != dir);
            dir = parent;
        }
        Ok(())
    }

    /// Makes the folder `rel` of the copy where it is missing, as one made there.
    pub(crate) fn make_folder(&mut self, rel: &str) -> io::Result<()> {
        self.folder(rel).map(drop)
    }

    /// Moves the file, link or folder `from` of the copy to `to`, as it moved there.
    pub(crate) fn rename(&mut self, from: &str, to: &str) -> io::Result<()> {
        let source = self.root.join(from);
        let parent = source
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.root.clone());
        if !self.inside_without_links(&parent) || fs::symlink_metadata(&source).is_err() {
            return Ok(());
        }
        let (dir, name) = to.rsplit_once('/').unwrap_or(("", to));
        let dir = self.folder(dir)?;
        self.open(&parent)?;
        self.open(&dir)?;
        let moved = dir.join(name);
        // Moving a folder to another one rewrites its `..`, which needs it writable.
        let folder = fs::symlink_metadata(&source).is_ok_and(|meta| meta.is_dir());
        if folder {
            self.open(&source)?;
        }
        fs::rename(&source, &moved)?;
        self.opened.retain(|open| !open.starts_with(&source));
        if folder {
            self.opened.push(moved);
        }
        Ok(())
    }

    /// Removes `rel` of the copy whatever it is, a folder with everything in it.
    pub(crate) fn delete_all(&mut self, rel: &str) -> io::Result<()> {
        let target = self.root.join(rel);
        let parent = target
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.root.clone());
        if target == self.root || !self.inside_without_links(&parent) {
            return Ok(());
        }
        match fs::symlink_metadata(&target) {
            Ok(meta) if meta.is_dir() => {
                self.open(&parent)?;
                open_all(&target);
                fs::remove_dir_all(&target)?;
                self.opened.retain(|open| !open.starts_with(&target));
                Ok(())
            }
            Ok(_) => self.delete(rel),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Whether `dir` is the copy's root or a real folder in it, with no link on the way.
    fn inside_without_links(&self, dir: &Path) -> bool {
        let Ok(rest) = dir.strip_prefix(&self.root) else {
            return false;
        };
        let mut at = self.root.clone();
        rest.components().all(|part| {
            at.push(part);
            fs::symlink_metadata(&at).is_ok_and(|meta| meta.is_dir())
        })
    }

    /// The copy's file `rel` as it is now, read from the copy and never through a link.
    pub(crate) fn read(&self, rel: &str) -> io::Result<Vec<u8>> {
        let path = self.root.join(rel);
        if !self.inside_without_links(path.parent().unwrap_or(&self.root)) || !fs::symlink_metadata(&path)?.is_file() {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        fs::read(path)
    }
}

impl Drop for Round {
    fn drop(&mut self) {
        for dir in self.opened.drain(..) {
            if let Err(error) = fs::set_permissions(&dir, fs::Permissions::from_mode(FOLDER_MODE))
                && error.kind() != io::ErrorKind::NotFound
            {
                ide_core::diag::report("closing a folder of a remote copy", error);
            }
        }
        let _ = fs::remove_dir_all(&self.staging);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(path: &Path) -> u32 {
        fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn files_are_read_only_folders_close_and_nothing_else_can_write() {
        let dir = ide_core::testing::scratch("copy-round");
        let root = dir.join("copy");
        prepare(&root).unwrap();
        {
            let mut round = Round::new(&root, &dir.join("staging")).unwrap();
            round.file("src/run.sh", b"#!/bin/sh\n", 0o100_755).unwrap();
            round.link("src/again.sh", "run.sh").unwrap();
        }
        let file = root.join("src/run.sh");
        assert_eq!(mode(&file), FILE_MODE, "never executable");
        assert_eq!(crate::copy_mark::mode(&file), Some(0o755), "the mode there is kept");
        assert_eq!(mode(&root.join("src")), FOLDER_MODE);
        assert_eq!(mode(&root), FOLDER_MODE);
        assert_eq!(fs::read_link(root.join("src/again.sh")).unwrap(), Path::new("run.sh"));
        assert!(
            fs::write(root.join("src/new.txt"), "x").is_err(),
            "no one else writes into the copy"
        );
        assert!(!dir.join("staging").exists());
        {
            let mut round = Round::new(&root, &dir.join("staging")).unwrap();
            round.delete("src/run.sh").unwrap();
            round.delete("src/again.sh").unwrap();
        }
        assert!(!root.join("src").exists(), "an emptied folder goes");
        remove(&dir).unwrap();
        assert!(!dir.exists());
    }

    #[test]
    fn a_link_on_the_way_stops_a_write() {
        let dir = ide_core::testing::scratch("copy-through-link");
        let root = dir.join("copy");
        let outside = dir.join("outside");
        fs::create_dir_all(&outside).unwrap();
        prepare(&root).unwrap();
        let mut round = Round::new(&root, &dir.join("staging")).unwrap();
        round.link("l", "sub").unwrap();
        round.file("sub/keep.txt", b"x", 0o644).unwrap();
        assert!(round.file("l/evil.txt", b"x", 0o644).is_err());
        assert!(round.link("l/evil", "keep.txt").is_err());
        assert!(round.make_folder("l/evil").is_err());
        assert!(round.rename("sub/keep.txt", "l/evil.txt").is_err());
        round.delete("l/keep.txt").unwrap();
        round.delete_all("l/keep.txt").unwrap();
        round.rename("l/keep.txt", "taken.txt").unwrap();
        assert!(round.read("l/keep.txt").is_err() && round.read("l").is_err());
        assert_eq!(round.read("sub/keep.txt").unwrap(), b"x");
        drop(round);
        assert!(!root.join("sub/evil.txt").exists());
        remove(&dir).unwrap();
    }
}
