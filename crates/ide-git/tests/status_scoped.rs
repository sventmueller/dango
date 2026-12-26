//! A status of only the changed paths, merged into the last one, is the full status, over random edits (E363).

#![expect(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

#[expect(dead_code, reason = "each test file uses a different part of the helpers")]
mod common;

use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

use common::{Scratch, write};
use ide_git::{EntryKind, MOST_SCOPED_PATHS, Repository, Status, StatusOptions, Untracked};
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed, TestRunner};

/// The tracked files, with a space, a wildcard and a folder among them.
const FILES: [&str; 6] = [
    "a.txt",
    "with space.txt",
    "st*r.txt",
    "src/lib.rs",
    "src/deep/x.rs",
    "b.txt",
];

/// One thing done to the working tree or the index.
#[derive(Debug, Clone)]
enum Edit {
    /// Writes one of three texts into a file, the first being the committed one.
    Write(usize, u8),
    Delete(usize),
    /// A file git does not track yet.
    Create(u8),
    /// Stages a file, which a watcher reports as a change under `.git`.
    Stage(usize),
    /// Renames a file in the index, as `git mv` does.
    Move(usize),
}

fn edit() -> impl Strategy<Value = Edit> {
    prop_oneof![
        4 => (0..FILES.len(), 0u8..3).prop_map(|(file, text)| Edit::Write(file, text)),
        2 => (0..FILES.len()).prop_map(Edit::Delete),
        2 => (0u8..4).prop_map(Edit::Create),
        1 => (0..FILES.len()).prop_map(Edit::Stage),
        1 => (0..FILES.len()).prop_map(Edit::Move),
    ]
}

fn text(file: &str, variant: u8) -> String {
    match variant {
        0 => format!("{file}\n"),
        1 => format!("{file}\nchanged\n"),
        _ => format!("{file} rewritten\n"),
    }
}

/// The status in git's order of entries.
fn canonical(mut status: Status) -> Status {
    status.entries.sort_by(|a, b| {
        let group = |kind: &EntryKind| match kind {
            EntryKind::Untracked => 1,
            EntryKind::Ignored => 2,
            _ => 0,
        };
        (group(&a.kind), a.path.as_os_str().as_bytes()).cmp(&(group(&b.kind), b.path.as_os_str().as_bytes()))
    });
    status
}

/// Applies `edit` in `repo`: the paths it changed in the working tree, or `None` for a change in `.git`, after which
/// only a full status is read.
fn apply(scratch: &Scratch, repo: &Repository, edit: &Edit) -> Option<Vec<PathBuf>> {
    let root = repo.root();
    match edit {
        Edit::Write(file, variant) => {
            write(root, FILES[*file], &text(FILES[*file], *variant));
            Some(vec![root.join(FILES[*file])])
        }
        Edit::Delete(file) => {
            let _ = std::fs::remove_file(root.join(FILES[*file]));
            Some(vec![root.join(FILES[*file])])
        }
        Edit::Create(n) => {
            let path = format!("new/{n} file.txt");
            write(root, &path, "new\n");
            Some(vec![root.join(path)])
        }
        Edit::Stage(file) => {
            scratch.try_raw(root, &["add", "--all", "--", FILES[*file]]);
            None
        }
        Edit::Move(file) => {
            let to = format!("moved-{}", FILES[*file].replace('/', "-"));
            scratch.try_raw(root, &["mv", "--", FILES[*file], &to]);
            None
        }
    }
}

fn run(edits: &[Edit]) -> Result<(), TestCaseError> {
    let scratch = Scratch::new("status-scoped");
    let files: Vec<(&str, String)> = FILES.iter().map(|file| (*file, text(file, 0))).collect();
    let files: Vec<(&str, &str)> = files.iter().map(|(file, text)| (*file, text.as_str())).collect();
    let repo = scratch.repository("r", &files);
    let options = StatusOptions {
        untracked: Untracked::All,
        ignored: false,
    };
    let mut base = repo.status(options).unwrap();
    for edit in edits {
        base = match apply(&scratch, &repo, edit) {
            None => repo.status(options).unwrap(),
            Some(paths) => {
                let full = canonical(repo.status(options).unwrap());
                let scoped = ide_git::status_of_paths(&repo, &base, options, &paths).unwrap();
                let scoped = scoped.ok_or_else(|| TestCaseError::fail(format!("no scoped status after {edit:?}")))?;
                prop_assert_eq!(canonical(scoped.clone()), full, "after {:?} in {:?}", edit, edits);
                scoped
            }
        };
    }
    Ok(())
}

#[test]
fn a_status_of_the_changed_paths_merged_into_the_last_one_is_the_full_status() {
    let config = Config {
        cases: 24,
        rng_seed: RngSeed::Fixed(0xe363),
        ..Config::default()
    };
    let mut runner = TestRunner::new(config);
    runner
        .run(&proptest::collection::vec(edit(), 1..10), |edits| run(&edits))
        .unwrap();
}

#[test]
fn too_many_paths_folders_as_one_entry_and_ignored_files_need_a_full_status() {
    let scratch = Scratch::new("status-scoped-full");
    let repo = scratch.repository("r", &[("a.txt", "a\n")]);
    let options = StatusOptions::default();
    let base = repo.status(options).unwrap();
    let many: Vec<PathBuf> = (0..MOST_SCOPED_PATHS)
        .map(|n| repo.root().join(format!("{n}")))
        .collect();
    assert_eq!(ide_git::status_of_paths(&repo, &base, options, &many).unwrap(), None);
    let one = [repo.root().join("a.txt")];
    let folders = StatusOptions {
        untracked: Untracked::Folders,
        ignored: false,
    };
    assert_eq!(ide_git::status_of_paths(&repo, &base, folders, &one).unwrap(), None);
    let ignored = StatusOptions {
        ignored: true,
        ..options
    };
    assert_eq!(ide_git::status_of_paths(&repo, &base, ignored, &one).unwrap(), None);
    assert_eq!(
        ide_git::status_of_paths(&repo, &base, options, &[PathBuf::from("/elsewhere/a.txt")]).unwrap(),
        None,
        "a path outside the working tree"
    );
}

#[test]
fn a_path_that_turned_into_a_folder_needs_a_full_status() {
    let scratch = Scratch::new("status-scoped-folder");
    let repo = scratch.repository("r", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    let options = StatusOptions::default();
    let base = repo.status(options).unwrap();
    std::fs::remove_file(repo.root().join("b.txt")).unwrap();
    write(repo.root(), "b.txt/inside.txt", "x\n");
    let paths = [repo.root().join("b.txt")];
    assert_eq!(ide_git::status_of_paths(&repo, &base, options, &paths).unwrap(), None);
    write(repo.root(), "a.txt", "changed\n");
    let paths = [repo.root().join("a.txt")];
    let scoped = ide_git::status_of_paths(&repo, &base, options, &paths)
        .unwrap()
        .unwrap();
    assert_eq!(scoped.branch, base.branch);
    assert_eq!(
        scoped.entries.len(),
        1,
        "the rest stays as the last full status had it: {scoped:?}"
    );
}

#[test]
fn an_untracked_folder_moved_away_takes_its_files_out_of_the_status() {
    let scratch = Scratch::new("status-scoped-folder-gone");
    let repo = scratch.repository("r", &[("a.txt", "a\n")]);
    write(repo.root(), "new/x.txt", "x\n");
    write(repo.root(), "newer.txt", "x\n");
    let options = StatusOptions {
        untracked: Untracked::All,
        ignored: false,
    };
    let base = repo.status(options).unwrap();
    std::fs::rename(repo.root().join("new"), scratch.path("elsewhere")).unwrap();
    let scoped = ide_git::status_of_paths(&repo, &base, options, &[repo.root().join("new")])
        .unwrap()
        .unwrap();
    let paths: Vec<&PathBuf> = scoped.entries.iter().map(|entry| &entry.path).collect();
    assert_eq!(paths, [&PathBuf::from("newer.txt")]);
}
