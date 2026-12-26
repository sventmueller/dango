//! Reading the diffs of orders on the git lane, for their tabs and for partial acceptance (C55, E224).

use std::path::{Path, PathBuf};
use std::time::Instant;

use ide_factory::{Order, OrderId};

use super::delivery::{Delivery, RepositoryNews};
use super::diffs::{Read, ReviewFile};
use super::not_run::NotRun;
use super::owed::Owed;
use super::{Leitstand, git};
use crate::model::detail::Section;

/// The hunks of the diff `order` of `root` holds now, and why they could not be read; read on the git lane first
/// where they are not known.
pub(super) fn sections(leitstand: &Leitstand, root: &Path, order: &OrderId) -> Option<(Vec<Section>, Option<String>)> {
    let key = leitstand.with_order(root, order, key)?;
    let now = Instant::now();
    let shown = leitstand.folders.borrow().get(root)?.diffs.shown(order, &key, now);
    if shown.read {
        read(leitstand, root, order, key, now);
    }
    Some((shown.sections, shown.failure))
}

/// Reads the diff `key` of `order` on the git lane, each hunk named as G2 rejects it.
fn read(leitstand: &Leitstand, root: &Path, order: &OrderId, key: String, now: Instant) {
    let Some((base, worktree)) =
        leitstand.with_order(root, order, |o| (o.base().commit.clone(), o.work().worktree().cloned()))
    else {
        return;
    };
    if let Some(folder) = leitstand.folders.borrow_mut().get_mut(root) {
        folder.diffs.asked(order, &key, now);
    }
    let (folder, id) = (root.to_path_buf(), order.clone());
    let owed = {
        let (root, order, key) = (folder.clone(), id.clone(), key.clone());
        Owed::new(leitstand.back(), move |why| {
            let read = Box::new(Err(why));
            Delivery::Repository(root, RepositoryNews::Diff { order, key, read })
        })
    };
    leitstand.bridge.on_lane(root, owed, move |main, _| {
        let read = worktree.as_ref().zip(base.as_ref()).map_or_else(
            || Ok(Default::default()),
            |(tree, base)| {
                let copy = git::open_in(&main?, tree.as_path())?;
                let diffs = copy.diff_since(base.as_str(), &[] as &[PathBuf])?;
                Ok((sections_of(&diffs), files_of(diffs)))
            },
        );
        let read = read.map_err(|error: ide_git::Error| error.into());
        let news = RepositoryNews::Diff {
            order: id.clone(),
            key: key.clone(),
            read: Box::new(read),
        };
        Delivery::Repository(folder.clone(), news)
    });
}

/// The read of the diff `key` of `order` ended; the views hear of it.
pub(super) fn diff_read(leitstand: &Leitstand, root: &Path, order: &OrderId, key: &str, read: Result<Read, NotRun>) {
    if let Some(folder) = leitstand.folders.borrow_mut().get_mut(root) {
        folder.diffs.came(order, key, read);
    }
    leitstand.changed(root);
}

/// The diff of `order` by file with its hunks' ids, as last read for the diff the order holds now.
pub fn review_files(leitstand: &Leitstand, root: &Path, order: &OrderId) -> Vec<ReviewFile> {
    let Some(key) = leitstand.with_order(root, order, key) else {
        return Vec::new();
    };
    leitstand
        .folders
        .borrow()
        .get(root)
        .and_then(|folder| folder.diffs.of(order, &key)?.read.as_ref())
        .map(|(_, files)| files.clone())
        .unwrap_or_default()
}

/// What names the diff of `order`: the head of its branch, the evidence it holds and whether its worktree is the same.
pub(super) fn key(order: &Order) -> String {
    format!(
        "{}|{}|{}",
        order.work().head().map_or("", |(commit, _)| commit.as_str()),
        order
            .review()
            .evidence()
            .map_or("", |evidence| evidence.fingerprint().as_str()),
        order.work().worktree().map_or("", |path| path.as_str())
    )
}

/// `diffs` with the id of each hunk, as [`sections_of`] names them.
fn files_of(diffs: Vec<ide_git::FileDiff>) -> Vec<ReviewFile> {
    diffs
        .into_iter()
        .filter_map(|diff| {
            let file = diff
                .new_path
                .as_ref()
                .or(diff.old_path.as_ref())?
                .to_string_lossy()
                .into_owned();
            let ids = diff.hunks.iter().map(|hunk| git::hunk_id(&file, hunk)).collect();
            Some((diff, ids))
        })
        .collect()
}

/// The hunks of `diffs` as the order tab lists them for partial acceptance, each named by its content.
fn sections_of(diffs: &[ide_git::FileDiff]) -> Vec<Section> {
    let mut sections = Vec::new();
    for diff in diffs {
        let Some(path) = diff.new_path.as_ref().or(diff.old_path.as_ref()) else {
            continue;
        };
        let file = path.to_string_lossy();
        for hunk in &diff.hunks {
            let header = format!(
                "@@ -{},{} +{},{} @@ {}",
                hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count, hunk.section
            );
            sections.push(Section::new(git::hunk_id(&file, hunk), &file, header.trim_end()));
        }
    }
    sections
}
