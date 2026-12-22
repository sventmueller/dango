//! The self-test's hooks of `review.rs`.

use std::path::PathBuf;

use super::*;

/// A file of a review as the self-test reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeFile {
    /// The path after, or before for a deleted file.
    pub path: PathBuf,
    /// Whether it is marked as looked through.
    pub viewed: bool,
    /// Whether its hunks are hidden.
    pub collapsed: bool,
    /// Its hunks that carry an entry.
    pub hunks: Vec<ReviewHunk>,
}

impl ReviewDiff {
    /// The files on view, in their order.
    pub fn probe_files(&self) -> Vec<ProbeFile> {
        let state = self.ivars().state.borrow();
        state
            .files
            .iter()
            .map(|file| ProbeFile {
                path: file.path().to_path_buf(),
                viewed: file.viewed,
                collapsed: state.shown.collapsed.contains(file.path()),
                hunks: file.hunks.clone(),
            })
            .collect()
    }

    /// How many rows the table has.
    pub fn probe_rows(&self) -> usize {
        usize::try_from(self.table().numberOfRows()).unwrap_or(0)
    }

    /// Clicks the checkbox of the hunk `id`, which flips whether it is kept; whether the click got through.
    pub fn probe_click_hunk(&self, id: &str) -> bool {
        let found = {
            let state = self.ivars().state.borrow();
            state.files.iter().enumerate().find_map(|(f, file)| {
                let h = file.hunks.iter().position(|hunk| hunk.id == id)?;
                Some((model::ordinal(&state.files, f, h), !file.hunks[h].accepted))
            })
        };
        found.is_some_and(|(ordinal, accepted)| self.toggle_hunk(ordinal, accepted))
    }

    /// Clicks the "looked through" checkbox of the file at `path`; whether the click got through.
    pub fn probe_click_viewed(&self, path: &Path) -> bool {
        let found = {
            let state = self.ivars().state.borrow();
            state
                .files
                .iter()
                .position(|file| file.path() == path)
                .map(|f| (f, !state.files[f].viewed))
        };
        found.is_some_and(|(f, viewed)| self.mark_viewed(f, viewed))
    }

    /// The file and the number of the hunk `id`.
    fn probe_hunk(&self, id: &str) -> Option<(usize, usize)> {
        let state = self.ivars().state.borrow();
        state
            .files
            .iter()
            .enumerate()
            .find_map(|(f, file)| Some((f, file.hunks.iter().position(|hunk| hunk.id == id)?)))
    }

    /// Opens the hunk `id` as an excerpt, as its button does; whether its owner made one.
    pub fn probe_open_excerpt(&self, id: &str) -> bool {
        let Some(hunk) = self.probe_hunk(id) else {
            return false;
        };
        let rows = isize::try_from(self.probe_rows()).unwrap_or(0);
        let row = (0..rows).find(|row| self.ivars().state.borrow().hunk_at(*row) == Some(hunk));
        let Some(row) = row else { return false };
        self.open_excerpt(row);
        self.ivars().state.borrow().has_excerpt(hunk.0, hunk.1)
    }

    /// Closes the excerpt of the hunk `id`, as its button does; whether it closed at once.
    pub fn probe_close_excerpt(&self, id: &str) -> bool {
        let Some((f, h)) = self.probe_hunk(id) else {
            return false;
        };
        let ordinal = model::ordinal(&self.ivars().state.borrow().files, f, h);
        self.close_excerpt(ordinal);
        !self.ivars().state.borrow().has_excerpt(f, h)
    }
}
