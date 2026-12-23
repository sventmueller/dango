//! Changes from this Mac and on the server, rounds and closed connections in generated orders, with the answers of
//! chosen jobs lost before or after they ran and another's change at that very moment (E526, E528). A change that
//! counts as done is there, nothing goes without an error, and the copy ends as the server.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_core::testing::{Deterministic, Scratch};
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};

use super::write::{WriteError, checksum};
use crate::copy::prepare;
use crate::scripts::quote;
use crate::testing::{Local, Losses, Lost};
use crate::{Mirror, Trigger};

/// Few names, some of them files in one order and folders in another, so that changes meet.
const NAMES: [&str; 6] = ["a", "b", "d/a", "d/b", "d", "e"];
/// A file nobody changes, as a server without any file holds a round back.
const KEPT: &str = "kept";

type Tree = BTreeMap<String, String>;

/// A lost answer, and which of the change's paths another writes at that moment, if any.
#[derive(Debug, Clone, Copy)]
struct Loss {
    lost: Lost,
    other: Option<usize>,
}

#[derive(Debug, Clone, Copy)]
enum Change {
    Write(&'static str),
    Create(&'static str),
    Folder(&'static str),
    Rename(&'static str, &'static str),
    Delete(&'static str),
}

impl Change {
    fn paths(self) -> Vec<&'static str> {
        match self {
            Change::Write(path) | Change::Create(path) | Change::Folder(path) | Change::Delete(path) => vec![path],
            Change::Rename(from, to) => vec![from, to],
        }
    }
}

#[derive(Debug, Clone)]
enum Step {
    /// A change from this Mac, with what happens to its jobs in turn.
    Here(Change, Vec<Option<Loss>>),
    /// The same kinds of change by someone else on the server.
    There(Change),
    /// The rounds that wait run, with what happens to their jobs in turn.
    Round(Vec<Option<Loss>>),
    Close,
    Open,
}

fn name() -> impl Strategy<Value = &'static str> {
    prop::sample::select(NAMES.to_vec())
}

fn change() -> impl Strategy<Value = Change> {
    prop_oneof![
        3 => name().prop_map(Change::Write),
        3 => name().prop_map(Change::Create),
        1 => name().prop_map(Change::Folder),
        3 => (name(), name()).prop_filter_map("a new name", |(from, to)| (from != to).then_some(Change::Rename(from, to))),
        2 => name().prop_map(Change::Delete),
    ]
}

fn losses() -> impl Strategy<Value = Vec<Option<Loss>>> {
    let lost = prop_oneof![Just(Lost::Before), Just(Lost::After)];
    let loss = (lost, prop::option::of(0..2usize)).prop_map(|(lost, other)| Loss { lost, other });
    prop::collection::vec(prop::option::weighted(0.4, loss), 0..5)
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        8 => (change(), losses()).prop_map(|(change, losses)| Step::Here(change, losses)),
        3 => change().prop_map(Step::There),
        3 => losses().prop_map(Step::Round),
        1 => Just(Step::Close),
        1 => Just(Step::Open),
    ]
}

fn config() -> Config {
    Config {
        cases: 16,
        rng_seed: RngSeed::Fixed(0x3141_e526),
        ..Config::default()
    }
}

/// The files below `root` with what they hold.
fn tree(root: &Path) -> Tree {
    fn walk(root: &Path, dir: &Path, found: &mut Tree) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, found);
            } else {
                let rel = path.strip_prefix(root).unwrap().to_string_lossy().into_owned();
                found.insert(rel, std::fs::read_to_string(&path).unwrap());
            }
        }
    }
    let mut found = Tree::new();
    walk(root, root, &mut found);
    found
}

/// Whether `path` is one of `folders` or lies in one.
fn within(path: &str, folders: &[&str]) -> bool {
    folders.iter().any(|folder| super::write::below(path, folder))
}

/// What `tree` holds as `path`, or below it by the rest of the name.
fn part(tree: &Tree, path: &str) -> Tree {
    tree.iter()
        .filter(|(name, _)| super::write::below(name, path))
        .map(|(name, text)| (name[path.len()..].to_string(), text.clone()))
        .collect()
}

/// What another wrote while a change of this Mac lost an answer.
#[derive(Debug)]
struct Written {
    /// The job of the change it came with, from 0.
    job: usize,
    path: &'static str,
    text: String,
}

struct Bench {
    dir: Scratch,
    server: PathBuf,
    root: PathBuf,
    losses: Losses,
    mirror: Mirror,
    cx: Deterministic,
    /// How many texts were written so far, so that no two are alike.
    texts: usize,
}

impl Bench {
    fn new() -> Bench {
        let dir = ide_core::testing::scratch("mirror-orders");
        let server = dir.join("server");
        std::fs::create_dir_all(server.join("d")).unwrap();
        for path in [KEPT, "a", "d/a"] {
            std::fs::write(server.join(path), format!("{path} at first\n")).unwrap();
        }
        let root = dir.join("workspace").join("copy");
        prepare(&root).unwrap();
        let local = Arc::new(Local::new(&server));
        let losses = Losses::install(&local, &dir.join("losses"));
        let cx = Deterministic::new(1);
        let folder = server.to_string_lossy().into_owned();
        let mirror = Mirror::scheduled(root.clone(), folder, local, &cx, |_| {});
        let bench = Bench {
            dir,
            server,
            root,
            losses,
            mirror,
            cx,
            texts: 0,
        };
        bench.mirror.sync(Trigger::Connected);
        bench.cx.settle();
        bench
    }

    fn text(&mut self) -> String {
        self.texts += 1;
        format!("text {}\n", self.texts)
    }

    /// Plans `losses` for the next jobs, where another writes one of `paths` each time; what they would write.
    fn plan(&mut self, losses: &[Option<Loss>], paths: &[&'static str]) -> Vec<Written> {
        let mut planned = Vec::new();
        let mut plan = Vec::new();
        for (job, loss) in losses.iter().enumerate() {
            let Some(loss) = loss else {
                plan.push(None);
                continue;
            };
            let path = loss.other.and_then(|n| paths.get(n % paths.len().max(1)));
            let script = path.map_or_else(String::new, |path| {
                let text = self.text();
                let file = self.server.join(path);
                let script = format!(
                    "mkdir -p {folder} 2>/dev/null\nif ! [ -d {file} ]&&{{ printf %s {text} >{file}; }} 2>/dev/null;then echo {job} >>{done};fi",
                    folder = quote(&file.parent().unwrap().to_string_lossy()),
                    file = quote(&file.to_string_lossy()),
                    text = quote(&text),
                    done = quote(&self.done().to_string_lossy()),
                );
                planned.push(Written { job, path, text });
                script
            });
            plan.push(Some((loss.lost, script)));
        }
        let _ = std::fs::remove_file(self.done());
        self.losses.plan(&plan);
        planned
    }

    fn done(&self) -> PathBuf {
        self.dir.join("done")
    }

    /// Those of `planned` that another did write.
    fn written(&self, planned: Vec<Written>) -> Vec<Written> {
        let done = std::fs::read_to_string(self.done()).unwrap_or_default();
        let jobs: Vec<usize> = done.lines().map(|line| line.parse().unwrap()).collect();
        planned
            .into_iter()
            .filter(|written| jobs.contains(&written.job))
            .collect()
    }

    fn change_here(&mut self, change: Change, losses: &[Option<Loss>]) {
        let before = tree(&self.server);
        let text = self.text();
        // A new connection looks at the server first, which is no job of the change; a closed one refuses both.
        let _ = self.mirror.inner.ready();
        let planned = self.plan(losses, &change.paths());
        let copy = |path: &str| self.root.join(path);
        let result = match change {
            Change::Write(path) => {
                let read = std::fs::read(copy(path)).ok().map(|bytes| checksum(&bytes));
                let written = self.mirror.write(&copy(path), text.as_bytes(), read.as_deref());
                written.map_err(|error| match error {
                    WriteError::Changed => io::Error::other("changed there"),
                    WriteError::Io(error) => error,
                })
            }
            Change::Create(path) => self.mirror.create(&copy(path), Some(text.as_bytes())),
            Change::Folder(path) => self.mirror.create(&copy(path), None),
            Change::Rename(from, to) => self.mirror.rename(&copy(from), &copy(to)),
            Change::Delete(path) => self.mirror.delete(&copy(path)),
        };
        let written = self.written(planned);
        self.losses.plan(&[]);
        let after = tree(&self.server);
        self.check(change, &text, &result, &before, &after, &written, losses);
    }

    /// What holds after `change` ended with `result`, whatever happened to its answers.
    #[expect(clippy::too_many_arguments, reason = "all that one change left behind")]
    fn check(
        &self,
        change: Change,
        text: &str,
        result: &io::Result<()>,
        before: &Tree,
        after: &Tree,
        written: &[Written],
        losses: &[Option<Loss>],
    ) {
        let what = format!("{change:?} {result:?}, another wrote {written:?}\nbefore {before:?}\nafter {after:?}");
        let untouched = |tree: &Tree| -> Tree {
            let others = tree.iter().filter(|(path, _)| !within(path, &change.paths()));
            others.map(|(path, text)| (path.clone(), text.clone())).collect()
        };
        assert_eq!(untouched(before), untouched(after), "a file beside it changed: {what}");
        // Before a delete or rename looked at what it is for, another's write is just what it finds.
        let looked = 1 + usize::from(losses.first().is_some_and(Option::is_some));
        let acts_at_once = !matches!(change, Change::Delete(_) | Change::Rename(..));
        let late: Vec<&Written> = written
            .iter()
            .filter(|other| acts_at_once || other.job >= looked)
            .collect();
        for path in change.paths() {
            if let Some(last) = late.iter().rfind(|other| other.path == path) {
                assert_eq!(after.get(path), Some(&last.text), "another's bytes went: {what}");
            }
        }
        if result.is_err() {
            if let Change::Rename(from, to) = change
                && written.is_empty()
            {
                let whole = part(before, from);
                assert!(
                    part(after, from) == whole || part(after, to) == whole,
                    "a failed rename lost files: {what}"
                );
            }
            return;
        }
        match change {
            Change::Write(path) | Change::Create(path) => {
                assert_eq!(after.get(path).map(String::as_str), Some(text), "not there: {what}");
            }
            Change::Folder(path) => assert!(self.server.join(path).is_dir(), "no folder: {what}"),
            Change::Delete(path) => assert!(!self.server.join(path).exists(), "still there: {what}"),
            Change::Rename(from, to) => {
                let found = written.iter().rfind(|other| other.path == from && other.job < looked);
                let moved = found.map_or_else(
                    || part(before, from),
                    |other| Tree::from([(String::new(), other.text.clone())]),
                );
                assert_eq!(part(after, to), moved, "not moved: {what}");
            }
        }
    }

    fn change_there(&mut self, change: Change) {
        let text = self.text();
        let there = |path: &str| self.server.join(path);
        // One that cannot be, such as a file in a file, leaves the server as it is.
        let _ = match change {
            Change::Write(path) | Change::Create(path) => {
                let made = there(path).parent().map_or(Ok(()), std::fs::create_dir_all);
                made.and_then(|()| std::fs::write(there(path), text))
            }
            Change::Folder(path) => std::fs::create_dir_all(there(path)),
            Change::Rename(from, to) => std::fs::rename(there(from), there(to)),
            Change::Delete(path) if there(path).is_dir() => std::fs::remove_dir_all(there(path)),
            Change::Delete(path) => std::fs::remove_file(there(path)),
        };
    }

    fn step(&mut self, step: &Step) {
        match step {
            Step::Here(change, losses) => self.change_here(*change, losses),
            Step::There(change) => {
                self.change_there(*change);
                self.mirror.sync(Trigger::CommandEnd);
            }
            Step::Round(losses) => {
                self.plan(losses, &[]);
                self.cx.settle();
                self.losses.plan(&[]);
            }
            Step::Close => self.mirror.close(),
            Step::Open => self.mirror.sync(Trigger::Connected),
        }
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.mirror.close();
        let _ = crate::copy::remove(self.root.parent().unwrap());
    }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn no_order_of_changes_and_lost_answers_loses_bytes_or_leaves_the_copy_behind(
        steps in prop::collection::vec(step(), 1..9)
    ) {
        let mut bench = Bench::new();
        for step in &steps {
            bench.step(step);
        }
        bench.mirror.sync(Trigger::Connected);
        bench.cx.settle();
        prop_assert_eq!(tree(&bench.root), tree(&bench.server));
        prop_assert_eq!(bench.mirror.len(), tree(&bench.server).len());
    }
}
