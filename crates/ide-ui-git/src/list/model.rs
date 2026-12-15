//! What a click on a row of the Git list and opening one do, decided without AppKit.

use crate::model::{RowKey, Section};

/// What a row does when clicked or opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowAction {
    /// Shows the file's diff, in the preview tab or kept.
    Diff {
        preview: bool,
    },
    /// Opens the file in the editor.
    Open,
    /// Opens or closes the row.
    Toggle,
    /// Reads more of the history.
    ReadMore,
    Nothing,
}

fn is_file(key: &RowKey) -> bool {
    matches!(
        key,
        RowKey::File(..) | RowKey::WorktreeFile(..) | RowKey::CommitFile(..) | RowKey::StashFile(..)
    )
}

/// A single click on `key`: a file previews its diff and a commit or stash entry opens, unless the click only adds
/// to the selection.
pub(crate) fn click(key: &RowKey, extends: bool) -> RowAction {
    match key {
        _ if extends => RowAction::Nothing,
        key if is_file(key) => RowAction::Diff { preview: true },
        RowKey::Commit(_) | RowKey::Stash(_) => RowAction::Toggle,
        RowKey::More => RowAction::ReadMore,
        _ => RowAction::Nothing,
    }
}

/// Return or a double click on `key`: a conflicted file opens in the editor, another file keeps its diff, a row with
/// rows below opens or closes.
pub(crate) fn activate(key: &RowKey) -> RowAction {
    match key {
        RowKey::File(Section::Conflicts, _) => RowAction::Open,
        key if is_file(key) => RowAction::Diff { preview: false },
        RowKey::Section(_) | RowKey::Worktree(_) | RowKey::Commit(_) | RowKey::Stash(_) => RowAction::Toggle,
        RowKey::More => RowAction::ReadMore,
        _ => RowAction::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use ide_git::CommitId;

    use super::*;

    fn hash() -> CommitId {
        CommitId::parse(&"0123456789".repeat(4)).unwrap()
    }

    fn files() -> [RowKey; 4] {
        [
            RowKey::File(Section::Changes, PathBuf::from("a.rs")),
            RowKey::WorktreeFile(PathBuf::from("/tree"), PathBuf::from("a.rs")),
            RowKey::CommitFile(hash(), PathBuf::from("a.rs")),
            RowKey::StashFile(hash(), PathBuf::from("a.rs")),
        ]
    }

    #[test]
    fn a_click_on_a_file_previews_its_diff_and_a_double_click_keeps_it() {
        for file in files() {
            assert_eq!(click(&file, false), RowAction::Diff { preview: true }, "{file:?}");
            assert_eq!(activate(&file), RowAction::Diff { preview: false }, "{file:?}");
        }
    }

    #[test]
    fn a_click_that_extends_the_selection_does_nothing_else() {
        for key in files().into_iter().chain([RowKey::Commit(hash()), RowKey::More]) {
            assert_eq!(click(&key, true), RowAction::Nothing, "{key:?}");
        }
    }

    #[test]
    fn a_conflicted_file_opens_in_the_editor_when_activated_but_previews_on_a_click() {
        let conflict = RowKey::File(Section::Conflicts, PathBuf::from("clash.rs"));
        assert_eq!(activate(&conflict), RowAction::Open);
        assert_eq!(click(&conflict, false), RowAction::Diff { preview: true });
    }

    #[test]
    fn commits_and_stashes_open_on_a_click_and_sections_only_when_activated() {
        for key in [RowKey::Commit(hash()), RowKey::Stash(hash())] {
            assert_eq!(click(&key, false), RowAction::Toggle);
            assert_eq!(activate(&key), RowAction::Toggle);
        }
        let section = RowKey::Section(Section::Changes);
        assert_eq!(click(&section, false), RowAction::Nothing);
        assert_eq!(activate(&section), RowAction::Toggle);
        let tree = RowKey::Worktree(PathBuf::from("/tree"));
        assert_eq!(click(&tree, false), RowAction::Nothing);
        assert_eq!(activate(&tree), RowAction::Toggle);
    }

    #[test]
    fn the_more_row_reads_more_history_and_the_rest_row_does_nothing() {
        assert_eq!(click(&RowKey::More, false), RowAction::ReadMore);
        assert_eq!(activate(&RowKey::More), RowAction::ReadMore);
        let rest = RowKey::Rest(Section::Changes);
        assert_eq!(click(&rest, false), RowAction::Nothing);
        assert_eq!(activate(&rest), RowAction::Nothing);
    }
}
