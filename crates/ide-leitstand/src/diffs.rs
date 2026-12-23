//! The diff of each order since its base as its tab shows it and offers its hunks for partial acceptance (C55, E224).
//! What was read belongs to the diff it was read for, which a key names: once the order holds another one, hunks of
//! the earlier diff never show, and an answer for it that comes late is dropped.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ide_core::explain::Explain;
use ide_factory::{HunkId, Order, OrderId};

use super::delivery::{Delivery, RepositoryNews};
use super::not_run::NotRun;
use super::owed::Owed;
use super::{Leitstand, git};
use crate::model::detail::Section;

/// How long a failed read shows before the diff is read again.
const READ_AGAIN: Duration = Duration::from_secs(10);

/// A file's diff with the id of each of its hunks.
pub(super) type ReviewFile = (ide_git::FileDiff, Vec<HunkId>);

/// The hunks of an order's diff and the diff of each of its files.
pub(super) type Read = (Vec<Section>, Vec<ReviewFile>);

/// The diffs of one folder's orders as last read, or being read.
#[derive(Default)]
pub(super) struct Diffs(BTreeMap<OrderId, Diff>);

struct Diff {
    key: String,
    read: Option<Read>,
    /// Why the last read failed, which shows until the next one ends.
    failure: Option<String>,
    asked: Instant,
}

/// What the tab shows of an order's diff now.
#[derive(Debug, PartialEq, Eq)]
struct Shown {
    sections: Vec<Section>,
    failure: Option<String>,
    /// The diff has to be read, the first time or again.
    read: bool,
}

impl Diffs {
    fn of(&self, order: &OrderId, key: &str) -> Option<&Diff> {
        self.0.get(order).filter(|diff| diff.key == key)
    }

    /// What is known of the diff `key` of `order` at `now`; the caller has it read when it says so.
    fn shown(&self, order: &OrderId, key: &str, now: Instant) -> Shown {
        let Some(diff) = self.of(order, key) else {
            return Shown {
                sections: Vec::new(),
                failure: None,
                read: true,
            };
        };
        Shown {
            sections: diff
                .read
                .as_ref()
                .map(|(sections, _)| sections.clone())
                .unwrap_or_default(),
            failure: diff.failure.clone(),
            read: diff.failure.is_some() && now.saturating_duration_since(diff.asked) > READ_AGAIN,
        }
    }

    /// The diff `key` of `order` is being read from `now` on; why its last read failed stays until then.
    fn asked(&mut self, order: &OrderId, key: &str, now: Instant) {
        let failure = self.of(order, key).and_then(|diff| diff.failure.clone());
        let diff = Diff {
            key: key.to_string(),
            read: None,
            failure,
            asked: now,
        };
        self.0.insert(order.clone(), diff);
    }

    /// The order is gone.
    pub(super) fn forget(&mut self, order: &OrderId) {
        self.0.remove(order);
    }

    /// The read of the diff `key` of `order` ended.
    fn came(&mut self, order: &OrderId, key: &str, read: Result<Read, NotRun>) {
        let Some(diff) = self.0.get_mut(order).filter(|diff| diff.key == key) else {
            return;
        };
        match read {
            Ok(read) => (diff.read, diff.failure) = (Some(read), None),
            Err(why) => diff.failure = Some(why.explain()),
        }
    }
}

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
    let Some((base, worktree)) = leitstand.with_order(root, order, |o| {
        (o.base().commit.clone(), o.work().worktree().map(PathBuf::from))
    }) else {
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
        let read = worktree.as_ref().map_or_else(
            || Ok(Default::default()),
            |tree| {
                let diffs = git::open_in(&main?, tree)?.diff_since(&base, &[] as &[PathBuf])?;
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

/// The diff of `order` by file with its hunks' ids, as last read for the diff the order holds now (E224).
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
fn key(order: &Order) -> String {
    format!(
        "{}|{}|{}",
        order.work().head().map_or("", |(commit, _)| commit),
        order.review().evidence().map_or("", |evidence| evidence.fingerprint()),
        order.work().worktree().unwrap_or_default()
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

/// The hunks of `diffs` as the order tab lists them for partial acceptance (C55), each named by its content.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn sections(name: &str) -> Vec<Section> {
        vec![Section::new(HunkId(name.into()), "a.rs", "@@ -1 +1 @@")]
    }

    fn order() -> OrderId {
        OrderId("o-1".into())
    }

    #[test]
    fn hunks_read_for_an_earlier_diff_never_show() {
        let (mut diffs, now) = (Diffs::default(), Instant::now());
        assert!(diffs.shown(&order(), "one", now).read);
        diffs.asked(&order(), "one", now);
        assert!(!diffs.shown(&order(), "one", now).read, "the read is on its way");
        diffs.came(&order(), "one", Ok((sections("h"), Vec::new())));
        assert_eq!(diffs.shown(&order(), "one", now).sections, sections("h"));

        let other = diffs.shown(&order(), "two", now);
        assert!(other.sections.is_empty() && other.read);
        diffs.asked(&order(), "two", now);
        diffs.came(&order(), "one", Ok((sections("late"), Vec::new())));
        assert!(diffs.shown(&order(), "two", now).sections.is_empty());
    }

    #[test]
    fn a_failed_read_shows_for_a_while_and_until_the_next_one_ended() {
        let (mut diffs, now) = (Diffs::default(), Instant::now());
        diffs.asked(&order(), "one", now);
        diffs.came(&order(), "one", Err(NotRun::Lost));
        let failed = |read| Shown {
            sections: Vec::new(),
            failure: Some(NotRun::Lost.explain()),
            read,
        };
        assert_eq!(diffs.shown(&order(), "one", now + READ_AGAIN), failed(false));
        let later = now + READ_AGAIN + Duration::from_secs(1);
        assert_eq!(diffs.shown(&order(), "one", later), failed(true));
        diffs.asked(&order(), "one", later);
        assert_eq!(diffs.shown(&order(), "one", later), failed(false));
        diffs.came(&order(), "one", Ok((sections("h"), Vec::new())));
        assert_eq!(diffs.shown(&order(), "one", later).failure, None);
    }
}
