//! What the Tests panel keeps of its last run with coverage, without AppKit (E98): the merged reports, the runs whose
//! report is still to read, whether each file still has the text the run measured, and whether the user hid it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use ide_document::Revision;
use ide_test::Tool;
use ide_test::coverage::{Coverage, Format, Lines};

/// A run with coverage whose report is read once it ends.
#[derive(Debug, Clone)]
pub(crate) struct Pending {
    /// The panel's key of the run.
    pub(crate) key: u64,
    pub(crate) tool: Tool,
    /// The folder the tool ran in, which the report's relative paths start from.
    pub(crate) folder: PathBuf,
    pub(crate) report: PathBuf,
    pub(crate) format: Format,
    /// The run is on a server, whose report comes back with the end of the run's output rather than from a file.
    pub(crate) there: bool,
}

/// Whether a file still holds the text the run measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Seen {
    /// It did when its editor first asked, at this revision of the document.
    Same(Revision),
    /// It changed since.
    Changed,
}

/// A file's share as the panel lists it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FileRow {
    pub(crate) path: PathBuf,
    /// The path below the panel's folder, or the whole path outside it.
    pub(crate) label: String,
    pub(crate) percent: f64,
}

#[derive(Default)]
pub(crate) struct Shown {
    files: HashMap<PathBuf, Rc<Lines>>,
    seen: HashMap<PathBuf, Seen>,
    /// When the runs began; a file written later changed after the run read it.
    started: Option<SystemTime>,
    /// When each file of the reports was last written, as it was when its report was read.
    written: HashMap<PathBuf, SystemTime>,
    pending: Vec<Pending>,
    /// The reports of ended runs being read.
    reading: usize,
    /// What the panel says once the last report was read: tools that could not run with coverage or wrote no report.
    notes: Vec<String>,
    /// The user hid the marks and the list.
    pub(crate) hidden: bool,
    /// How many times runs with coverage began, so that a report of an earlier one read late is left out.
    generation: u64,
}

impl Shown {
    /// New runs with coverage begin at `now`: what the last ones said goes.
    pub(crate) fn start(&mut self, now: SystemTime) {
        self.files.clear();
        self.seen.clear();
        self.written.clear();
        self.pending.clear();
        self.reading = 0;
        self.notes.clear();
        self.started = Some(now);
        self.generation += 1;
    }

    /// Which runs with coverage are the current ones.
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// The run `key` did not start: there is no report of it to wait for.
    pub(crate) fn not_started(&mut self, key: u64) {
        self.pending.retain(|p| p.key != key);
    }

    pub(crate) fn wait_for(&mut self, pending: Pending) {
        self.pending.push(pending);
    }

    pub(crate) fn note(&mut self, note: String) {
        self.notes.push(note);
    }

    /// The notes, once no report is left to wait for or to read; they are said once.
    pub(crate) fn notes_if_done(&mut self) -> Vec<String> {
        if self.pending.is_empty() && self.reading == 0 {
            std::mem::take(&mut self.notes)
        } else {
            Vec::new()
        }
    }

    /// Whether the report of the run `key` comes back from a server, which hands it over once the run's output ended.
    pub(crate) fn comes_back(&self, key: u64) -> bool {
        self.pending.iter().any(|p| p.key == key && p.there)
    }

    /// The run `key` ended: its report is to be read, if it was a run with coverage.
    pub(crate) fn ended(&mut self, key: u64) -> Option<Pending> {
        let at = self.pending.iter().position(|p| p.key == key)?;
        self.reading += 1;
        Some(self.pending.remove(at))
    }

    /// A report that [`Shown::ended`] handed out was read.
    pub(crate) fn read(&mut self) {
        self.reading = self.reading.saturating_sub(1);
    }

    /// Takes a report read: its files, a line run by any tool counting as run.
    pub(crate) fn took(&mut self, report: &Coverage) {
        for (path, lines) in report.files() {
            self.seen.remove(path);
            let mut merged = self.files.get(path).map(|known| (**known).clone()).unwrap_or_default();
            merged.merge(lines);
            self.files.insert(path.clone(), Rc::new(merged));
        }
    }

    /// Takes when the files of a report read were last written.
    pub(crate) fn wrote(&mut self, written: impl IntoIterator<Item = (PathBuf, SystemTime)>) {
        self.written.extend(written);
    }

    /// When `path` was last written, as it was when its report was read.
    pub(crate) fn written(&self, path: &Path) -> Option<SystemTime> {
        self.written.get(path).copied()
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The lines of `path` for its editor at `revision` of a document that is `dirty`, and whether they are stale;
    /// `modified` is when the file was last written. The third answer says the marks just turned stale, so the whole
    /// column is drawn again.
    pub(crate) fn lines_of(
        &mut self,
        path: &Path,
        revision: Revision,
        dirty: bool,
        modified: impl FnOnce() -> Option<SystemTime>,
    ) -> Option<(Rc<Lines>, bool, bool)> {
        if self.hidden {
            return None;
        }
        let lines = self.files.get(path)?.clone();
        let (stale, turned) = match self.seen.get(path).copied() {
            Some(Seen::Same(seen)) if seen == revision => (false, false),
            Some(Seen::Same(_)) => {
                self.seen.insert(path.to_path_buf(), Seen::Changed);
                (true, true)
            }
            Some(Seen::Changed) => (true, false),
            None => {
                let later = |written: SystemTime| self.started.is_some_and(|started| written > started);
                let changed = dirty || modified().is_some_and(later);
                let seen = if changed { Seen::Changed } else { Seen::Same(revision) };
                self.seen.insert(path.to_path_buf(), seen);
                (changed, false)
            }
        };
        Some((lines, stale, turned))
    }

    /// Each file's share, by path, its label below `root` where it is there.
    pub(crate) fn rows(&self, root: &Path) -> Vec<FileRow> {
        if self.hidden {
            return Vec::new();
        }
        let mut rows: Vec<FileRow> = self
            .files
            .iter()
            .filter_map(|(path, lines)| {
                Some(FileRow {
                    path: path.clone(),
                    label: path.strip_prefix(root).unwrap_or(path).display().to_string(),
                    percent: lines.percent()?,
                })
            })
            .collect();
        rows.sort_by(|a, b| a.path.cmp(&b.path));
        rows
    }
}

#[cfg(test)]
mod tests;
