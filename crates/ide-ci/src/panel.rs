//! What the app's CI panel holds and decides without a window (E98): the phase it shows, the runs, merge requests and
//! issues it read, when it reads again, and which rows lie below which.

use std::collections::HashMap;
use std::time::Duration;

use crate::{Client, Error, Forge, Item, Job, Run, Source, Workflow};

/// The first wait before reading a running run again; it doubles up to `MAX_WAIT`.
pub const FIRST_WAIT: Duration = Duration::from_secs(5);
const MAX_WAIT: Duration = Duration::from_secs(60);
/// How many reads look for the run of a commit just pushed before giving up: with the doubling wait some three minutes,
/// as a service may take a while to start the run and a push without CI never gets one.
const PUSHED_READS: u32 = 7;
/// The longest wait for a spent rate limit before trying again.
const MAX_LIMIT_WAIT: Duration = Duration::from_secs(15 * 60);

/// What the panel can show.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    /// Reading for the first time.
    Loading,
    /// The folder is not trusted, so nothing is read.
    Untrusted,
    /// Git is not installed.
    NoGit,
    /// The folder is not in a Git repository.
    NoRepository,
    /// The repository has no commit yet.
    NoCommit,
    /// The repository has no remote.
    NoRemote,
    /// The remote's host, which does not say which service it is.
    Unknown(String),
    /// The service wants a token, or refused the one it got.
    SignIn {
        forge: Forge,
        /// Whether it refused a token.
        refused: bool,
    },
    /// The runs are read.
    Ready,
    /// Reading failed, with why.
    Failed(String),
}

/// What the list shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    #[default]
    /// The runs of HEAD.
    Runs,
    /// Open merge requests, pull requests on GitHub.
    Changes,
    /// Open issues.
    Issues,
}

impl Tab {
    /// Every tab, in the order the panel shows them.
    pub const ALL: [Tab; 3] = [Tab::Runs, Tab::Changes, Tab::Issues];
}

/// Names a row across reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    Run(u64),
    /// A run's stage by its place among the run's stages.
    Stage(u64, u32),
    Job(u64, u64),
    Step(u64, u64, u32),
    /// An open merge request or issue of the list's tab, by its number.
    Item(u64),
}

/// The panel's state.
#[derive(Debug)]
pub struct State {
    pub phase: Phase,
    /// The service of the remote, once known.
    pub forge: Option<Forge>,
    /// The client that read the runs.
    pub client: Option<Client>,
    /// The commit the runs belong to.
    pub head: Head,
    /// Where the token came from.
    pub source: Option<Source>,
    /// The account the token belongs to.
    pub account: Option<String>,
    /// The runs of HEAD.
    pub runs: Vec<RunRow>,
    /// The tab the list shows.
    pub tab: Tab,
    /// The open merge requests or issues, when the list shows them.
    pub items: Vec<Item>,
    /// Why they could not be read.
    pub items_problem: Option<String>,
    /// The GitHub workflows of the checkout that may be started by hand.
    pub workflows: Vec<Workflow>,
    /// A problem shown above the list.
    pub problem: Option<String>,
    /// The problem came from reading, so the next good read clears it.
    problem_from_read: bool,
    /// A re-run, start or cancel is on its way.
    pub busy: bool,
    /// The rows the open context menu is for.
    pub menu_keys: Vec<Key>,
    /// The rows the user opened or closed.
    pub chosen: HashMap<Key, bool>,
    /// Which planned read is the current one; an older one does nothing.
    planned: u64,
    wait: Duration,
    head_check: bool,
    /// Reads left to look for the run of a HEAD just pushed, which the service starts only after a while.
    pushed_reads: u32,
    /// The rows below each row and the stages' names and states, as `runs`, `items` and `tab` have them now.
    tree: Tree,
    /// Counts the changes of what the list shows.
    revision: u64,
}

/// The rows below each row, worked out once per change rather than on every question of the list.
#[derive(Debug, Default)]
struct Tree {
    children: HashMap<Option<Key>, Vec<Key>>,
    stages: HashMap<(u64, u32), (String, crate::State)>,
}

/// A run with its jobs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRow {
    pub run: Run,
    /// Its jobs, if they were read.
    pub jobs: Vec<Job>,
    /// Why its jobs could not be read.
    pub problem: Option<String>,
}

/// The commit the runs belong to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Head {
    pub sha: String,
    /// The branch checked out, if any.
    pub branch: Option<String>,
    /// The commit its upstream branch points at, which a push moves without moving HEAD.
    pub upstream: Option<String>,
}

/// What a read found.
#[derive(Debug)]
pub enum Loaded {
    /// Git is not installed.
    NoGit,
    /// The folder is not in a Git repository.
    NoRepository,
    /// The repository has no commit yet.
    NoCommit,
    /// The repository has no remote.
    NoRemote,
    /// The remote's host does not say which service it is.
    Unknown(String),
    /// The service wants a token, or refused the one it got.
    SignIn {
        forge: Forge,
        /// Whether it refused a token.
        refused: bool,
    },
    /// Reading failed, on the service if it was found.
    Failed(Error, Option<Forge>),
    /// The runs were read.
    Ready(Box<Snapshot>),
}

/// The runs of HEAD on its service.
#[derive(Debug)]
pub struct Snapshot {
    /// The commit the runs belong to.
    pub head: Head,
    /// The client that read them.
    pub client: Client,
    /// Where the token came from.
    pub source: Option<Source>,
    /// The account the token belongs to.
    pub account: Option<String>,
    pub runs: Vec<RunRow>,
    /// The tab the open merge requests or issues were read for.
    pub tab: Tab,
    /// The open merge requests or issues.
    pub items: Vec<Item>,
    /// Why they could not be read.
    pub items_problem: Option<String>,
    /// The GitHub workflows that may be started by hand.
    pub workflows: Vec<Workflow>,
}

impl Loaded {
    /// A missing or refused token asks to sign in; a repository that is not found without a token may be private.
    pub fn refused(error: Error, forge: Forge, had_token: bool) -> Loaded {
        match error {
            Error::Unauthorized { .. } => Loaded::SignIn {
                forge,
                refused: had_token,
            },
            Error::NotFound { .. } if !had_token => Loaded::SignIn { forge, refused: false },
            other => Loaded::Failed(other, Some(forge)),
        }
    }
}

/// What a read the user or a timer asked for leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refresh {
    /// The folder is not trusted: show that, read nothing.
    Untrusted,
    /// Read the service for `tab`, with the account found last time.
    Read {
        /// The account found last time: host, token source and name.
        known: Option<(String, Source, String)>,
        tab: Tab,
    },
}

impl Default for State {
    fn default() -> Self {
        State {
            phase: Phase::default(),
            forge: None,
            client: None,
            head: Head::default(),
            source: None,
            account: None,
            runs: Vec::new(),
            tab: Tab::default(),
            items: Vec::new(),
            items_problem: None,
            workflows: Vec::new(),
            problem: None,
            problem_from_read: false,
            busy: false,
            menu_keys: Vec::new(),
            chosen: HashMap::new(),
            planned: 0,
            wait: FIRST_WAIT,
            head_check: false,
            pushed_reads: 0,
            tree: Tree::default(),
            revision: 0,
        }
    }
}

impl State {
    /// A panel that has read nothing yet.
    pub fn new() -> State {
        State::default()
    }

    /// A read is asked for, which a planned one then need not do any more; `fresh` starts the wait for running runs over.
    pub fn refresh(&mut self, trusted: bool, fresh: bool) -> Refresh {
        self.planned += 1;
        if fresh {
            self.wait = FIRST_WAIT;
        }
        if !trusted {
            self.phase = Phase::Untrusted;
            self.client = None;
            if !self.runs.is_empty() {
                self.runs.clear();
                self.rows_changed();
            }
            return Refresh::Untrusted;
        }
        Refresh::Read {
            known: self.known(),
            tab: self.tab,
        }
    }

    /// The account name found last time with its host and token source, so a read need not ask again.
    fn known(&self) -> Option<(String, Source, String)> {
        Some((
            self.forge.as_ref()?.host.clone(),
            self.source.clone()?,
            self.account.clone()?,
        ))
    }

    /// Takes what a read found, with `problem` wording a failure for the user; when to read again, if at all.
    pub fn apply(&mut self, loaded: Loaded, problem: impl Fn(&Error) -> String) -> Option<Duration> {
        match loaded {
            Loaded::NoGit => self.keep(Phase::NoGit, None),
            Loaded::NoRepository => self.keep(Phase::NoRepository, None),
            Loaded::NoCommit => self.keep(Phase::NoCommit, None),
            Loaded::NoRemote => self.keep(Phase::NoRemote, None),
            Loaded::Unknown(host) => self.keep(Phase::Unknown(host), None),
            Loaded::SignIn { forge, refused } => {
                let phase = Phase::SignIn {
                    forge: forge.clone(),
                    refused,
                };
                self.keep(phase, Some(forge));
            }
            Loaded::Failed(error, forge) => {
                let message = problem(&error);
                let passes = matches!(
                    error,
                    Error::Network(_) | Error::Git(_) | Error::Http { status: 500.., .. }
                );
                let limited = match error {
                    Error::RateLimited { until } => Some(until),
                    _ => None,
                };
                if self.phase == Phase::Ready {
                    self.problem = Some(message);
                    self.problem_from_read = true;
                } else {
                    self.keep(Phase::Failed(message), forge);
                }
                if passes {
                    return (self.active() || self.awaited()).then(|| self.longer_wait());
                }
                return limited.map(|until| {
                    let seconds = until.map_or(60, |u| (u - crate::now()).max(5));
                    Duration::from_secs(u64::try_from(seconds).unwrap_or(60)).min(MAX_LIMIT_WAIT)
                });
            }
            Loaded::Ready(snapshot) => {
                if std::mem::take(&mut self.problem_from_read) {
                    self.problem = None;
                }
                self.phase = Phase::Ready;
                let forge = snapshot.client.forge().clone();
                let mut changed = self.forge.as_ref().map(|f| f.kind) != Some(forge.kind) || self.runs != snapshot.runs;
                self.forge = Some(forge);
                self.client = Some(snapshot.client);
                self.head = snapshot.head;
                self.source = snapshot.source;
                self.account = snapshot.account;
                self.runs = snapshot.runs;
                if snapshot.tab == self.tab {
                    changed |= self.items != snapshot.items || self.items_problem != snapshot.items_problem;
                    self.items = snapshot.items;
                    self.items_problem = snapshot.items_problem;
                }
                self.workflows = snapshot.workflows;
                if changed {
                    self.rows_changed();
                }
                return self.next_wait();
            }
        }
        None
    }

    /// Shows `phase` with nothing read.
    fn keep(&mut self, phase: Phase, forge: Option<Forge>) {
        let changed = !self.runs.is_empty()
            || !self.items.is_empty()
            || self.items_problem.is_some()
            || self.forge.as_ref().map(|f| f.kind) != forge.as_ref().map(|f| f.kind);
        self.phase = phase;
        self.forge = forge;
        self.client = None;
        self.runs.clear();
        self.items.clear();
        self.items_problem = None;
        if changed {
            self.rows_changed();
        }
    }

    /// How long until the runs are read again: never while none runs and no run of a HEAD just pushed is awaited, else
    /// a wait that doubles each time.
    fn next_wait(&mut self) -> Option<Duration> {
        let (active, awaited) = (self.active(), self.awaited());
        if active || !awaited {
            self.pushed_reads = 0;
        } else {
            self.pushed_reads -= 1;
        }
        if !active && !awaited {
            self.wait = FIRST_WAIT;
            return None;
        }
        Some(self.longer_wait())
    }

    /// Whether a run or one of its jobs runs.
    fn active(&self) -> bool {
        self.runs
            .iter()
            .any(|r| r.run.state.is_active() || r.jobs.iter().any(|j| j.state.is_active()))
    }

    /// Whether the run of a HEAD just pushed is still to come.
    fn awaited(&self) -> bool {
        self.pushed_reads > 0 && !self.runs.iter().any(|r| r.run.sha == self.head.sha)
    }

    /// The wait before the next read; the one after it is twice as long.
    fn longer_wait(&mut self) -> Duration {
        let wait = self.wait;
        self.wait = (wait * 2).min(MAX_WAIT);
        wait
    }

    /// Plans a read; its number, which an earlier plan does not have.
    pub fn plan(&mut self) -> u64 {
        self.planned += 1;
        self.planned
    }

    /// Whether the read planned as `planned` is still the current one.
    pub fn is_planned(&self, planned: u64) -> bool {
        self.planned == planned
    }

    /// Notes that something in the folder changed; whether HEAD needs reading, which it does not while a read of it
    /// is planned or the folder is not trusted.
    pub fn changed(&mut self) -> bool {
        if self.head_check || self.phase == Phase::Untrusted {
            return false;
        }
        self.head_check = true;
        true
    }

    /// Notes what HEAD is now, if it could be read; whether the runs need reading again.
    pub fn head_read(&mut self, head: Option<Head>) -> bool {
        self.head_check = false;
        if let Some(h) = &head
            && h.upstream != self.head.upstream
            && h.upstream.as_ref() == Some(&h.sha)
        {
            self.pushed_reads = PUSHED_READS;
        }
        head.is_some_and(|h| h != self.head) || self.phase != Phase::Ready
    }

    /// HEAD could not be read.
    pub fn head_check_failed(&mut self) {
        self.head_check = false;
    }

    /// Shows `problem`, one the user caused rather than a read.
    pub fn set_problem(&mut self, problem: Option<String>) {
        self.problem = problem;
        self.problem_from_read = false;
    }

    /// Lists `tab`; whether it was another one, so the panel reads what it lists.
    pub fn choose_tab(&mut self, tab: Tab) -> bool {
        if self.tab == tab {
            return false;
        }
        self.tab = tab;
        self.items.clear();
        self.items_problem = None;
        self.rows_changed();
        true
    }

    /// Counts the changes of the rows the list shows, so an unchanged read need not reload it.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The rows below `parent`: runs at the top, then GitLab's stages, then jobs, then steps; or the open merge
    /// requests or issues.
    pub fn children(&self, parent: Option<Key>) -> &[Key] {
        self.tree.children.get(&parent).map_or(&[], Vec::as_slice)
    }

    /// The name and state of the run's stage `index`.
    pub fn stage(&self, run: u64, index: u32) -> Option<(&str, crate::State)> {
        self.tree
            .stages
            .get(&(run, index))
            .map(|(name, state)| (name.as_str(), *state))
    }

    fn rows_changed(&mut self) {
        self.revision += 1;
        self.tree = self.build_tree();
    }

    fn build_tree(&self) -> Tree {
        let mut tree = Tree::default();
        if self.tab != Tab::Runs {
            let items = self.items.iter().map(|i| Key::Item(i.number)).collect();
            tree.children.insert(None, items);
            return tree;
        }
        tree.children
            .insert(None, self.runs.iter().map(|r| Key::Run(r.run.id)).collect());
        for row in &self.runs {
            let run = row.run.id;
            let stages = crate::stages(&row.jobs);
            let below = if stages.is_empty() {
                row.jobs.iter().map(|j| Key::Job(run, j.id)).collect()
            } else {
                let mut below = Vec::with_capacity(stages.len());
                for (index, stage) in (0u32..).zip(&stages) {
                    let key = Key::Stage(run, index);
                    let jobs = stage.jobs.iter().map(|j| Key::Job(run, j.id)).collect();
                    tree.children.insert(Some(key), jobs);
                    tree.stages
                        .insert((run, index), (stage.name.to_string(), stage.state()));
                    below.push(key);
                }
                below
            };
            tree.children.insert(Some(Key::Run(run)), below);
            for job in &row.jobs {
                let steps = job.steps.iter().map(|s| Key::Step(run, job.id, s.number)).collect();
                tree.children.insert(Some(Key::Job(run, job.id)), steps);
            }
        }
        tree
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_is_of_the_tab_that_shows_when_it_starts() {
        let mut state = State::new();
        for tab in [Tab::Runs, Tab::Issues] {
            state.choose_tab(tab);
            assert_eq!(state.refresh(true, true), Refresh::Read { known: None, tab });
        }
    }

    #[test]
    fn an_untrusted_folder_reads_nothing_and_checks_no_head() {
        let mut state = State::default();
        assert_eq!(state.refresh(false, false), Refresh::Untrusted);
        assert_eq!(state.phase, Phase::Untrusted);
        assert!(!state.changed());
    }

    #[test]
    fn only_the_last_plan_reads() {
        let mut state = State::default();
        let first = state.plan();
        let second = state.plan();
        assert!(!state.is_planned(first));
        assert!(state.is_planned(second));
        state.refresh(false, false);
        assert!(!state.is_planned(second));
    }

    #[test]
    fn head_is_read_once_until_it_was() {
        let mut state = State::default();
        assert!(state.changed());
        assert!(!state.changed());
        assert!(state.head_read(None));
        state.phase = Phase::Ready;
        assert!(state.changed());
        assert!(!state.head_read(Some(Head::default())));
        assert!(state.changed());
        let moved = Head {
            sha: "abc".into(),
            branch: None,
            upstream: None,
        };
        assert!(state.head_read(Some(moved)));
    }

    #[test]
    fn a_push_is_followed_until_its_run_shows_or_the_reads_run_out() {
        let mut state = State {
            phase: Phase::Ready,
            ..State::default()
        };
        let pushed = Head {
            sha: "b".into(),
            branch: Some("main".into()),
            upstream: Some("b".into()),
        };
        assert!(state.head_read(Some(pushed.clone())));
        state.head = pushed;
        let waits: Vec<Option<Duration>> = (0..=PUSHED_READS).map(|_| state.next_wait()).collect();
        assert_eq!(waits[0], Some(FIRST_WAIT));
        assert!(waits[..PUSHED_READS as usize].iter().all(Option::is_some));
        assert_eq!(waits[PUSHED_READS as usize], None, "a push without CI is let go");
        assert!(
            !state.head_read(Some(state.head.clone())),
            "nothing moved, nothing awaited"
        );
        assert_eq!(state.next_wait(), None);
    }

    #[test]
    fn a_failed_read_after_a_good_one_keeps_the_runs_and_a_good_read_clears_its_problem() {
        let mut state = State::default();
        assert_eq!(state.apply(Loaded::NoRemote, |e| e.to_string()), None);
        assert_eq!(state.phase, Phase::NoRemote);
        state.phase = Phase::Ready;
        let wait = state.apply(Loaded::Failed(crate::Error::RateLimited { until: None }, None), |e| {
            e.to_string()
        });
        assert_eq!(wait, Some(Duration::from_secs(60)));
        assert_eq!(state.phase, Phase::Ready);
        assert!(state.problem.is_some());
        state.set_problem(Some("mine".into()));
        state.apply(Loaded::Failed(crate::Error::Decode("x".into()), None), |e| {
            e.to_string()
        });
        assert_ne!(state.problem.as_deref(), Some("mine"));
    }

    #[test]
    fn a_lost_connection_does_not_end_the_reading_of_a_running_run() {
        let run = Run {
            id: 7,
            name: "CI".into(),
            state: crate::State::Running,
            url: String::new(),
            branch: None,
            sha: String::new(),
            event: None,
            number: 7,
            created: None,
            updated: None,
        };
        let mut state = State {
            phase: Phase::Ready,
            runs: vec![RunRow {
                run,
                jobs: Vec::new(),
                problem: None,
            }],
            ..State::default()
        };
        let mut fail = |error: Error| state.apply(Loaded::Failed(error, None), |e| e.to_string());
        assert_eq!(fail(Error::Network("timed out".into())), Some(FIRST_WAIT));
        assert_eq!(fail(Error::Git("busy".into())), Some(FIRST_WAIT * 2));
        let http = |status| Error::Http {
            status,
            message: String::new(),
        };
        assert_eq!(fail(http(502)), Some(FIRST_WAIT * 4));
        assert_eq!(fail(http(422)), None, "it would fail again");
        state.runs[0].run.state = crate::State::Success;
        let ended = state.apply(Loaded::Failed(http(502), None), |e| e.to_string());
        assert_eq!(ended, None, "nothing runs");
    }

    #[test]
    fn a_refused_or_missing_token_asks_to_sign_in_and_other_failures_stay_failures() {
        let forge = crate::candidates("https://github.com/o/r.git", &[]).remove(0);
        let unauthorized = || Error::Unauthorized {
            host: "github.com".into(),
        };
        let not_found = || Error::NotFound { what: "r".into() };
        let asks = |loaded: Loaded| match loaded {
            Loaded::SignIn { refused, .. } => Some(refused),
            _ => None,
        };
        assert_eq!(asks(Loaded::refused(unauthorized(), forge.clone(), true)), Some(true));
        assert_eq!(asks(Loaded::refused(unauthorized(), forge.clone(), false)), Some(false));
        assert_eq!(asks(Loaded::refused(not_found(), forge.clone(), false)), Some(false));
        assert!(matches!(
            Loaded::refused(not_found(), forge.clone(), true),
            Loaded::Failed(Error::NotFound { .. }, Some(_))
        ));
        assert!(matches!(
            Loaded::refused(Error::Decode("x".into()), forge, false),
            Loaded::Failed(Error::Decode(_), Some(_))
        ));
    }

    #[test]
    fn another_tab_empties_the_list_until_it_is_read() {
        let mut state = State::default();
        assert!(!state.choose_tab(Tab::Runs));
        state.items_problem = Some("x".into());
        assert!(state.choose_tab(Tab::Issues));
        assert!(state.items_problem.is_none());
        assert!(state.children(None).is_empty());
        assert!(state.children(Some(Key::Run(1))).is_empty());
    }
    #[test]
    fn the_tree_lists_stages_jobs_and_steps_once_per_change() {
        let job = |id: u64, stage: &str, state: crate::State| Job {
            id,
            run: 7,
            name: format!("j{id}"),
            stage: Some(stage.into()),
            state,
            url: String::new(),
            started: None,
            finished: None,
            steps: vec![crate::Step {
                number: 1,
                name: "s".into(),
                state,
            }],
        };
        let run = Run {
            id: 7,
            name: "CI".into(),
            state: crate::State::Running,
            url: String::new(),
            branch: None,
            sha: String::new(),
            event: None,
            number: 7,
            created: None,
            updated: None,
        };
        let mut state = State {
            runs: vec![RunRow {
                run,
                jobs: vec![
                    job(3, "test", crate::State::Running),
                    job(1, "build", crate::State::Success),
                ],
                problem: None,
            }],
            ..State::default()
        };
        let before = state.revision();
        state.rows_changed();
        assert_ne!(state.revision(), before);
        assert_eq!(state.children(None), [Key::Run(7)]);
        assert_eq!(state.children(Some(Key::Run(7))), [Key::Stage(7, 0), Key::Stage(7, 1)]);
        assert_eq!(state.children(Some(Key::Stage(7, 1))), [Key::Job(7, 3)]);
        assert_eq!(state.children(Some(Key::Job(7, 1))), [Key::Step(7, 1, 1)]);
        assert_eq!(state.stage(7, 0), Some(("build", crate::State::Success)));
        assert_eq!(state.stage(7, 2), None);
    }
}
