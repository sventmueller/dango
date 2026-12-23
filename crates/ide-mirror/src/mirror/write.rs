//! Changes on the server (E211): a file written, made, renamed or deleted there through the short channel, after
//! which the copy follows at once and a round looks at the rest (`Trigger::Save`). Only the server decides: a write
//! names the checksum of what the document read and is refused where the file there holds something else. A change
//! whose answer was lost counts as done only where what lies there proves it: the new bytes, an empty folder, or the
//! very file or folder that was to move.

use std::io;
use std::path::Path;
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use sha2::{Digest, Sha256};

use super::{Inner, Mirror, STAGING, Trigger};
use crate::channel::Output;
use crate::copy::Round;
use crate::list::{self, Stat};
use crate::manifest::{Here, Kept};
use crate::scripts::{self, Flavour};

/// How long a change there may take once it is sent, see [`answer_limit`] for one that carries content.
const CHANGE_LIMIT: Duration = Duration::from_secs(30);
/// How much of what was sent may still be under way, in ssh's window and the buffers of the line.
const UNDER_WAY: u64 = 3_000_000;
/// The bytes a second of the slowest line that brings those in time.
const SLOWEST: u64 = 32_000;
/// How long the look at a file whose write lost its answer may take.
const CHECK_LIMIT: Duration = Duration::from_secs(15);

/// How long a change that carries `length` bytes may take once this Mac sent them: what is still under way arrives, and
/// the server writes a megabyte a second.
fn answer_limit(length: usize) -> Duration {
    let length = length as u64;
    CHANGE_LIMIT + Duration::from_secs(length / 1_000_000 + length.min(UNDER_WAY) / SLOWEST)
}

/// Why a write there did not happen.
#[derive(Debug)]
pub enum WriteError {
    /// The file there holds neither what the document read nor the new bytes.
    Changed,
    /// The way there failed, or the server refused.
    Io(io::Error),
}

impl From<io::Error> for WriteError {
    fn from(error: io::Error) -> WriteError {
        WriteError::Io(error)
    }
}

/// The SHA-256 of `bytes` in lowercase hexadecimal, as `sha256sum` there prints it.
pub fn checksum(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What a change script printed about the file it changed.
#[derive(Debug, Default)]
struct Done {
    /// The first line: `same`, `written`, `changed`, or `sum <checksum>`.
    said: String,
    now: Option<i64>,
    /// The file at the end of its links, as the script there named it.
    at: Option<String>,
    stat: Option<Stat>,
}

impl Done {
    fn parse(out: &[u8], flavour: Flavour) -> Done {
        let text = String::from_utf8_lossy(out);
        let mut done = Done::default();
        let mut lines = text.lines();
        done.said = lines.next().unwrap_or_default().to_string();
        let mut after_at = false;
        for line in lines {
            if after_at {
                done.stat = list::stat_line(line, flavour).map(|(_, stat)| stat);
                after_at = false;
            } else if let Some(now) = line.strip_prefix("now ") {
                done.now = now.trim().parse().ok();
            } else if let Some(at) = line.strip_prefix("at ") {
                done.at = Some(at.to_string());
                after_at = true;
            }
        }
        if let Some(stat) = &mut done.stat
            && stat.ctime_ns == 0
            && done.now.is_some_and(|now| stat.ctime >= now)
        {
            stat.ctime_ns = list::UNSURE;
        }
        done
    }
}

impl Mirror {
    /// Writes `bytes` as the file whose copy is `path` there, if the file there holds what `expected` is the checksum
    /// of (see [`checksum`]), whatever it holds for `None`; then the copy holds them too. Where the file there holds
    /// something else, the copy fetches that. Blocks; run it on the workspace's queue, never on the main thread.
    pub fn write(&self, path: &Path, bytes: &[u8], expected: Option<&str>) -> Result<(), WriteError> {
        let inner = &self.inner;
        let rel = inner.rel(path)?;
        let flavour = inner.ready()?;
        let new = checksum(bytes);
        let limit = answer_limit(bytes.len());
        let script = scripts::write(&inner.folder, &rel, expected, &new, flavour);
        let out = match inner.short.run(&script, Some(bytes), limit, &inner.long) {
            Ok(out) => out,
            Err(lost) => {
                let check = scripts::check(&inner.folder, &rel, flavour);
                let looked = inner.short.run(&check, None, CHECK_LIMIT, &inner.long);
                match looked {
                    Ok(out) if out.code == 0 && Done::parse(&out.stdout, flavour).said == format!("sum {new}") => out,
                    _ => return Err(WriteError::Io(lost)),
                }
            }
        };
        if out.code != 0 {
            return Err(refusal(&out).into());
        }
        let done = Done::parse(&out.stdout, flavour);
        if done.said == "changed" {
            if let Err(error) = inner.fetch_one(&rel, false) {
                ide_core::diag::report("fetching a file changed on the server", error);
            }
            return Err(WriteError::Changed);
        }
        inner.keep_file(&done, bytes);
        self.sync(Trigger::Save);
        Ok(())
    }

    /// Makes the file holding `bytes`, or with `None` the folder, whose copy is `path` there, then in the copy; an
    /// error where something there has that name. Blocks like `write`.
    pub fn create(&self, path: &Path, bytes: Option<&[u8]>) -> io::Result<()> {
        let inner = &self.inner;
        let rel = inner.rel(path)?;
        let flavour = inner.ready()?;
        let script = scripts::create(&inner.folder, &rel, bytes.is_none(), flavour);
        let limit = answer_limit(bytes.map_or(0, <[u8]>::len));
        let (mut out, lost) = inner.change(&script, &script, bytes, limit)?;
        if out.code == scripts::EXISTS && lost.is_some() {
            match inner.made(&rel, bytes, flavour) {
                Some(made) => out = made,
                None => self.sync(Trigger::Save),
            }
        }
        if out.code != 0 {
            return Err(refusal(&out));
        }
        match bytes {
            Some(bytes) => inner.keep_file(&Done::parse(&out.stdout, flavour), bytes),
            None => {
                let _writing = inner.writing();
                let made =
                    Round::new(&inner.root, &inner.beside.join(STAGING)).and_then(|mut round| round.make_folder(&rel));
                if let Err(error) = made {
                    ide_core::diag::report("making a folder in a remote copy", error);
                }
            }
        }
        self.sync(Trigger::Save);
        Ok(())
    }

    /// Gives `from` of the copy the name `to` there, then in the copy; an error where something else there has that
    /// name. Blocks like `write`.
    pub fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        let inner = &self.inner;
        let (from, to) = (inner.rel(from)?, inner.rel(to)?);
        let flavour = inner.ready()?;
        let Some(identity) = inner.identity(&from, flavour)? else {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        };
        let first = scripts::rename(&inner.folder, &from, &to, None, flavour);
        let again = scripts::rename(&inner.folder, &from, &to, Some(&identity), flavour);
        let (out, lost) = inner.change(&first, &again, None, CHANGE_LIMIT)?;
        if out.code != 0 {
            let Some(lost) = lost else {
                return Err(refusal(&out));
            };
            let moved = inner.identity(&to, flavour);
            if !moved.is_ok_and(|there| there.as_ref() == Some(&identity)) {
                self.sync(Trigger::Save);
                return Err(if out.code == scripts::OTHER {
                    lost
                } else {
                    refusal(&out)
                });
            }
        }
        inner.moved(&from, &to);
        self.sync(Trigger::Save);
        Ok(())
    }

    /// Deletes `path` of the copy there, a folder with everything in it, then in the copy; there is no Trash there.
    /// Blocks like `write`.
    pub fn delete(&self, path: &Path) -> io::Result<()> {
        let inner = &self.inner;
        let rel = inner.rel(path)?;
        let flavour = inner.ready()?;
        if let Some(identity) = inner.identity(&rel, flavour)? {
            let first = scripts::delete(&inner.folder, &rel, None, flavour);
            let again = scripts::delete(&inner.folder, &rel, Some(&identity), flavour);
            let (out, lost) = inner.change(&first, &again, None, CHANGE_LIMIT)?;
            match (out.code, lost) {
                (0, _) => {}
                (scripts::OTHER, Some(lost)) => {
                    self.sync(Trigger::Save);
                    return Err(lost);
                }
                _ => return Err(refusal(&out)),
            }
        }
        inner.deleted(&rel);
        self.sync(Trigger::Save);
        Ok(())
    }

    /// The checksum (see [`checksum`]) of what the file whose copy is `path` holds there now, `None` where no file is
    /// there; for a check that does not trust the copy. Blocks like `write`.
    pub fn checksum_there(&self, path: &Path) -> io::Result<Option<String>> {
        let inner = &self.inner;
        let rel = inner.rel(path)?;
        let flavour = inner.ready()?;
        let out = inner.short.run(
            &scripts::check(&inner.folder, &rel, flavour),
            None,
            CHECK_LIMIT,
            &inner.long,
        )?;
        if out.code != 0 {
            return Err(refusal(&out));
        }
        let said = Done::parse(&out.stdout, flavour).said;
        let sum = said.strip_prefix("sum ").map(str::trim).unwrap_or_default();
        Ok((!sum.is_empty()).then(|| sum.to_string()))
    }

    /// Brings the copy's file `path` to what the file there holds now, or removes it where it is gone there. Blocks
    /// like `write`.
    pub fn refresh(&self, path: &Path) -> io::Result<()> {
        let inner = &self.inner;
        let rel = inner.rel(path)?;
        inner.ready()?;
        let known = inner.manifest.lock_ignoring_poison().files.contains_key(&rel);
        match inner.fetch_one(&rel, !known) {
            Err(error) if error.kind() == io::ErrorKind::NotFound && known => {
                inner.deleted(&rel);
                Ok(())
            }
            other => other,
        }
    }
}

impl Inner {
    /// `path` of the copy as a path relative to the folder there.
    fn rel(&self, path: &Path) -> io::Result<String> {
        // Language servers and edits hand paths with links resolved, `/private/var` for `/var` and the like.
        let canonical = self.root.canonicalize().ok();
        path.strip_prefix(&self.root)
            .ok()
            .or_else(|| path.strip_prefix(canonical.as_deref()?).ok())
            .and_then(Path::to_str)
            .and_then(crate::archive::safe)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "not a file of the copy"))
    }

    /// How `stat` speaks there, once the connection is open and the copy follows its server.
    pub(super) fn ready(&self) -> io::Result<Flavour> {
        if self.control.lock_ignoring_poison().closed {
            return Err(io::Error::new(io::ErrorKind::NotConnected, "the connection is closed"));
        }
        self.load();
        Ok(self
            .probed()?
            .ok_or_else(|| io::Error::other("the copy waits for the user's answer"))?
            .flavour)
    }

    /// Runs the change `first` on the short channel, and `again` where its answer was lost; what lost it comes along
    /// then, as the first run may have made the change or never have arrived.
    fn change(
        &self,
        first: &str,
        again: &str,
        input: Option<&[u8]>,
        limit: Duration,
    ) -> io::Result<(Output, Option<io::Error>)> {
        match self.short.run(first, input, limit, &self.long) {
            Ok(out) => Ok((out, None)),
            Err(lost) => Ok((self.short.run(again, input, limit, &self.long)?, Some(lost))),
        }
    }

    /// What tells the file or folder `rel` there from any other, wherever it moves; `None` where nothing is there.
    fn identity(&self, rel: &str, flavour: Flavour) -> io::Result<Option<String>> {
        let script = scripts::identify(&self.folder, rel, flavour);
        let (out, _) = self.change(&script, &script, None, CHECK_LIMIT)?;
        match out.code {
            0 => Ok(Some(String::from_utf8_lossy(&out.stdout).trim().to_string())),
            scripts::GONE => Ok(None),
            _ => Err(refusal(&out)),
        }
    }

    /// What is there of `rel` where it is what making it with `bytes`, or as a folder, leaves; `None` for anything else.
    fn made(&self, rel: &str, bytes: Option<&[u8]>, flavour: Flavour) -> Option<Output> {
        let script = match bytes {
            Some(_) => scripts::check(&self.folder, rel, flavour),
            None => scripts::is_empty_folder(&self.folder, rel),
        };
        let looked = self.short.run(&script, None, CHECK_LIMIT, &self.long);
        looked.ok().filter(|out| {
            let holds = |bytes| Done::parse(&out.stdout, flavour).said == format!("sum {}", checksum(bytes));
            out.code == 0 && bytes.is_none_or(holds)
        })
    }

    /// The copy takes `bytes` as the file a change there `done` with, which its links led to; one outside the folder
    /// waits for the next round.
    fn keep_file(&self, done: &Done, bytes: &[u8]) {
        let Some(rel) = done.at.as_deref().and_then(|at| self.inside(at)) else {
            return;
        };
        let Some(stat) = done.stat.filter(Stat::is_file) else {
            return;
        };
        let _writing = self.writing();
        self.touched().add(&rel);
        let here =
            Round::new(&self.root, &self.beside.join(STAGING)).and_then(|mut round| round.file(&rel, bytes, stat.mode));
        let here = match here {
            Ok(here) => here,
            Err(error) => return ide_core::diag::report("writing a saved file into a remote copy", error),
        };
        let mut manifest = self.manifest.lock_ignoring_poison();
        if !manifest.files.contains_key(&rel) {
            manifest.asked.insert(rel.clone());
        }
        manifest.files.insert(rel, Kept { there: stat, here });
        self.save(&manifest);
    }

    /// The path `at` a script there named, relative to the folder there, where it lies inside it.
    fn inside(&self, at: &str) -> Option<String> {
        let rel = match at.strip_prefix('/') {
            Some(_) => {
                let folder = self.manifest.lock_ignoring_poison().identity.as_ref()?.folder.clone();
                at.strip_prefix(&folder)?.strip_prefix('/')?.to_string()
            }
            None => at.to_string(),
        };
        normalize(&rel)
    }

    /// The copy follows a rename there of `from` to `to`, without the links that could lead out of the copy from their
    /// new place.
    fn moved(&self, from: &str, to: &str) {
        let _writing = self.writing();
        {
            let mut touched = self.touched();
            touched.add(from);
            touched.add(to);
        }
        let mut manifest = self.manifest.lock_ignoring_poison();
        let moving: Vec<String> = manifest
            .files
            .keys()
            .filter(|path| below(path, from))
            .cloned()
            .collect();
        let new_place = |old: &str| format!("{to}{}", &old[from.len()..]);
        let leading: Vec<&String> = moving
            .iter()
            .filter(|old| self.leads_out_at(old, &new_place(old)))
            .collect();
        let renamed = Round::new(&self.root, &self.beside.join(STAGING)).and_then(|mut round| {
            for link in &leading {
                round.delete(link)?;
            }
            round.rename(from, to)
        });
        if let Err(error) = renamed {
            // The next round sets the copy right, which needs the manifest to say what the copy still holds.
            return ide_core::diag::report("renaming in a remote copy", error);
        }
        for link in leading {
            manifest.files.remove(link);
        }
        for old in moving {
            let new = new_place(&old);
            if let Some(mut kept) = manifest.files.remove(&old) {
                kept.here = Here::of(&self.root.join(&new)).unwrap_or(kept.here);
                manifest.files.insert(new.clone(), kept);
            }
            if manifest.asked.remove(&old) {
                manifest.asked.insert(new);
            }
        }
        self.save(&manifest);
    }

    /// The copy follows the deletion there of `rel`, a file or a folder.
    fn deleted(&self, rel: &str) {
        let _writing = self.writing();
        self.touched().add(rel);
        let removed = Round::new(&self.root, &self.beside.join(STAGING)).and_then(|mut round| round.delete_all(rel));
        if let Err(error) = removed {
            // The next round deletes what the manifest still names.
            return ide_core::diag::report("deleting from a remote copy", error);
        }
        let mut manifest = self.manifest.lock_ignoring_poison();
        manifest.files.retain(|path, _| !below(path, rel));
        manifest.asked.retain(|path| !below(path, rel));
        self.save(&manifest);
    }
}

/// Whether `path` is `folder` or lies inside it.
pub(super) fn below(path: &str, folder: &str) -> bool {
    path == folder || path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'))
}

/// `path` relative to the folder with its `.` and `..` resolved; `None` where it leaves the folder.
fn normalize(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    crate::archive::safe(&parts.join("/"))
}

/// What a change script there that ended with its code says, as an error.
fn refusal(out: &Output) -> io::Error {
    let said = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let kind = match out.code {
        scripts::NO_FOLDER | scripts::GONE => io::ErrorKind::NotFound,
        scripts::EXISTS => io::ErrorKind::AlreadyExists,
        scripts::NOT_A_FILE => io::ErrorKind::IsADirectory,
        scripts::OTHER => io::ErrorKind::ResourceBusy,
        scripts::LINK_LOOP => io::ErrorKind::InvalidInput,
        _ if said.contains("ermission denied") => io::ErrorKind::PermissionDenied,
        _ if said.contains("No space") => io::ErrorKind::StorageFull,
        _ if said.contains("Read-only file system") => io::ErrorKind::ReadOnlyFilesystem,
        _ if said.contains("No such file") => io::ErrorKind::NotFound,
        _ => io::ErrorKind::Other,
    };
    if said.is_empty() {
        io::Error::from(kind)
    } else {
        io::Error::new(kind, said)
    }
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod tests;
