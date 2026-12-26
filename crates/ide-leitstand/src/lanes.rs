//! The orchestrator's git by repository (E519): the jobs of one repository run one after the other in the order they
//! came, so a ref snapshot never sees half of another order's change, and a repository whose git is slow holds up no
//! other. A few threads serve all repositories and end once no job waits.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ide_core::sync::LockIgnoringPoison;

/// How many repositories have a job running at once.
const THREADS: usize = 4;

/// How many jobs of one repository wait at most.
const WAITING: usize = 256;

type Job = Box<dyn FnOnce() + Send>;

/// What starts a thread that runs a worker.
type Start = fn(Job) -> std::io::Result<()>;

#[derive(Clone)]
pub(super) struct Lanes {
    state: Arc<Mutex<State>>,
    start: Start,
}

impl Default for Lanes {
    fn default() -> Lanes {
        Lanes {
            state: Arc::default(),
            start: |work| ide_core::thread::detach("ide-orders", work).map_err(|unstarted| unstarted.error),
        }
    }
}

/// Why a job was not taken; it is dropped then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Refused {
    Full,
    /// No thread runs, as the system had none to give.
    NoThread,
}

#[derive(Default)]
struct State {
    /// The repository of each folder, where it was found.
    repositories: BTreeMap<PathBuf, PathBuf>,
    /// The waiting jobs of every repository that has a job waiting or running.
    queues: BTreeMap<PathBuf, VecDeque<Job>>,
    /// The repositories with a job waiting and none running, the longest waiting first.
    ready: VecDeque<PathBuf>,
    threads: usize,
}

impl State {
    /// The next job with its repository, which has none running.
    fn next(&mut self) -> Option<(PathBuf, Job)> {
        while let Some(repository) = self.ready.pop_front() {
            if let Some(job) = self.queues.get_mut(&repository).and_then(VecDeque::pop_front) {
                return Some((repository, job));
            }
            self.queues.remove(&repository);
        }
        None
    }

    fn ended(&mut self, repository: PathBuf) {
        if self.queues.get(&repository).is_some_and(|jobs| !jobs.is_empty()) {
            self.ready.push_back(repository);
        } else {
            self.queues.remove(&repository);
        }
    }
}

impl Lanes {
    /// Has the jobs of the folder `root` run in the order of `repository`, as [`repository_of`] names it.
    pub(super) fn found(&self, root: &Path, repository: PathBuf) {
        let mut state = self.state.lock_ignoring_poison();
        state.repositories.insert(root.to_path_buf(), repository);
    }

    /// Runs `job` after the jobs that came before it for the repository of the folder `root`.
    pub(super) fn run(&self, root: &Path, job: impl FnOnce() + Send + 'static) -> Result<(), Refused> {
        let refused = {
            let mut state = self.state.lock_ignoring_poison();
            let repository = state
                .repositories
                .get(root)
                .map_or(root, PathBuf::as_path)
                .to_path_buf();
            let idle = !state.queues.contains_key(&repository);
            let jobs = state.queues.entry(repository.clone()).or_default();
            if jobs.len() >= WAITING {
                return Err(Refused::Full);
            }
            jobs.push_back(Box::new(job));
            if idle {
                state.ready.push_back(repository.clone());
            }
            if state.threads >= THREADS || state.ready.is_empty() || self.start_thread(&mut state) {
                return Ok(());
            }
            state.ready.retain(|ready| *ready != repository);
            state.queues.remove(&repository)
        };
        drop(refused);
        Err(Refused::NoThread)
    }

    /// Whether a thread serves the repositories now, a new one or, where the system gave none, one that runs already.
    fn start_thread(&self, state: &mut State) -> bool {
        let lanes = self.clone();
        match (self.start)(Box::new(move || lanes.serve())) {
            Ok(()) => state.threads += 1,
            Err(error) => ide_core::diag::report("starting a thread for the git of orders", error),
        }
        state.threads > 0
    }

    fn serve(&self) {
        ide_core::priority::utility();
        loop {
            let (repository, job) = {
                let mut state = self.state.lock_ignoring_poison();
                match state.next() {
                    Some(next) => next,
                    None => {
                        state.threads -= 1;
                        return;
                    }
                }
            };
            ide_core::lane::contained(job);
            self.state.lock_ignoring_poison().ended(repository);
        }
    }
}

/// What tells the repository of the folder `root` apart from others: the git folder all its worktrees share, or the
/// folder itself where there is none. Blocks.
pub(super) fn repository_of(root: &Path) -> PathBuf {
    let what = "telling the repository of a folder apart from others";
    let common = match ide_git_files::find(root) {
        Ok(Some(found)) => found.common,
        Ok(None) => return root.to_path_buf(),
        Err(error) => {
            ide_core::diag::report(what, error);
            return root.to_path_buf();
        }
    };
    common.canonicalize().unwrap_or_else(|error| {
        ide_core::diag::report(what, error);
        common
    })
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::Duration;

    use super::*;

    const SOON: Duration = Duration::from_secs(5);

    /// Queues a job for `root` that says `name` once it runs and then waits for the word to end.
    fn held(lanes: &Lanes, root: &str, name: &'static str, said: &Sender<&'static str>) -> Sender<()> {
        let (go, wait) = channel::<()>();
        let said = said.clone();
        let queued = lanes.run(Path::new(root), move || {
            said.send(name).unwrap();
            let _ = wait.recv();
        });
        assert_eq!(queued, Ok(()));
        go
    }

    fn next(heard: &Receiver<&'static str>) -> &'static str {
        heard.recv_timeout(SOON).unwrap()
    }

    #[test]
    fn jobs_of_one_repository_keep_their_order_and_hold_up_no_other() {
        let lanes = Lanes::default();
        lanes.found(Path::new("/work/a"), "/a.git".into());
        lanes.found(Path::new("/work/a-worktree"), "/a.git".into());
        let (said, heard) = channel();
        let first = held(&lanes, "/work/a", "a1", &said);
        assert_eq!(next(&heard), "a1");
        let second = held(&lanes, "/work/a-worktree", "a2", &said);
        let third = held(&lanes, "/work/a", "a3", &said);
        drop(held(&lanes, "/work/b", "b1", &said));
        assert_eq!(next(&heard), "b1", "another repository does not wait");
        assert!(heard.try_recv().is_err(), "the second waits for the first");
        drop(first);
        assert_eq!(next(&heard), "a2");
        assert!(heard.try_recv().is_err());
        drop(second);
        assert_eq!(next(&heard), "a3");
        drop(third);
    }

    #[test]
    fn only_a_few_repositories_run_at_once_and_every_one_gets_its_turn() {
        const NAMES: [&str; THREADS + 2] = ["r0", "r1", "r2", "r3", "r4", "r5"];
        let lanes = Lanes::default();
        let (said, heard) = channel();
        let mut held: BTreeMap<_, _> = NAMES
            .iter()
            .map(|name| (*name, held(&lanes, name, name, &said)))
            .collect();
        let running: Vec<_> = (0..THREADS).map(|_| next(&heard)).collect();
        assert!(heard.try_recv().is_err(), "no more than {THREADS} run");
        assert_eq!(lanes.state.lock_ignoring_poison().threads, THREADS);
        held.remove(running[0]);
        next(&heard);
        held.remove(running[1]);
        next(&heard);
    }

    #[test]
    fn a_job_that_panics_ends_only_itself() {
        let lanes = Lanes::default();
        let (said, heard) = channel();
        lanes.run(Path::new("/a"), || panic!("in the job")).unwrap();
        lanes.run(Path::new("/a"), move || said.send("after").unwrap()).unwrap();
        assert_eq!(next(&heard), "after");
    }

    #[test]
    fn a_repository_with_too_many_waiting_jobs_takes_no_more_and_another_does() {
        let lanes = Lanes::default();
        let (said, heard) = channel();
        let running = held(&lanes, "/a", "a", &said);
        assert_eq!(next(&heard), "a");
        for _ in 0..WAITING {
            lanes.run(Path::new("/a"), || ()).unwrap();
        }
        assert_eq!(lanes.run(Path::new("/a"), || ()), Err(Refused::Full));
        assert_eq!(lanes.run(Path::new("/b"), || ()), Ok(()));
        drop(running);
    }

    #[test]
    fn a_job_no_thread_can_run_is_dropped_so_its_owner_hears_of_it() {
        struct Tell(Sender<&'static str>);
        impl Drop for Tell {
            fn drop(&mut self) {
                let _ = self.0.send("dropped");
            }
        }
        let lanes = Lanes {
            start: |_| Err(std::io::Error::from(std::io::ErrorKind::OutOfMemory)),
            ..Lanes::default()
        };
        let (said, heard) = channel();
        let tell = Tell(said);
        let queued = lanes.run(Path::new("/a"), move || drop(tell));
        assert_eq!(queued, Err(Refused::NoThread));
        assert_eq!(next(&heard), "dropped");
        assert!(lanes.state.lock_ignoring_poison().queues.is_empty());
    }

    #[test]
    fn the_worktrees_of_a_repository_name_the_same_one() {
        let folder = ide_core::testing::scratch("leitstand-lanes");
        let main = folder.join("main");
        let admin = main.join(".git/worktrees/w");
        std::fs::create_dir_all(&admin).unwrap();
        std::fs::create_dir_all(main.join("sub")).unwrap();
        std::fs::write(admin.join("commondir"), "../..\n").unwrap();
        let worktree = folder.join("w");
        std::fs::create_dir_all(&worktree).unwrap();
        std::fs::write(worktree.join(".git"), format!("gitdir: {}\n", admin.display())).unwrap();
        assert_eq!(repository_of(&worktree), repository_of(&main));
        assert_eq!(repository_of(&main.join("sub")), repository_of(&main));
        let bare = folder.join("no-repository");
        std::fs::create_dir_all(&bare).unwrap();
        assert_ne!(repository_of(&bare), repository_of(&main));
    }
}
