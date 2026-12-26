//! Two files on disk compared, as `--diff` of the terminal command asks (E564).

use std::io;
use std::path::{Path, PathBuf};

use ide_document::Document;
use ide_document::merge::{self, ComparedLine};
use ide_ui_common::workspace_host::{AsWorkspace, TabId};
use splat_i18n::tf;

use super::{CONTEXT, Part, show_parts};
use crate::display_name;
use crate::view::State;

/// Where two files differ.
#[derive(Debug)]
pub struct Comparison {
    old: PathBuf,
    new: PathBuf,
    hunks: Vec<Vec<ComparedLine>>,
}

impl Comparison {
    /// Reads and compares two files, which is too long a wait for the main thread; `/dev/null` counts as empty. An
    /// error comes with the file it is about.
    pub fn read(old: &Path, new: &Path) -> Result<Comparison, (PathBuf, io::Error)> {
        let text = |path: &Path| {
            if path == Path::new("/dev/null") {
                return Ok(String::new());
            }
            let document = Document::open(path).map_err(|error| (path.to_path_buf(), error))?;
            Ok(document.text().to_string())
        };
        Ok(Comparison {
            hunks: merge::compare(&text(old)?, &text(new)?, CONTEXT),
            old: old.to_path_buf(),
            new: new.to_path_buf(),
        })
    }

    /// Shows the comparison in a read-only tab of `workspace`, in place of the one it had for the same two files.
    pub fn show(self, cx: &State, workspace: &(impl AsWorkspace + ?Sized)) -> Option<TabId> {
        let (old, new) = (display_name(&self.old), display_name(&self.new));
        let label = |path: &Path| ide_ui_common::panel::display_path(path);
        let (old_label, new_label) = (label(&self.old), label(&self.new));
        show_parts(
            cx,
            &workspace.as_workspace(),
            key(&self.old, &self.new),
            &format!("{old} ↔ {new}"),
            &tf("Unterschiede zwischen {} und {}", &[&old_label, &new_label]),
            vec![Part {
                old_label: &old_label,
                new_label: &new_label,
                hunks: self.hunks,
            }],
        )
    }
}

/// What the tab that compares `old` and `new` is found by.
pub(super) fn key(old: &Path, new: &Path) -> String {
    // Quoted, as a path may hold the colon between the two.
    format!("compare-files:{old:?}:{new:?}")
}

#[cfg(test)]
mod tests {
    use ide_core::testing::scratch;

    use super::*;

    #[test]
    fn two_files_compare_and_a_missing_side_is_empty() {
        let dir = scratch("compare-files");
        let (old, new) = (dir.join("old.txt"), dir.join("new.txt"));
        std::fs::write(&old, "a\nb\n").unwrap();
        std::fs::write(&new, "a\nB\n").unwrap();
        assert_eq!(Comparison::read(&old, &new).unwrap().hunks.len(), 1);
        assert!(Comparison::read(&old, &old).unwrap().hunks.is_empty());
        let added = Comparison::read(Path::new("/dev/null"), &new).unwrap();
        assert!(added.hunks[0].iter().all(|line| line.old.is_none()));
    }

    #[test]
    fn two_comparisons_share_a_tab_only_for_the_same_two_files() {
        let of = |old: &str, new: &str| key(Path::new(old), Path::new(new));
        assert_ne!(of("/tmp/a", "/tmp/b:/tmp/c"), of("/tmp/a:/tmp/b", "/tmp/c"));
        assert_ne!(of("/tmp/a", "/tmp/b\":\"/tmp/c"), of("/tmp/a\":\"/tmp/b", "/tmp/c"));
        assert_eq!(of("/tmp/a", "/tmp/b"), of("/tmp/a", "/tmp/b"));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_named() {
        let dir = scratch("compare-unread");
        let (there, gone) = (dir.join("there.txt"), dir.join("gone.txt"));
        std::fs::write(&there, "a\n").unwrap();
        let (path, error) = Comparison::read(&there, &gone).unwrap_err();
        assert_eq!((path, error.kind()), (gone, io::ErrorKind::NotFound));
    }
}
