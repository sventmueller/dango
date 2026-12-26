//! Which paths staging, unstaging and discarding act on and what discarding asks first, decided without AppKit.

use std::path::{Path, PathBuf};

use splat_i18n::{t, tf};

use crate::model::{FileRow, Mark, Model, RowKey, Section};

fn rows<'a>(model: &'a Model, keys: &'a [RowKey], section: Section) -> impl Iterator<Item = &'a FileRow> {
    keys.iter().filter_map(move |key| match key {
        RowKey::File(s, path) if *s == section => model.file(*s, path),
        _ => None,
    })
}

pub(crate) fn to_stage(model: &Model, keys: &[RowKey]) -> Vec<PathBuf> {
    rows(model, keys, Section::Changes)
        .map(|r| r.path().to_path_buf())
        .collect()
}

/// A renamed file takes the path it came from along.
pub(crate) fn to_unstage(model: &Model, keys: &[RowKey]) -> Vec<PathBuf> {
    rows(model, keys, Section::Staged)
        .flat_map(|row| row.from().into_iter().chain([row.path()]))
        .map(Path::to_path_buf)
        .collect()
}

pub(crate) fn to_resolve(model: &Model, keys: &[RowKey]) -> Vec<PathBuf> {
    rows(model, keys, Section::Conflicts)
        .map(|r| r.path().to_path_buf())
        .collect()
}

/// A file with conflicts is not discarded.
pub(crate) fn to_discard(model: &Model, keys: &[RowKey]) -> Vec<FileRow> {
    rows(model, keys, Section::Changes)
        .filter(|r| r.mark != Mark::Conflict)
        .cloned()
        .collect()
}

/// What Space does.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Toggle {
    StageAll,
    UnstageAll,
    Each { stage: Vec<RowKey>, unstage: Vec<RowKey> },
}

/// Space on `keys`: a section's row alone means all of its files.
pub(crate) fn toggle(keys: Vec<RowKey>) -> Toggle {
    match keys.as_slice() {
        [RowKey::Section(Section::Changes)] => return Toggle::StageAll,
        [RowKey::Section(Section::Staged)] => return Toggle::UnstageAll,
        _ => {}
    }
    let (unstage, stage) = keys
        .into_iter()
        .partition(|k| matches!(k, RowKey::File(Section::Staged, _)));
    Toggle::Each { stage, unstage }
}

/// The paths of the files `new` git keeps no content of, and of those among them it has marked to be added, which are
/// unstaged before they are deleted on a server.
pub(crate) fn to_delete(new: &[FileRow]) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let path = |row: &FileRow| row.path().to_path_buf();
    let marked = new.iter().filter(|row| !row.untracked()).map(path).collect();
    (new.iter().map(path).collect(), marked)
}

/// The question before discarding `rows`, `first` among them, `on_server` or on this Mac: its message, its explanation
/// and the button's title.
pub(crate) fn discard_texts(first: &FileRow, rows: &[FileRow], on_server: bool) -> (String, String, &'static str) {
    let untracked = rows.iter().filter(|r| r.only_copy()).count();
    let no_trash = t("Dort gibt es keinen Papierkorb; das Löschen lässt sich nicht widerrufen.");
    match (rows.len(), untracked) {
        (1, 1) if on_server => (
            tf("„{}“ auf dem Server löschen?", &[&first.path().display().to_string()]),
            no_trash.to_owned(),
            t("Löschen"),
        ),
        (n, 1..) if on_server => {
            let gone = t(
                "Nicht vorgemerkte Änderungen gehen verloren, nicht versionierte Dateien und Ordner werden auf dem Server gelöscht.",
            );
            (several(rows, n), format!("{gone}\n{no_trash}"), t("Verwerfen"))
        }
        _ => {
            let (message, info, action) = trash_texts(first, rows, untracked);
            (message, info.to_owned(), action)
        }
    }
}

fn several(rows: &[FileRow], n: usize) -> String {
    if rows.iter().any(FileRow::is_folder) {
        tf("Änderungen an {} Dateien und Ordnern verwerfen?", &[&n.to_string()])
    } else {
        tf("Änderungen an {} Dateien verwerfen?", &[&n.to_string()])
    }
}

/// [`discard_texts`] where the `untracked` files among `rows` go to the Trash.
fn trash_texts(first: &FileRow, rows: &[FileRow], untracked: usize) -> (String, &'static str, &'static str) {
    let name = first.path().display().to_string();
    let folders = rows.iter().any(FileRow::is_folder);
    match (rows.len(), untracked) {
        (1, 1) => (
            tf("„{}“ in den Papierkorb legen?", &[&name]),
            if folders {
                t("Der Ordner ist nicht versioniert; Git kann ihn und was darin liegt nicht wiederherstellen.")
            } else {
                t("Die Datei ist nicht versioniert; Git kann sie nicht wiederherstellen.")
            },
            t("In den Papierkorb legen"),
        ),
        (1, _) => (
            tf("Änderungen an „{}“ verwerfen?", &[&name]),
            t("Die nicht vorgemerkten Änderungen gehen verloren. Das lässt sich nicht widerrufen."),
            t("Verwerfen"),
        ),
        (n, _) if folders => (
            several(rows, n),
            t(
                "Nicht vorgemerkte Änderungen gehen verloren, nicht versionierte Dateien und Ordner kommen in den Papierkorb.",
            ),
            t("Verwerfen"),
        ),
        (n, _) => (
            several(rows, n),
            t("Nicht vorgemerkte Änderungen gehen verloren, nicht versionierte Dateien kommen in den Papierkorb."),
            t("Verwerfen"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use ide_git::{EntryKind, FileState, StatusEntry};

    use super::*;

    fn row(path: &str, kind: EntryKind, mark: Mark) -> FileRow {
        FileRow {
            entry: StatusEntry {
                path: path.into(),
                kind,
                index: FileState::Unmodified,
                worktree: FileState::Modified,
                submodule: None,
            },
            mark,
        }
    }

    #[test]
    fn discarding_an_untracked_folder_says_it_is_a_folder() {
        let folder = row("node_modules/", EntryKind::Untracked, Mark::Untracked);
        let file = row("new.txt", EntryKind::Untracked, Mark::Untracked);
        let changed = row("a.rs", EntryKind::Ordinary, Mark::Modified);
        let (_, info, _) = discard_texts(&folder, std::slice::from_ref(&folder), false);
        assert_eq!(
            info,
            t("Der Ordner ist nicht versioniert; Git kann ihn und was darin liegt nicht wiederherstellen.")
        );
        let (_, info, _) = discard_texts(&file, std::slice::from_ref(&file), false);
        assert_eq!(
            info,
            t("Die Datei ist nicht versioniert; Git kann sie nicht wiederherstellen.")
        );
        let several = [changed.clone(), folder.clone()];
        let (message, info, _) = discard_texts(&several[0], &several, false);
        assert_eq!(message, "Änderungen an 2 Dateien und Ordnern verwerfen?");
        assert_eq!(
            info,
            t(
                "Nicht vorgemerkte Änderungen gehen verloren, nicht versionierte Dateien und Ordner kommen in den Papierkorb."
            )
        );
        let (message, _, _) = discard_texts(&changed, &[changed.clone(), file], false);
        assert_eq!(message, "Änderungen an 2 Dateien verwerfen?");
    }

    #[test]
    fn discarding_one_file_names_it() {
        let changed = row("a.rs", EntryKind::Ordinary, Mark::Modified);
        let (message, info, action) = discard_texts(&changed, std::slice::from_ref(&changed), false);
        assert_eq!(message, "Änderungen an „a.rs“ verwerfen?");
        assert_eq!(
            info,
            t("Die nicht vorgemerkten Änderungen gehen verloren. Das lässt sich nicht widerrufen.")
        );
        assert_eq!(action, t("Verwerfen"));
        let file = row("new.txt", EntryKind::Untracked, Mark::Untracked);
        let (message, _, action) = discard_texts(&file, std::slice::from_ref(&file), false);
        assert_eq!(message, "„new.txt“ in den Papierkorb legen?");
        assert_eq!(action, t("In den Papierkorb legen"));
    }

    #[test]
    fn discarding_a_file_only_marked_to_be_added_says_it_goes_to_the_trash() {
        let mut marked = row("new.txt", EntryKind::Ordinary, Mark::Added);
        marked.entry.worktree = FileState::Added;
        let (message, _, action) = discard_texts(&marked, std::slice::from_ref(&marked), false);
        assert_eq!(message, "„new.txt“ in den Papierkorb legen?");
        assert_eq!(action, t("In den Papierkorb legen"));
    }

    #[test]
    fn discarding_on_a_server_says_that_nothing_goes_to_a_trash() {
        let file = row("new.txt", EntryKind::Untracked, Mark::Untracked);
        let mut marked = row("marked.txt", EntryKind::Ordinary, Mark::Added);
        marked.entry.worktree = FileState::Added;
        let changed = row("a.rs", EntryKind::Ordinary, Mark::Modified);
        let (message, info, action) = discard_texts(&file, std::slice::from_ref(&file), true);
        assert_eq!(message, "„new.txt“ auf dem Server löschen?");
        assert!(info.contains("keinen Papierkorb"), "{info}");
        assert_eq!(action, t("Löschen"));
        let several = [changed.clone(), file.clone()];
        let (message, info, _) = discard_texts(&changed, &several, true);
        assert_eq!(message, "Änderungen an 2 Dateien verwerfen?");
        assert!(
            info.contains("auf dem Server gelöscht") && info.contains("keinen Papierkorb"),
            "{info}"
        );
        let (_, info, _) = discard_texts(&changed, std::slice::from_ref(&changed), true);
        assert!(!info.contains("Papierkorb"), "{info}");
        assert_eq!(
            to_delete(&[file, marked]),
            (vec!["new.txt".into(), "marked.txt".into()], vec!["marked.txt".into()])
        );
    }

    #[test]
    fn space_stages_what_is_unstaged_and_the_reverse_and_takes_a_section_as_a_whole() {
        let file = |section, path: &str| RowKey::File(section, path.into());
        assert_eq!(toggle(vec![RowKey::Section(Section::Changes)]), Toggle::StageAll);
        assert_eq!(toggle(vec![RowKey::Section(Section::Staged)]), Toggle::UnstageAll);
        let mixed = vec![file(Section::Staged, "a"), file(Section::Changes, "b")];
        assert_eq!(
            toggle(mixed),
            Toggle::Each {
                stage: vec![file(Section::Changes, "b")],
                unstage: vec![file(Section::Staged, "a")],
            }
        );
    }

    #[test]
    fn each_action_takes_only_the_files_of_its_section() {
        let mut renamed = row("new.rs", EntryKind::Ordinary, Mark::Modified);
        renamed.entry.kind = EntryKind::Renamed {
            from: "old.rs".into(),
            score: 100,
        };
        let model = Model {
            conflicts: vec![row("c.rs", EntryKind::Ordinary, Mark::Conflict)],
            staged: vec![renamed],
            changes: vec![
                row("w.rs", EntryKind::Ordinary, Mark::Modified),
                row("c.rs", EntryKind::Ordinary, Mark::Conflict),
            ],
            ..Model::default()
        };
        let keys: Vec<RowKey> = [
            (Section::Conflicts, "c.rs"),
            (Section::Staged, "new.rs"),
            (Section::Changes, "w.rs"),
            (Section::Changes, "c.rs"),
            (Section::Changes, "gone.rs"),
        ]
        .into_iter()
        .map(|(section, path)| RowKey::File(section, path.into()))
        .collect();
        assert_eq!(to_stage(&model, &keys), [PathBuf::from("w.rs"), "c.rs".into()]);
        assert_eq!(to_unstage(&model, &keys), [PathBuf::from("old.rs"), "new.rs".into()]);
        assert_eq!(to_resolve(&model, &keys), [PathBuf::from("c.rs")]);
        let discarded: Vec<_> = to_discard(&model, &keys)
            .iter()
            .map(|r| r.path().to_path_buf())
            .collect();
        assert_eq!(discarded, [PathBuf::from("w.rs")], "a conflict is not discarded");
    }
}
