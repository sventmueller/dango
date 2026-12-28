//! An app without windows that holds a runtime on a repository of its own, with scripted sessions instead of agents.
//! The runtime lives on the main thread, so each test that uses it has a `main` of its own, and with it a process and a
//! data folder of its own.

mod host;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_core::testing::Scratch;
use ide_factory::options::NewOrder;
use ide_factory::routing::{Agent, AgentStatus};
use ide_factory::workflow::WORKFLOW_FILE;
use ide_factory::{Condition, Order, OrderId, Role, WaitReason};
use ide_leitstand::wire::{Call, Served};
use ide_leitstand::{Command, Leitstand, MainThread, probe};
use ide_session::Script;
use objc2_foundation::{NSDate, NSRunLoop};

use host::{Host, Services};

const WORKFLOW: &str = "[[gates.command]]\nname = \"check\"\nrun = \"true\"\n";
/// How long a state may take to come: git, sandboxed gates and the disk, beside every other test.
const LIMIT: Duration = Duration::from_secs(120);

pub(crate) struct App {
    host: Rc<Host>,
    pub(crate) root: PathBuf,
    scratch: Scratch,
}

impl App {
    /// The app with a trusted repository that holds `file` with `contents`, whose gate command is confirmed, `agents`
    /// ready, and `scripts` by order title and role, an empty title standing for every order. `file` may be the workflow
    /// file itself.
    pub(crate) fn start(
        (file, contents): (&str, &str),
        agents: &[Agent],
        scripts: impl FnOnce(&Path) -> BTreeMap<(String, Role), Script>,
    ) -> App {
        App::start_with((file, contents), agents, scripts, None)
    }

    /// [`App::start`] for a folder whose remote is on the service `forge` reaches.
    pub(crate) fn start_with(
        (file, contents): (&str, &str),
        agents: &[Agent],
        scripts: impl FnOnce(&Path) -> BTreeMap<(String, Role), Script>,
        forge: Option<ide_ci::Client>,
    ) -> App {
        let mtm = MainThread::new().unwrap();
        let scratch = Scratch::new("leitstand-orders");
        let home = scratch.join("home");
        std::fs::create_dir_all(&home).unwrap();
        ide_core::paths::set_home(home.clone());
        let root = scratch.join("project");
        repository(&root, &[(WORKFLOW_FILE, WORKFLOW), (file, contents)]);

        let host = Rc::new(Host::default());
        let weak: Weak<dyn ide_leitstand::Host> = Rc::downgrade(&host) as Weak<Host>;
        host.leitstand.bind(weak, Arc::new(Services::new(&home, forge)), 0, mtm);
        let ready = agents.iter().map(|agent| (agent.clone(), AgentStatus::ready(agent)));
        probe::use_agents(&host.leitstand, Some(ready.collect()));
        probe::use_scripts(&host.leitstand, scripts(&scratch));
        let app = App { host, root, scratch };
        app.confirm_gates();
        app
    }

    /// Opens the folder and confirms its gate command, as a project file's commands run only once confirmed.
    fn confirm_gates(&self) {
        self.leitstand().attached(&*self.host, &self.root);
        self.until("the factory reads the workflow file", || {
            probe::has_gates(self.leitstand(), &self.root)
        });
        let (hash, _) = self.leitstand().gates(&self.root).unwrap();
        self.command(Command::ConfirmGates(hash));
        self.until("the gate command is confirmed", || {
            self.leitstand()
                .gates(&self.root)
                .is_some_and(|(_, confirmed)| confirmed)
        });
    }

    pub(crate) fn leitstand(&self) -> &Leitstand {
        &self.host.leitstand
    }

    /// What `call` answers in the end.
    pub(crate) fn answer<T: serde::de::DeserializeOwned>(&self, call: Call) -> T {
        let (sent, heard) = std::sync::mpsc::channel();
        let name = call.name();
        Served::default().answer_later(&*self.host, call, Box::new(move |value| drop(sent.send(value))));
        let mut answer = None;
        self.until(&name, || {
            answer = answer.take().or_else(|| heard.try_recv().ok());
            answer.is_some()
        });
        serde_json::from_value(answer.unwrap()).unwrap()
    }

    pub(crate) fn command(&self, command: Command) -> Option<OrderId> {
        self.leitstand().command(&*self.host, &self.root, command)
    }

    pub(crate) fn new_order(&self, order: NewOrder) -> OrderId {
        self.command(Command::New(order)).expect("the order comes in")
    }

    /// Accepts the evidence `id` holds now, without the hunks `rejected`.
    #[track_caller]
    pub(crate) fn accept(&self, id: &OrderId, rejected: Vec<ide_factory::HunkId>) {
        let fingerprint = self
            .order(id, |o| o.review().evidence().map(|e| e.fingerprint().clone()))
            .flatten();
        let fingerprint = fingerprint.unwrap_or_else(|| panic!("no evidence to accept: {}", self.states()));
        self.command(Command::Accept {
            order: id.clone(),
            fingerprint,
            rejected,
        });
    }

    /// What `read` gives of the order `id`, once it came in.
    pub(crate) fn order<R>(&self, id: &OrderId, read: impl FnOnce(&Order) -> R) -> Option<R> {
        self.leitstand().with_order(&self.root, id, read)
    }

    pub(crate) fn waits_for(&self, id: &OrderId, reason: &WaitReason) -> bool {
        self.order(
            id,
            |o| matches!(o.condition(), Condition::Waiting(why) if why == reason),
        ) == Some(true)
    }

    /// Every order's station, condition and phase, for a failure's report.
    pub(crate) fn states(&self) -> String {
        let states = probe::order_ids(self.leitstand(), &self.root).into_iter().map(|id| {
            let state = self.order(&id, |o| {
                format!("{}: {:?} {:?} {:?}", o.title(), o.station(), o.condition(), o.phase())
            });
            state.unwrap_or_default()
        });
        states.collect::<Vec<_>>().join("; ")
    }

    /// Lets the main thread's jobs run until `done`.
    #[track_caller]
    pub(crate) fn until(&self, what: &str, mut done: impl FnMut() -> bool) {
        let since = Instant::now();
        while !done() {
            assert!(since.elapsed() < LIMIT, "not in time: {what}; {}", self.states());
            NSRunLoop::mainRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.01));
        }
    }

    /// Ends the runtime as quitting does, before the data folder goes.
    pub(crate) fn quit(self) {
        self.leitstand().quit(&*self.host).wait();
        drop(self.scratch);
    }
}

/// Makes `root` a repository on `main` with `files` in its first commit.
fn repository(root: &Path, files: &[(&str, &str)]) {
    for (file, contents) in files {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }
    for args in [
        &["init", "--quiet", "--initial-branch=main"][..],
        &["config", "user.name", "Test"],
        &["config", "user.email", "test@example.org"],
        &["add", "--all"],
        &["commit", "--quiet", "-m", "first"],
    ] {
        // A gate runs the tests with `GIT_DIR` set to its private copy of the repository, which must not reach this git.
        let ran = Process::new("/usr/bin/git")
            .args(args)
            .current_dir(root)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .status();
        assert!(ran.unwrap().success(), "git {args:?}");
    }
}
