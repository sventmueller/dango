//! Ranking: how often and how lately a command ran, weighed up in the same folder, branch and after the same command.
//! The runs are kept by line, summed per context, so a key weighs the lines that start with what was typed and not
//! every run in the history.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::history::Run;

/// Where the user is typing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Context {
    /// The session's folder.
    pub folder: PathBuf,
    /// The folder's branch.
    pub branch: Option<String>,
    /// The command that ran before in this session.
    pub previous: Option<String>,
    /// How that command ended.
    pub exit_code: Option<i32>,
}

/// Half the weight of a run is gone after this many seconds.
const HALF_LIFE: f64 = 7.0 * 24.0 * 3600.0;

/// The runs of one line in one context.
#[derive(Debug)]
struct Group {
    folder: Arc<Path>,
    branch: Option<Arc<str>>,
    previous: Option<Arc<str>>,
    failed: bool,
    /// The runs' weights at the index's reference time, summed.
    weight: f64,
    runs: usize,
}

impl Group {
    fn holds(&self, run: &Run) -> bool {
        self.failed == failed(run)
            && self.folder == run.folder
            && self.branch == run.branch
            && self.previous == run.previous
    }

    /// The runs' weight in `context`.
    fn weight_in(&self, context: &Context) -> f64 {
        let mut weight = self.weight;
        if *self.folder == *context.folder {
            weight *= 3.0;
        }
        if self.branch.is_some() && self.branch.as_deref() == context.branch.as_deref() {
            weight *= 1.5;
        }
        if self.previous.is_some() && self.previous.as_deref() == context.previous.as_deref() {
            weight *= 2.0;
        }
        if self.failed {
            weight *= 0.3;
        }
        weight
    }
}

fn failed(run: &Run) -> bool {
    run.exit_code.is_some_and(|code| code != 0)
}

/// Runs by line, each weighing half as much every `HALF_LIFE` it lies back.
#[derive(Debug)]
pub(crate) struct Index {
    /// When a run weighs 1: every run loses the same share of its weight as time goes on, so the weights are kept as
    /// they are at this time, which leaves their order as it is at any other.
    reference: u64,
    lines: BTreeMap<Arc<str>, Vec<Group>>,
}

impl Index {
    pub(crate) fn new(reference: u64) -> Index {
        Index {
            reference,
            lines: BTreeMap::new(),
        }
    }

    fn weight_of(&self, run: &Run) -> f64 {
        let lies_back = self.reference as f64 - run.started as f64;
        0.5f64.powf(lies_back / HALF_LIFE)
    }

    pub(crate) fn add(&mut self, run: &Run) {
        let weight = self.weight_of(run);
        let groups = self.lines.entry(Arc::clone(&run.line)).or_default();
        match groups.iter_mut().find(|group| group.holds(run)) {
            Some(group) => {
                group.weight += weight;
                group.runs += 1;
            }
            None => groups.push(Group {
                folder: Arc::clone(&run.folder),
                branch: run.branch.clone(),
                previous: run.previous.clone(),
                failed: failed(run),
                weight,
                runs: 1,
            }),
        }
    }

    /// Takes out a run `add` put in.
    pub(crate) fn remove(&mut self, run: &Run) {
        let weight = self.weight_of(run);
        let Some(groups) = self.lines.get_mut(&*run.line) else {
            return;
        };
        if let Some(at) = groups.iter().position(|group| group.holds(run)) {
            let group = &mut groups[at];
            group.runs -= 1;
            group.weight -= weight;
            if group.runs == 0 {
                groups.swap_remove(at);
            }
        }
        if groups.is_empty() {
            self.lines.remove(&*run.line);
        }
    }

    /// The lines starting with `prefix`, other than `prefix` itself.
    fn starting<'i>(&'i self, prefix: &'i str) -> impl Iterator<Item = (&'i Arc<str>, &'i Vec<Group>)> {
        self.lines
            .range::<str, _>((std::ops::Bound::Included(prefix), std::ops::Bound::Unbounded))
            .take_while(move |(line, _)| line.starts_with(prefix))
            .filter(move |(line, _)| &***line != prefix)
    }

    /// The line starting with `prefix`, other than `prefix` itself, with the highest score in `context`.
    pub(crate) fn best_starting(&self, prefix: &str, context: &Context) -> Option<String> {
        best(self.starting(prefix), context)
    }

    /// The line other than `except` with the highest score in `context`.
    pub(crate) fn best_except(&self, except: &str, context: &Context) -> Option<String> {
        best(self.lines.iter().filter(|(line, _)| &***line != except), context)
    }

    /// Every line starting with `prefix` with its score in `context`, for tests.
    #[cfg(test)]
    pub(crate) fn scores_starting(&self, prefix: &str, context: &Context) -> Vec<(String, f64)> {
        scored(self.starting(prefix), context)
            .map(|(line, score)| (line.to_string(), score))
            .collect()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

/// Each of `lines` with what its runs weigh in `context`.
fn scored<'i>(
    lines: impl Iterator<Item = (&'i Arc<str>, &'i Vec<Group>)>,
    context: &Context,
) -> impl Iterator<Item = (&'i Arc<str>, f64)> {
    lines.map(|(line, groups)| (line, groups.iter().map(|group| group.weight_in(context)).sum::<f64>()))
}

/// The line among `lines` whose runs weigh most in `context`, the shorter of two that weigh the same.
fn best<'i>(lines: impl Iterator<Item = (&'i Arc<str>, &'i Vec<Group>)>, context: &Context) -> Option<String> {
    scored(lines, context)
        .max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.len().cmp(&a.0.len())))
        .map(|(line, _)| line.to_string())
}
