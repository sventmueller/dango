use std::path::PathBuf;

use ide_git::{EntryKind, FileState, StatusEntry};
use splat_i18n::t;

use super::menu_entries;
use crate::model::{FileRow, Mark, Model, RowKey, Section};

fn row(path: &str, mark: Mark) -> FileRow {
    FileRow {
        entry: StatusEntry {
            path: PathBuf::from(path),
            kind: EntryKind::Ordinary,
            index: FileState::Modified,
            worktree: FileState::Modified,
            submodule: None,
        },
        mark,
    }
}

fn model() -> Model {
    Model {
        conflicts: vec![row("clash.rs", Mark::Conflict)],
        staged: vec![row("ready.rs", Mark::Modified)],
        changes: vec![row("draft.rs", Mark::Modified), row("other.rs", Mark::Added)],
        ..Model::default()
    }
}

fn file(section: Section, path: &str) -> RowKey {
    RowKey::File(section, PathBuf::from(path))
}

/// The menu's titles with their actions' names, a separator as `-`.
fn menu(keys: &[RowKey]) -> Vec<String> {
    menu_entries(keys, &model())
        .into_iter()
        .map(|(title, action)| match action {
            Some(action) => format!("{title} {}", action.name().to_str().unwrap()),
            None => "-".to_string(),
        })
        .collect()
}

#[test]
fn a_section_offers_its_all_action_the_graph_its_branches_and_the_others_offer_none() {
    assert_eq!(
        menu(&[RowKey::Section(Section::Staged)]),
        [format!("{} ideGitUnstageAll:", t("Alle zurücknehmen"))]
    );
    assert_eq!(
        menu(&[RowKey::Section(Section::Changes)]),
        [format!("{} ideGitStageAll:", t("Alle vormerken"))]
    );
    assert_eq!(
        menu(&[RowKey::Section(Section::Commits)]),
        [
            format!("{} ideGitCurrentBranch:", t("Aktueller Branch")),
            format!("{} ideGitAllBranches:", t("Alle Branches")),
        ]
    );
    for section in [Section::Conflicts, Section::Stashes, Section::Worktrees] {
        assert!(menu(&[RowKey::Section(section)]).is_empty(), "{section:?}");
    }
}

#[test]
fn one_changed_file_can_be_diffed_staged_and_discarded() {
    assert_eq!(
        menu(&[file(Section::Changes, "draft.rs")]),
        [
            format!("{} ideGitDiff:", t("Diff zeigen")),
            format!("{} ideGitOpen:", t("Im Editor öffnen")),
            format!("{} ideGitFileHistory:", t("Verlauf der Datei")),
            "-".to_string(),
            format!("{} ideGitStage:", t("Vormerken")),
            "-".to_string(),
            format!("{} ideGitDiscard:", t("Verwerfen …")),
        ]
    );
}

#[test]
fn a_staged_file_is_only_taken_back_and_never_discarded() {
    assert_eq!(
        menu(&[file(Section::Staged, "ready.rs")]),
        [
            format!("{} ideGitDiff:", t("Diff zeigen")),
            format!("{} ideGitOpen:", t("Im Editor öffnen")),
            format!("{} ideGitFileHistory:", t("Verlauf der Datei")),
            "-".to_string(),
            format!("{} ideGitUnstage:", t("Zurücknehmen")),
        ]
    );
}

#[test]
fn several_files_offer_what_fits_any_of_them_without_a_diff() {
    let keys = [
        file(Section::Staged, "ready.rs"),
        file(Section::Changes, "draft.rs"),
        file(Section::Changes, "other.rs"),
    ];
    assert_eq!(
        menu(&keys),
        [
            format!("{} ideGitOpen:", t("Im Editor öffnen")),
            "-".to_string(),
            format!("{} ideGitStage:", t("Vormerken")),
            format!("{} ideGitUnstage:", t("Zurücknehmen")),
            "-".to_string(),
            format!("{} ideGitDiscard:", t("Verwerfen …")),
        ]
    );
}

#[test]
fn conflicts_are_opened_and_marked_resolved() {
    assert_eq!(
        menu(&[file(Section::Conflicts, "clash.rs")]),
        [
            format!("{} ideGitOpen:", t("Im Editor öffnen")),
            format!("{} ideGitFileHistory:", t("Verlauf der Datei")),
            format!("{} ideGitResolve:", t("Als gelöst markieren")),
        ]
    );
}

#[test]
fn commits_get_the_history_menu_and_rows_that_are_gone_get_none() {
    let commit = menu(&[RowKey::Commit(ide_git::CommitId::parse(&"a".repeat(40)).unwrap())]);
    assert_eq!(
        commit.first(),
        Some(&format!("{} ideGitCopyHash:", t("Commit-ID kopieren")))
    );
    assert_eq!(commit.last(), Some(&format!("{} ideGitRevert:", t("Revert"))));
    assert!(menu(&[file(Section::Changes, "gone.rs")]).is_empty());
    assert!(menu(&[RowKey::More]).is_empty());
}

#[test]
fn a_file_below_a_commit_a_stash_entry_or_a_worktree_offers_its_history_and_an_untracked_one_none() {
    let hash = ide_git::CommitId::parse(&"a".repeat(40)).unwrap();
    let history = format!("{} ideGitFileHistory:", t("Verlauf der Datei"));
    let mut keys = vec![
        RowKey::CommitFile(hash.clone(), "a.rs".into()),
        RowKey::StashFile(hash, "a.rs".into()),
    ];
    if cfg!(feature = "worktrees") {
        keys.push(RowKey::WorktreeFile("/tree".into(), "a.rs".into()));
    }
    for key in keys {
        let entries = menu(std::slice::from_ref(&key));
        assert_eq!(entries.last(), Some(&history), "{key:?}");
        assert_eq!(entries.iter().filter(|entry| **entry == history).count(), 1);
    }
    let mut model = model();
    model.changes[0].mark = Mark::Untracked;
    let untracked = menu_entries(&[file(Section::Changes, "draft.rs")], &model);
    assert!(untracked.iter().all(|(title, _)| *title != t("Verlauf der Datei")));
}
