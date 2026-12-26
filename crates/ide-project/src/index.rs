//! The files of a project for quick open: found by a parallel walk that honours the ignore files, with the files git
//! tracks although a rule covers them, patched from the watcher, matched fuzzily on several threads.

use ide_core::{IgnoringPoison, LockIgnoringPoison, LockRepairing};
use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, HashMap, HashSet};
use std::fs;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, RwLock};
use std::time::{Duration, Instant};

use ignore::{DirEntry, ParallelVisitor, ParallelVisitorBuilder, WalkState};

use crate::fuzzy::{Pattern, Scratch};
use crate::watch::{Changes, WatchEvent};
use crate::{Cancel, git_index, rules};

/// Paths matched on one thread; a larger index is split over several.
const CHUNK: usize = 16_384;

/// Paths matched between two looks at the cancel token.
const CANCEL_STRIDE: usize = 1_024;

/// A file that matches a quick-open query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// The path relative to the project folder, with `/` between folders.
    pub path: String,
    /// Higher is better.
    pub(crate) score: i32,
    /// The matched characters of `path` as ranges of UTF-16 code units, for highlighting.
    pub ranges: Vec<Range<usize>>,
}

/// The files of one project that ignore rules do not hide, as paths relative to its folder.
#[derive(Debug, Clone)]
pub struct FileIndex {
    root: PathBuf,
    /// Sorted, so the files below a folder lie together.
    files: Vec<Arc<str>>,
    /// The files git tracks that the ignore rules cover, sorted, whether they are on disk now or not.
    tracked: Vec<Arc<str>>,
    /// The version of git's index `tracked` was read from.
    index: Option<git_index::Version>,
}

impl FileIndex {
    /// Walks `root` on several threads; fails with `Interrupted` when `cancel` stops it.
    pub fn build(root: &Path, cancel: &Cancel) -> io::Result<FileIndex> {
        let root = root.canonicalize()?;
        let index = git_index::version(&root);
        let (files, tracked) = walk_all(&root, cancel)?;
        Ok(FileIndex {
            root,
            files,
            tracked,
            index,
        })
    }

    /// The project folder with links resolved.
    #[cfg(test)]
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn len(&self) -> usize {
        self.files.len()
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn contains(&self, relative: &str) -> bool {
        self.files.binary_search_by(|f| (**f).cmp(relative)).is_ok()
    }

    /// The relative paths in byte order.
    pub fn files(&self) -> impl Iterator<Item = &str> {
        self.files.iter().map(|f| &**f)
    }

    /// Brings the index up to date with what the watcher saw; `Interrupted` leaves it as it was.
    #[cfg(test)]
    pub(crate) fn apply(&mut self, event: &WatchEvent, cancel: &Cancel) -> io::Result<()> {
        match self.plan(event, cancel)? {
            Plan::Rebuild => *self = FileIndex::build(&self.root, cancel)?,
            Plan::Edit(edit) => self.commit(*edit),
        }
        Ok(())
    }

    /// Up to `limit` files matching `query`, best first; empty for an empty query or when `cancel` stops it.
    pub(crate) fn query(&self, query: &str, limit: usize, cancel: &Cancel) -> Vec<Hit> {
        let Some(pattern) = Pattern::new(query) else {
            return Vec::new();
        };
        if limit == 0 {
            return Vec::new();
        }
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        let chunk = CHUNK.max(self.files.len().div_ceil(threads));
        let mut best: Vec<Ranked> = if self.files.len() <= chunk {
            best_of(&self.files, &pattern, limit, cancel)
        } else {
            std::thread::scope(|scope| {
                let workers: Vec<_> = self
                    .files
                    .chunks(chunk)
                    .map(|part| scope.spawn(|| best_of(part, &pattern, limit, cancel)))
                    .collect();
                workers.into_iter().flat_map(|w| w.join().unwrap_or_default()).collect()
            })
        };
        if cancel.is_cancelled() {
            return Vec::new();
        }
        best.sort_unstable_by(|a, b| b.cmp(a));
        best.truncate(limit);
        best.into_iter()
            .filter_map(|ranked| {
                let path = ranked.2.0;
                let found = pattern.find(&path)?;
                Some(Hit {
                    path: path.to_string(),
                    score: found.score,
                    ranges: found.ranges,
                })
            })
            .collect()
    }

    /// Works out from the disk what `event` changed, without changing the index yet.
    fn plan(&self, event: &WatchEvent, cancel: &Cancel) -> io::Result<Plan> {
        let WatchEvent::Changed(changes) = event else {
            return Ok(Plan::Rebuild);
        };
        let subtrees: Vec<String> = changes.subtrees.iter().filter_map(|d| self.relative(d)).collect();
        if changes.rules_changed || subtrees.iter().any(String::is_empty) {
            return Ok(Plan::Rebuild);
        }
        let mut edit = Edit::default();
        let mut matcher = rules::matcher(&self.root);
        for subtree in &subtrees {
            if matcher.matched(subtree, true).is_ignore() {
                continue;
            }
            edit.gone_below.push(format!("{subtree}/"));
            if self.root.join(subtree).is_dir() {
                edit.walk(&self.root, subtree, cancel)?;
            }
        }
        let inside_subtree = |dir: &str| subtrees.iter().any(|s| Path::new(dir).starts_with(s));
        for dir in changes.dirs.iter().filter_map(|d| self.relative(d)) {
            if inside_subtree(&dir) || (!dir.is_empty() && matcher.matched(&dir, true).is_ignore()) {
                continue;
            }
            self.compare(&dir, &mut matcher, &mut edit, cancel)?;
        }
        self.recheck_tracked(changes, &mut edit);
        if changes.git_changed {
            self.retrack(&mut edit);
        }
        Ok(Plan::Edit(Box::new(edit)))
    }

    /// Reads which files git tracks again, as a checkout or `git add -f` changes which covered files belong in.
    fn retrack(&self, edit: &mut Edit) {
        let index = git_index::version(&self.root);
        if index.is_some() && index == self.index {
            let there = |path: &&Arc<str>| self.files.binary_search(path).is_err() && on_disk(&self.root, path);
            return edit.added.extend(self.tracked.iter().filter(there).cloned());
        }
        let walked = |path: &str| self.files.binary_search_by(|f| (**f).cmp(path)).is_ok() && !self.is_tracked(path);
        let mut now: Vec<Arc<str>> = git_index::files(&self.root)
            .into_iter()
            .filter(|path| !walked(path) && !rules::in_git_dir(Path::new(path)))
            .map(Arc::from)
            .collect();
        now.sort_unstable();
        let holds = |list: &[Arc<str>], path: &str| list.binary_search_by(|f| (**f).cmp(path)).is_ok();
        for old in self.tracked.iter().filter(|path| !holds(&now, path)) {
            edit.gone.insert(old.to_string());
        }
        for new in now
            .iter()
            .filter(|path| !self.is_tracked(path) && on_disk(&self.root, path))
        {
            edit.added.push(new.clone());
        }
        edit.tracked = Some((now, index));
    }

    /// Notes the tracked files covered by a rule that came or went with what `changes` name: files directly in a
    /// changed folder, and those in a folder of it that itself came or went.
    fn recheck_tracked(&self, changes: &Changes, edit: &mut Edit) {
        let dirs: HashSet<String> = changes.dirs.iter().filter_map(|d| self.relative(d)).collect();
        let subtrees: Vec<String> = changes.subtrees.iter().filter_map(|d| self.relative(d)).collect();
        let mut there: HashMap<&str, bool> = HashMap::new();
        for path in &self.tracked {
            let indexed = self.files.binary_search(path).is_ok();
            let mut touched = subtrees.iter().any(|s| Path::new(&**path).starts_with(s));
            let mut below: &str = path;
            while !touched && !below.is_empty() {
                let parent = below.rsplit_once('/').map_or("", |(parent, _)| parent);
                touched = dirs.contains(parent)
                    && (below == &**path
                        || *there.entry(below).or_insert_with(|| self.root.join(below).is_dir()) != indexed);
                below = parent;
            }
            if !touched {
                continue;
            }
            if on_disk(&self.root, path) {
                edit.added.push(path.clone());
            } else {
                edit.gone.insert(path.to_string());
            }
        }
    }

    /// Notes how the files directly in `dir` and its subfolders differ from the disk.
    fn compare(
        &self,
        dir: &str,
        matcher: &mut ignore::IncrementalIgnore,
        edit: &mut Edit,
        cancel: &Cancel,
    ) -> io::Result<()> {
        let prefix = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}/")
        };
        let items = match fs::read_dir(self.root.join(dir)).and_then(|items| items.collect::<io::Result<Vec<_>>>()) {
            Ok(items) => items,
            Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {
                edit.gone_below.push(prefix);
                return Ok(());
            }
            // What the index has of a folder that cannot be read just now is a better guess than nothing.
            Err(error) => {
                ide_core::diag::report("listing a changed folder", format!("{dir}: {error}"));
                return Ok(());
            }
        };
        let mut indexed_files = HashSet::new();
        let mut indexed_dirs = HashSet::new();
        let below = self.below(&prefix);
        let mut at = below.start;
        while at < below.end {
            let rest = &self.files[at][prefix.len()..];
            match rest.split_once('/') {
                Some((sub, _)) => {
                    indexed_dirs.insert(sub);
                    at = self.below(&format!("{prefix}{sub}/")).end;
                }
                None => {
                    indexed_files.insert(rest);
                    at += 1;
                }
            }
        }
        let mut disk_files = HashSet::new();
        let mut disk_dirs = HashSet::new();
        for item in items {
            let Some(name) = item.file_name().to_str().map(str::to_string) else {
                continue;
            };
            let Ok(file_type) = item.file_type() else { continue };
            let path = format!("{prefix}{name}");
            if name == rules::GIT_DIR {
                continue;
            }
            let covered = matcher.matched(&path, file_type.is_dir()).is_ignore();
            if file_type.is_dir() {
                // Of a covered folder only the tracked files are listed, which `recheck_tracked` looks after.
                if !covered || (indexed_dirs.contains(name.as_str()) && self.tracks_below(&path)) {
                    disk_dirs.insert(name);
                }
            } else if (!covered || self.is_tracked(&path)) && is_indexed_file(&item.path(), file_type) {
                disk_files.insert(name);
            }
        }
        for gone in indexed_files.iter().filter(|name| !disk_files.contains(**name)) {
            edit.gone.insert(format!("{prefix}{gone}"));
        }
        for new in disk_files.iter().filter(|name| !indexed_files.contains(name.as_str())) {
            edit.added.push(format!("{prefix}{new}").into());
        }
        for gone in indexed_dirs.iter().filter(|name| !disk_dirs.contains(**name)) {
            edit.gone_below.push(format!("{prefix}{gone}/"));
        }
        for new in disk_dirs.iter().filter(|name| !indexed_dirs.contains(name.as_str())) {
            edit.walk(&self.root, &format!("{prefix}{new}"), cancel)?;
        }
        Ok(())
    }

    fn commit(&mut self, mut edit: Edit) {
        if let Some(tracked) = edit.tracked.take() {
            (self.tracked, self.index) = tracked;
        }
        let mut gone: Vec<Range<usize>> = edit
            .gone_below
            .iter()
            .map(|prefix| self.below(prefix))
            .filter(|range| !range.is_empty())
            .collect();
        gone.extend(
            edit.gone
                .iter()
                .filter_map(|path| self.files.binary_search_by(|f| (**f).cmp(path.as_str())).ok())
                .map(|at| at..at + 1),
        );
        if !gone.is_empty() {
            let mut dropped = vec![false; self.files.len()];
            for range in gone {
                dropped[range].fill(true);
            }
            let mut keep = dropped.iter().map(|d| !d);
            self.files.retain(|_| keep.next().unwrap_or(true));
        }
        if edit.added.is_empty() {
            return;
        }
        let mut added = edit.added;
        added.sort_unstable();
        added.dedup();
        let old = std::mem::take(&mut self.files);
        self.files = merge(old, added);
    }

    fn is_tracked(&self, relative: &str) -> bool {
        self.tracked.binary_search_by(|f| (**f).cmp(relative)).is_ok()
    }

    /// Whether git tracks a file below the folder `relative` that the rules cover.
    fn tracks_below(&self, relative: &str) -> bool {
        let folder = format!("{relative}/");
        let at = self.tracked.partition_point(|file| **file < *folder);
        self.tracked.get(at).is_some_and(|file| file.starts_with(&folder))
    }

    /// The positions of the files whose paths start with `prefix`.
    fn below(&self, prefix: &str) -> Range<usize> {
        let start = self.files.partition_point(|f| &**f < prefix);
        let end = start + self.files[start..].partition_point(|f| f.starts_with(prefix));
        start..end
    }

    fn relative(&self, path: &Path) -> Option<String> {
        path.strip_prefix(&self.root).ok()?.to_str().map(str::to_string)
    }
}

enum Plan {
    Rebuild,
    Edit(Box<Edit>),
}

#[derive(Default)]
struct Edit {
    gone: BTreeSet<String>,
    gone_below: Vec<String>,
    added: Vec<Arc<str>>,
    walked: HashSet<String>,
    /// The tracked files the rules cover, read again after git's index changed, and the version they were read from.
    tracked: Option<(Paths, Option<git_index::Version>)>,
}

impl Edit {
    /// Adds the files below `relative`, unless an earlier step of the same edit already walked it.
    fn walk(&mut self, root: &Path, relative: &str, cancel: &Cancel) -> io::Result<()> {
        if self.walked.insert(relative.to_string()) {
            self.added.extend(walk_one(root, relative, cancel)?);
        }
        Ok(())
    }
}

/// A path ranked for a query: score, then shorter, then earlier in byte order.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Ranked(i32, Reverse<usize>, Reverse<Arc<str>>);

fn best_of(chunk: &[Arc<str>], pattern: &Pattern, limit: usize, cancel: &Cancel) -> Vec<Ranked> {
    let mut scratch = Scratch::default();
    let mut kept: BinaryHeap<Reverse<Ranked>> = BinaryHeap::with_capacity(limit.min(chunk.len()) + 1);
    for (n, path) in chunk.iter().enumerate() {
        if n % CANCEL_STRIDE == 0 && cancel.is_cancelled() {
            return Vec::new();
        }
        if let Some(score) = pattern.score(path, &mut scratch) {
            kept.push(Reverse(Ranked(score, Reverse(path.len()), Reverse(path.clone()))));
            if kept.len() > limit {
                kept.pop();
            }
        }
    }
    kept.into_iter().map(|Reverse(ranked)| ranked).collect()
}

fn merge(old: Vec<Arc<str>>, added: Vec<Arc<str>>) -> Vec<Arc<str>> {
    let mut merged = Vec::with_capacity(old.len() + added.len());
    let mut old = old.into_iter().peekable();
    let mut added = added.into_iter().peekable();
    loop {
        let next = match (old.peek(), added.peek()) {
            (Some(a), Some(b)) if a < b => old.next(),
            (Some(a), Some(b)) if a == b => {
                added.next();
                old.next()
            }
            (_, Some(_)) => added.next(),
            (Some(_), None) => old.next(),
            (None, None) => break,
        };
        merged.extend(next);
    }
    merged
}

/// A regular file, or a link to anything but a folder: links are listed, never entered.
fn is_indexed_file(path: &Path, file_type: fs::FileType) -> bool {
    file_type.is_file() || (file_type.is_symlink() && fs::metadata(path).is_ok_and(|m| !m.is_dir()))
}

fn relative_file(root: &Path, entry: &DirEntry) -> Option<Arc<str>> {
    let file_type = entry.file_type()?;
    if entry.depth() == 0 || !is_indexed_file(entry.path(), file_type) {
        return None;
    }
    entry.path().strip_prefix(root).ok()?.to_str().map(Arc::from)
}

fn walk_one(root: &Path, relative: &str, cancel: &Cancel) -> io::Result<Vec<Arc<str>>> {
    let mut found = Vec::new();
    for entry in rules::walker(root, &root.join(relative), true).build() {
        if cancel.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        found.extend(rules::walked(entry).and_then(|entry| relative_file(root, &entry)));
    }
    Ok(found)
}

type Paths = Vec<Arc<str>>;

/// The files the rules let through with the tracked ones they cover that are on disk, and those tracked ones.
fn walk_all(root: &Path, cancel: &Cancel) -> io::Result<(Paths, Paths)> {
    let files = walk_parallel(root, cancel)?;
    let found = |path: &str| files.binary_search_by(|f| (**f).cmp(path)).is_ok();
    let mut tracked: Vec<Arc<str>> = git_index::files(root)
        .into_iter()
        .filter(|path| !found(path) && !rules::in_git_dir(Path::new(path)))
        .map(Arc::from)
        .collect();
    tracked.sort_unstable();
    let present = tracked.iter().filter(|path| on_disk(root, path)).cloned().collect();
    Ok((merge(files, present), tracked))
}

/// Whether `relative` is a file below `root` the index lists.
fn on_disk(root: &Path, relative: &str) -> bool {
    let at = root.join(relative);
    fs::symlink_metadata(&at).is_ok_and(|meta| is_indexed_file(&at, meta.file_type()))
}

fn walk_parallel(root: &Path, cancel: &Cancel) -> io::Result<Vec<Arc<str>>> {
    let found = Mutex::new(Vec::new());
    let mut collect = Collect {
        root,
        cancel,
        found: &found,
    };
    rules::report_unread(root);
    rules::walker(root, root, true).build_parallel().visit(&mut collect);
    if cancel.is_cancelled() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let mut files = found.into_inner().ignoring_poison().concat();
    files.sort_unstable();
    Ok(files)
}

struct Collect<'a> {
    root: &'a Path,
    cancel: &'a Cancel,
    found: &'a Mutex<Vec<Vec<Arc<str>>>>,
}

impl<'a> ParallelVisitorBuilder<'a> for Collect<'a> {
    fn build(&mut self) -> Box<dyn ParallelVisitor + 'a> {
        Box::new(Visitor {
            root: self.root,
            cancel: self.cancel,
            found: self.found,
            mine: Vec::new(),
        })
    }
}

struct Visitor<'a> {
    root: &'a Path,
    cancel: &'a Cancel,
    found: &'a Mutex<Vec<Vec<Arc<str>>>>,
    mine: Vec<Arc<str>>,
}

impl ParallelVisitor for Visitor<'_> {
    fn visit(&mut self, entry: Result<DirEntry, ignore::Error>) -> WalkState {
        if self.cancel.is_cancelled() {
            return WalkState::Quit;
        }
        self.mine
            .extend(rules::walked(entry).and_then(|entry| relative_file(self.root, &entry)));
        WalkState::Continue
    }
}

impl Drop for Visitor<'_> {
    fn drop(&mut self) {
        let mine = std::mem::take(&mut self.mine);
        self.found.lock_ignoring_poison().push(mine);
    }
}

/// A finished walk over the whole project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Indexed {
    pub(crate) files: usize,
    pub(crate) took: Duration,
}

type Answer = Box<dyn FnOnce(Vec<Hit>) + Send>;

struct Asked {
    query: String,
    limit: usize,
    cancel: Cancel,
    answer: Answer,
}

#[derive(Default)]
struct Pending {
    rescan: bool,
    changes: Changes,
}

struct Shared {
    root: PathBuf,
    index: RwLock<Option<FileIndex>>,
    /// Whether the first walk is done, readable without waiting for the index lock.
    ready: AtomicBool,
    pending: Mutex<Pending>,
    /// Wakes the index thread for `pending`.
    work: Condvar,
    asked: Mutex<Option<Asked>>,
    /// Wakes the query thread for `asked` or a finished first walk.
    queries: Condvar,
    closed: Cancel,
}

/// Quick open for one project: keeps its index on a thread of its own and answers queries on another, the latest
/// query first.
pub struct QuickOpen {
    shared: Arc<Shared>,
}

/// Folders one pending update may name before a full walk is cheaper.
const MAX_PENDING_DIRS: usize = 10_000;

impl QuickOpen {
    /// Starts indexing `root`; `on_indexed` runs on the index thread after every full walk.
    pub fn start(root: &Path, on_indexed: impl Fn(Indexed) + Send + 'static) -> io::Result<QuickOpen> {
        let shared = Arc::new(Shared::new(root)?);
        let indexer = shared.clone();
        std::thread::Builder::new().name("ide-index".into()).spawn(move || {
            ide_core::priority::set_qos(ide_core::priority::Qos::Utility);
            indexer.keep_index(&on_indexed);
        })?;
        let answerer = shared.clone();
        std::thread::Builder::new()
            .name("ide-quick-open".into())
            .spawn(move || {
                ide_core::priority::set_qos(ide_core::priority::Qos::UserInitiated);
                answerer.answer_queries();
            })?;
        Ok(QuickOpen { shared })
    }

    /// Passes a report of the watcher on to the index.
    pub fn changed(&self, event: &WatchEvent) {
        let mut pending = self.shared.pending();
        match event {
            WatchEvent::Changed(changes) if !changes.rules_changed => {
                pending.changes.dirs.extend(changes.dirs.iter().cloned());
                pending.changes.subtrees.extend(changes.subtrees.iter().cloned());
                pending.changes.git_changed |= changes.git_changed;
                if pending.changes.dirs.len() + pending.changes.subtrees.len() > MAX_PENDING_DIRS {
                    pending.rescan = true;
                }
            }
            _ => pending.rescan = true,
        }
        drop(pending);
        self.shared.work.notify_all();
    }

    /// Answers `query` with up to `limit` hits on the query thread, once the first walk is done. A query that a newer
    /// one replaces before it is answered gets no answer.
    pub fn query(&self, query: &str, limit: usize, answer: impl FnOnce(Vec<Hit>) + Send + 'static) {
        let mut asked = self.shared.asked.lock_ignoring_poison();
        if let Some(earlier) = asked.take() {
            earlier.cancel.cancel();
        }
        *asked = Some(Asked {
            query: query.to_string(),
            limit,
            cancel: Cancel::new(),
            answer: Box::new(answer),
        });
        drop(asked);
        self.shared.queries.notify_all();
    }
}

impl Drop for QuickOpen {
    fn drop(&mut self) {
        self.shared.closed.cancel();
        if let Some(asked) = self.shared.asked.lock_ignoring_poison().take() {
            asked.cancel.cancel();
        }
        self.shared.queries.notify_all();
        drop(self.shared.pending.lock_ignoring_poison());
        self.shared.work.notify_all();
    }
}

impl Shared {
    fn new(root: &Path) -> io::Result<Shared> {
        Ok(Shared {
            root: root.canonicalize()?,
            index: RwLock::new(None),
            ready: AtomicBool::new(false),
            pending: Mutex::new(Pending {
                rescan: true,
                changes: Changes::default(),
            }),
            work: Condvar::new(),
            asked: Mutex::new(None),
            queries: Condvar::new(),
            closed: Cancel::new(),
        })
    }

    /// The changes not yet applied; after a panic halfway through adding some, the index is walked again instead.
    fn pending(&self) -> MutexGuard<'_, Pending> {
        self.pending
            .lock_repairing("quick open changes", |pending| pending.rescan = true)
    }

    fn keep_index(&self, on_indexed: &dyn Fn(Indexed)) {
        while let Some(work) = self.next_work() {
            self.apply(work, on_indexed);
        }
    }

    fn apply(&self, work: Pending, on_indexed: &dyn Fn(Indexed)) {
        let plan = match self.index.read().ignoring_poison().as_ref() {
            Some(index) if !work.rescan => index.plan(&WatchEvent::Changed(work.changes), &self.closed),
            _ => Ok(Plan::Rebuild),
        };
        match plan {
            Ok(Plan::Rebuild) => self.rebuild(on_indexed),
            Ok(Plan::Edit(edit)) => {
                if let Some(index) = self.index.write().ignoring_poison().as_mut() {
                    index.commit(*edit);
                }
            }
            Err(error) => self.failed(&error),
        }
    }

    /// Reports why the project could not be walked, unless quick open is being dropped.
    fn failed(&self, error: &io::Error) {
        if !self.closed.is_cancelled() {
            ide_core::diag::report("indexing a project", format!("{}: {error}", self.root.display()));
        }
    }

    /// Waits for changes to apply; `None` once quick open is dropped.
    fn next_work(&self) -> Option<Pending> {
        let mut pending = self.pending();
        while !pending.rescan && pending.changes == Changes::default() && !self.closed.is_cancelled() {
            pending = self.work.wait(pending).ignoring_poison();
        }
        (!self.closed.is_cancelled()).then(|| std::mem::take(&mut *pending))
    }

    fn rebuild(&self, on_indexed: &dyn Fn(Indexed)) {
        let started = Instant::now();
        let index = match FileIndex::build(&self.root, &self.closed) {
            Ok(index) => index,
            Err(error) => {
                self.failed(&error);
                // Queries get what an earlier walk found or nothing, rather than wait for a walk that may never work.
                return self.answer_from_now_on();
            }
        };
        let indexed = Indexed {
            files: index.len(),
            took: started.elapsed(),
        };
        *self.index.write().ignoring_poison() = Some(index);
        self.answer_from_now_on();
        ide_core::lane::contained(|| on_indexed(indexed));
    }

    fn answer_from_now_on(&self) {
        self.ready.store(true, Ordering::Release);
        // Taking the lock first means the query thread is either before its check or waiting.
        drop(self.asked.lock_ignoring_poison());
        self.queries.notify_all();
    }

    fn answer_queries(&self) {
        loop {
            let mut asked = self.asked.lock_ignoring_poison();
            while (asked.is_none() || !self.ready.load(Ordering::Acquire)) && !self.closed.is_cancelled() {
                asked = self.queries.wait(asked).ignoring_poison();
            }
            if self.closed.is_cancelled() {
                return;
            }
            let Some(Asked {
                query,
                limit,
                cancel,
                answer,
            }) = asked.take()
            else {
                continue;
            };
            drop(asked);
            let hits = match self.index.read().ignoring_poison().as_ref() {
                Some(index) => index.query(&query, limit, &cancel),
                None => Vec::new(),
            };
            if !cancel.is_cancelled() {
                ide_core::lane::contained(|| answer(hits));
            }
        }
    }
}

#[cfg(test)]
mod tests;
