//! One copy and what keeps it current (E210): a round runs on a worker thread of its own when something says the
//! server may have changed (saving, an agent's tool, the end of a terminal command, a Git command, the window coming
//! to the front; never on a timer), and a trigger during a round makes one more round after it.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use ide_core::LockIgnoringPoison;

use crate::Transport;
use crate::channel::Channel;
use crate::list::Stat;
use crate::manifest::{Identity, Manifest};
use crate::scripts::{Flavour, Listing};
use crate::select::Budget;
use touched::Touched;

mod git;
mod round;
mod tools;
mod touched;
mod write;

pub use tools::{Start, Started};
pub use write::{WriteError, checksum};

/// What may have changed the files there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// The connection opened, the first time or again: the server and folder are looked at anew (E209).
    Connected,
    /// A window of the workspace came to the front.
    Focus,
    /// A command in a terminal of the workspace ended (OSC 133).
    CommandEnd,
    /// An agent of the workspace used a tool.
    AgentTool,
    /// A file of the workspace was saved.
    Save,
    /// A Git command ran.
    Git,
}

/// Why a round left the copy as it was, or partly so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hold {
    /// The folder there listed no files at all, while the copy has some.
    Empty,
    /// So many files are gone there that the copy deletes them only once the user confirms (`allow_deletions`).
    Deletions(usize),
    /// The folder there holds more than the budget; the copy took the first of this many files.
    Beyond(usize),
}

/// What a round tells the app, on the round's thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Report {
    /// These files of the copy changed or went; `rescan` where there are more than a watcher reports one by one, so
    /// that whatever read the copy reads it again.
    Synced {
        /// The files, as paths in the copy.
        files: Vec<PathBuf>,
        /// Whether to read the whole copy again.
        rescan: bool,
    },
    /// The round held back.
    Held(Hold),
    /// Files there whose names this Mac cannot tell apart; none of them is in the copy (E210).
    Collisions(Vec<String>),
    /// The server or folder is no longer the one the copy is of; nothing happens until `accept_identity` (E209).
    IdentityChanged {
        /// Whom the copy is of.
        was: Identity,
        /// Whom the connection reaches now.
        now: Identity,
    },
    /// Whether the user let the workspace run programs there, Git first, as known once the connection says who the
    /// server is (E209).
    RunsThere(bool),
    /// The round failed, with the reason; the next trigger tries again.
    Failed(String),
}

type Listener = Box<dyn Fn(Report) + Send + Sync>;

/// What starts the rounds off the caller's thread: a thread of their own, a test's run queue in a test.
type Starter = Box<dyn Fn(Box<dyn FnOnce() + Send>) -> io::Result<()> + Send + Sync>;

#[derive(Clone)]
pub struct Mirror {
    inner: Arc<Inner>,
}

struct Inner {
    root: PathBuf,
    beside: PathBuf,
    folder: String,
    transport: Arc<dyn Transport>,
    short: Channel,
    long: Channel,
    budget: Budget,
    report: Listener,
    start_rounds: Starter,
    manifest: Mutex<Manifest>,
    control: Mutex<Control>,
    /// Held while files of the copy and their entries in the manifest change together, never while the server is asked.
    writing: Mutex<()>,
    /// What changed there through this Mac since the round that runs began, which knows only what was there before.
    touched: Mutex<Touched>,
    /// The links there that lead out of the copy, as they were when it refused them; fetching one again changes nothing
    /// before it does.
    refused: Mutex<BTreeMap<String, Stat>>,
}

#[derive(Default)]
struct Control {
    running: bool,
    again: bool,
    paused: bool,
    closed: bool,
    allow_deletions: bool,
    /// How to list, where a test chose it; otherwise `Listing::Git` once programs may run there.
    listing: Option<Listing>,
    /// Whether programs may run there, `None` until the probe knows who the server is.
    runs_there: Option<bool>,
    /// The user's yes, kept until the probe knows the identity it is for.
    allow_running: bool,
    probed: Option<Probed>,
    /// Paths of the copy that someone else changed, to be set right.
    repair: BTreeSet<String>,
    /// The new identity the user is asked about.
    asked_identity: Option<Identity>,
    /// The identity the user confirmed, from which the next round starts the copy anew.
    anew: Option<Identity>,
    /// What was reported last, so the same report does not come with every round.
    reported: Vec<Report>,
}

/// What the probe found there.
#[derive(Debug, Clone)]
struct Probed {
    flavour: Flavour,
    platform: Platform,
}

/// The system and processor there, as `uname -s` and `uname -m` name them, such as `Linux` and `x86_64`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Platform {
    pub system: String,
    pub machine: String,
}

impl Mirror {
    /// The copy at `root` of `folder` there, as the user typed it, reached through `transport`; its manifest and the
    /// files it stages lie beside `root`, in its parent folder, and the manifest is read by the first round, off the
    /// calling thread. `report` hears what rounds find, on their thread.
    pub fn new(
        root: PathBuf,
        folder: String,
        transport: Arc<dyn Transport>,
        report: impl Fn(Report) + Send + Sync + 'static,
    ) -> Mirror {
        Mirror::with_budget(root, folder, transport, Budget::default(), report)
    }

    /// `new` with a budget of its own.
    pub fn with_budget(
        root: PathBuf,
        folder: String,
        transport: Arc<dyn Transport>,
        budget: Budget,
        report: impl Fn(Report) + Send + Sync + 'static,
    ) -> Mirror {
        let start: Starter =
            Box::new(|rounds| ide_core::thread::detach("copy round", rounds).map_err(|unstarted| unstarted.error));
        Mirror::build(root, folder, transport, budget, Box::new(report), start)
    }

    /// `new` whose rounds run as jobs of `cx`'s run queue, for the tests of their order.
    #[cfg(test)]
    fn scheduled(
        root: PathBuf,
        folder: String,
        transport: Arc<dyn Transport>,
        cx: &ide_core::testing::Deterministic,
        report: impl Fn(Report) + Send + Sync + 'static,
    ) -> Mirror {
        let queue = cx.queue().clone();
        let start: Starter = Box::new(move |rounds| {
            queue.push(rounds);
            Ok(())
        });
        Mirror::build(root, folder, transport, Budget::default(), Box::new(report), start)
    }

    fn build(
        root: PathBuf,
        folder: String,
        transport: Arc<dyn Transport>,
        budget: Budget,
        report: Listener,
        start_rounds: Starter,
    ) -> Mirror {
        let beside = root.parent().map_or_else(|| root.clone(), Path::to_path_buf);
        Mirror {
            inner: Arc::new(Inner {
                short: Channel::new("short", transport.clone()),
                long: Channel::new("long", transport.clone()),
                root,
                beside,
                folder,
                transport,
                budget,
                report,
                start_rounds,
                manifest: Mutex::new(Manifest::default()),
                control: Mutex::new(Control {
                    closed: true,
                    ..Control::default()
                }),
                writing: Mutex::new(()),
                touched: Mutex::default(),
                refused: Mutex::default(),
            }),
        }
    }

    /// The copy's folder on this Mac.
    pub fn root(&self) -> &Path {
        &self.inner.root
    }

    /// Lists the files there from now on as `listing` says, whatever the user answered (E209); for tests.
    pub fn set_listing(&self, listing: Listing) {
        self.inner.control.lock_ignoring_poison().listing = Some(listing);
    }

    /// The system and processor there, once the connection looked at the machine.
    pub fn platform(&self) -> Option<Platform> {
        let control = self.inner.control.lock_ignoring_poison();
        control.probed.as_ref().map(|probed| probed.platform.clone())
    }

    /// Whether the user let the workspace run programs there, Git first (E209): `None` until the connection said who
    /// the server is, as the answer belongs to that identity.
    pub fn runs_there(&self) -> Option<bool> {
        self.inner.control.lock_ignoring_poison().runs_there
    }

    /// The user lets the workspace run programs there from now on, for the identity the connection reaches; the
    /// answer is kept beside the copy and the listing becomes Git's.
    pub fn allow_running(&self) {
        {
            let mut control = self.inner.control.lock_ignoring_poison();
            control.allow_running = true;
            if control.runs_there.is_some() {
                control.runs_there = Some(true);
            }
        }
        self.start();
    }

    /// The files there may have changed: a round starts, or one more after the one that runs. None starts before the
    /// first `Trigger::Connected`, nor after `close` until the next.
    pub fn sync(&self, trigger: Trigger) {
        {
            let mut control = self.inner.control.lock_ignoring_poison();
            if trigger == Trigger::Connected {
                control.closed = false;
                control.probed = None;
            }
        }
        self.start();
    }

    /// Runs a round now on this thread and returns once it and the rounds triggered meanwhile are done; for tests, the
    /// self-test and a checkpoint restored there, after which the editors read the copy.
    pub fn sync_now(&self, trigger: Trigger) {
        self.sync(trigger);
        self.wait();
    }

    /// Waits until no round runs.
    pub fn wait(&self) {
        while self.inner.control.lock_ignoring_poison().running {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// The user confirmed that the files gone there go from the copy too (`Hold::Deletions`).
    pub fn allow_deletions(&self) {
        self.inner.control.lock_ignoring_poison().allow_deletions = true;
        self.start();
    }

    /// The user confirmed the new server or folder (`Report::IdentityChanged`): the copy starts anew from it.
    pub fn accept_identity(&self) {
        {
            let mut control = self.inner.control.lock_ignoring_poison();
            control.paused = false;
            control.anew = control.asked_identity.take();
        }
        self.start();
    }

    /// Someone else changed `paths` in the copy, as the file system watcher saw: they are set right from the server.
    pub fn changed_here(&self, paths: &[PathBuf]) {
        let rel: Vec<String> = paths
            .iter()
            .filter_map(|path| path.strip_prefix(&self.inner.root).ok())
            .filter_map(|path| path.to_str().map(str::to_string))
            .filter(|path| !path.is_empty())
            .collect();
        if rel.is_empty() {
            return;
        }
        let differs = {
            let manifest = self.inner.manifest.lock_ignoring_poison();
            rel.iter()
                .any(|path| round::differs_here(&self.inner.root, path, &manifest))
        };
        if differs {
            self.inner.control.lock_ignoring_poison().repair.extend(rel);
            self.start();
        }
    }

    /// Takes the file `path` of the copy from the server one by one, as the user asked for it though a rule leaves it
    /// out (E210); it stays in the copy from then on. Blocks; run it off the main thread.
    pub fn fetch(&self, path: &Path) -> io::Result<()> {
        let rel = path
            .strip_prefix(&self.inner.root)
            .ok()
            .and_then(Path::to_str)
            .and_then(crate::archive::safe)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "not a file of the copy"))?;
        self.inner.fetch_one(&rel, true)
    }

    /// The mode there of the file `path` of the copy, with its type bits.
    pub fn mode_there(&self, path: &Path) -> Option<u32> {
        let rel = path.strip_prefix(&self.inner.root).ok()?.to_str()?;
        let manifest = self.inner.manifest.lock_ignoring_poison();
        manifest.files.get(rel).map(|kept| kept.there.mode)
    }

    /// Whether the copy holds a file or link at `path`, as its list in memory says, without looking at the disk.
    pub fn holds(&self, path: &Path) -> bool {
        let rel = path.strip_prefix(&self.inner.root).ok().and_then(Path::to_str);
        rel.is_some_and(|rel| self.inner.manifest.lock_ignoring_poison().files.contains_key(rel))
    }

    pub fn len(&self) -> usize {
        self.inner.manifest.lock_ignoring_poison().files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The connection closed: the shells end, and no round starts until it opens again.
    pub fn close(&self) {
        {
            let mut control = self.inner.control.lock_ignoring_poison();
            control.closed = true;
            control.probed = None;
        }
        self.inner.short.close();
        self.inner.long.close();
    }

    fn start(&self) {
        {
            let mut control = self.inner.control.lock_ignoring_poison();
            if control.paused || control.closed {
                return;
            }
            if control.running {
                control.again = true;
                return;
            }
            control.running = true;
        }
        let inner = self.inner.clone();
        if let Err(error) = (self.inner.start_rounds)(Box::new(move || inner.rounds())) {
            self.inner.control.lock_ignoring_poison().running = false;
            ide_core::diag::report("starting a round of a remote copy", error);
        }
    }
}

/// Reports that `what` panicked with `panic`, and says so in words.
fn panicked(what: &str, panic: &(dyn std::any::Any + Send)) -> String {
    let text = ide_core::panic::for_log(ide_core::panic::message(panic));
    ide_core::diag::report(what, format_args!("panicked: {text}"));
    format!("{what} panicked: {text}")
}

/// The manifest's name beside the copy.
const MANIFEST: &str = "copy.json";
/// The folder beside the copy where files wait before they move in.
const STAGING: &str = "staging";

impl Inner {
    fn rounds(self: Arc<Self>) {
        loop {
            let why = match catch_unwind(AssertUnwindSafe(|| self.round())) {
                Ok(done) => done.err().map(|error| error.to_string()),
                Err(panic) => Some(panicked("a round of a remote copy", &*panic)),
            };
            if let Some(why) = why
                && let Err(panic) = catch_unwind(AssertUnwindSafe(|| self.tell(Report::Failed(why))))
            {
                panicked("telling of a failed round", &*panic);
            }
            let mut control = self.control.lock_ignoring_poison();
            if control.again && !control.paused && !control.closed {
                control.again = false;
                continue;
            }
            control.again = false;
            control.running = false;
            return;
        }
    }

    /// Waits until no one else writes into the copy.
    fn writing(&self) -> MutexGuard<'_, ()> {
        self.writing.lock_ignoring_poison()
    }

    fn touched(&self) -> MutexGuard<'_, Touched> {
        self.touched.lock_ignoring_poison()
    }

    /// Tells `report` unless it is what the last report of its kind said.
    fn tell(&self, report: Report) {
        let repeated = {
            let mut control = self.control.lock_ignoring_poison();
            let kind = std::mem::discriminant(&report);
            let same = control.reported.contains(&report);
            control.reported.retain(|old| std::mem::discriminant(old) != kind);
            control.reported.push(report.clone());
            same && !matches!(report, Report::Synced { .. })
        };
        if !repeated {
            (self.report)(report);
        }
    }

    /// Reads the manifest, the first time.
    fn load(&self) {
        let mut manifest = self.manifest.lock_ignoring_poison();
        if manifest.version == 0 {
            *manifest = Manifest::load(&self.manifest_path());
        }
    }

    fn manifest_path(&self) -> PathBuf {
        self.beside.join(MANIFEST)
    }

    fn save(&self, manifest: &Manifest) {
        if let Err(error) = manifest.save(&self.manifest_path()) {
            ide_core::diag::report("saving a remote copy's manifest", error);
        }
    }

    /// Empties the copy and takes `now` as whom it is of.
    fn start_anew(&self, now: Identity) {
        let _writing = self.writing();
        let mut manifest = self.manifest.lock_ignoring_poison();
        match crate::copy::Round::new(&self.root, &self.beside.join(STAGING)) {
            Ok(mut round) => {
                for path in manifest.files.keys() {
                    if let Err(error) = round.delete(path) {
                        ide_core::diag::report("emptying a remote copy", error);
                    }
                }
            }
            Err(error) => ide_core::diag::report("emptying a remote copy", error),
        }
        self.refused().clear();
        manifest.files.clear();
        manifest.asked.clear();
        manifest.runs_there = None;
        manifest.identity = Some(now);
        self.save(&manifest);
    }
}

#[cfg(test)]
#[path = "mirror/scheduled_tests.rs"]
mod scheduled;

#[cfg(test)]
#[path = "mirror/order_tests.rs"]
mod orders;
