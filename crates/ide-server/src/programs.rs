//! The agents limited sessions start (docs/phase-42.md, E652): only versions this build names, which the server
//! downloads itself once a role needs one and checks before each start. What the user installed is never looked at.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use ide_acp::fixed::Fixed;
use ide_acp::{Installer, Installs};
use ide_core::explain::{Explain, Explained};
use ide_core::{Cancel, LockRepairing};
use ide_net::{Http, Net};
use ide_process::Supervisor;
use splat_i18n::{t, tf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Agent {
    Claude,
    Codex,
    OpenCode,
}

impl Agent {
    /// The agent of a name in `ide_automations::LIMITED_AGENTS`.
    pub(crate) fn of(id: &str) -> Option<Agent> {
        [Agent::Claude, Agent::Codex, Agent::OpenCode]
            .into_iter()
            .find(|agent| agent.command() == id)
    }

    /// The name of its program.
    pub(crate) fn command(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
            Agent::OpenCode => "opencode",
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Agent::Claude => "Claude",
            Agent::Codex => "Codex",
            Agent::OpenCode => "OpenCode",
        }
    }

    /// The versions that ran in the hull of this system as docs/phase-42.md records it.
    pub(crate) fn versions(self) -> &'static [&'static str] {
        match self {
            Agent::Claude if cfg!(target_os = "macos") => &["2.1.358"],
            Agent::Claude => &["2.1.346"],
            Agent::Codex => &["0.180.0"],
            Agent::OpenCode => &["2.5.1"],
        }
    }
}

/// Why an agent cannot start in a limited session now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NotOffered {
    NotInstalled,
    /// Its vendor has nothing for this system in a version that proved the hull.
    NoBuild(Agent),
    Loading(Agent),
    /// It could not be loaded, for this reason in the user's words.
    NotLoaded(Agent, String),
}

impl fmt::Display for NotOffered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotOffered::NotInstalled => f.write_str(t("Dieser Agent ist auf dem Server nicht installiert.")),
            NotOffered::NoBuild(agent) => f.write_str(&tf(
                "{} gibt es für dieses System nicht in einer geprüften Version.",
                &[agent.name()],
            )),
            NotOffered::Loading(agent) => f.write_str(&tf(
                "{} wird für begrenzte Sitzungen gerade auf den Server geladen. Versuch es danach noch einmal.",
                &[agent.name()],
            )),
            NotOffered::NotLoaded(agent, why) => f.write_str(&tf(
                "{} ließ sich für begrenzte Sitzungen nicht laden: {}",
                &[agent.name(), why],
            )),
        }
    }
}

/// The folder of the server's data they lie in.
const FOLDER: &str = "limited-agents";
/// How often a run that waits for its agent sees whether it was stopped.
const LOOK: Duration = Duration::from_millis(200);
const LOADS: &str = "the agents being loaded";

/// The variables of the login shell.
type Environment = Box<dyn Fn() -> Vec<(String, String)> + Send + Sync>;
/// What there is of an agent for this system.
type Builds = Box<dyn Fn(Agent) -> Option<Fixed> + Send + Sync>;

#[derive(Clone, Default)]
pub(crate) struct Programs(Arc<Inner>);

#[derive(Default)]
struct Inner {
    source: OnceLock<Source>,
    loads: Mutex<Vec<(Agent, Load)>>,
    ended: Condvar,
    /// A folder of stand-ins, which count as they are.
    #[cfg(test)]
    assumed: OnceLock<PathBuf>,
}

struct Source {
    installs: Installs,
    net: Arc<dyn Net>,
    environment: Environment,
    builds: Builds,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Load {
    Runs,
    /// Why the last one failed, until somebody was told.
    Failed(String),
}

impl Programs {
    /// Keeps the agents beside the folder `connectors` from now on; nothing is loaded yet.
    pub(crate) fn open(&self, connectors: &Path, environment: Environment) {
        self.keep(Source {
            installs: Installs::new(connectors.with_file_name(FOLDER)),
            net: Arc::new(Http::new("agents of limited sessions")),
            environment,
            builds: Box::new(|agent| Fixed::of(agent.command())),
        });
    }

    fn keep(&self, source: Source) {
        if self.0.source.set(source).is_err() {
            ide_core::diag::report("the agents of limited sessions", "they are kept already");
        }
    }

    /// Takes the programs in `folder` for the agents, whatever they are.
    #[cfg(test)]
    pub(crate) fn assume(&self, folder: &Path) {
        assert!(self.0.assumed.set(folder.to_owned()).is_ok(), "only once");
    }

    #[cfg(test)]
    fn assumed(&self, agent: Agent) -> Option<PathBuf> {
        let program = self.0.assumed.get()?.join(agent.command());
        program.is_file().then_some(program)
    }

    #[cfg(not(test))]
    #[expect(clippy::unused_self, reason = "only a test has stand-ins")]
    fn assumed(&self, _: Agent) -> Option<PathBuf> {
        None
    }

    fn source(&self, agent: Agent) -> Result<(&Source, Fixed), NotOffered> {
        let source = self.0.source.get().ok_or(NotOffered::NotInstalled)?;
        let fixed = (source.builds)(agent).ok_or(NotOffered::NoBuild(agent))?;
        Ok((source, fixed))
    }

    /// Whether this server can have `agent`, which it need not have loaded yet.
    pub(crate) fn offers(&self, agent: Agent) -> Result<(), NotOffered> {
        if self.assumed(agent).is_some() {
            return Ok(());
        }
        self.source(agent).map(drop)
    }

    /// Whether `agent` is there already.
    pub(crate) fn has(&self, agent: Agent) -> bool {
        let is_kept = || {
            self.source(agent)
                .is_ok_and(|(source, fixed)| source.installs.has(&fixed))
        };
        self.assumed(agent).is_some() || is_kept()
    }

    /// Loads `agent` aside where it is missing, for a role that will need it.
    pub(crate) fn want(&self, agent: Agent) {
        if !self.has(agent)
            && let Err(why) = self.load(agent)
        {
            ide_core::diag::report("loading an agent for limited sessions", why);
        }
    }

    /// The checked program of `agent`; where it is missing it is loaded aside, and the answer says so, or why that
    /// failed the last time.
    pub(crate) fn program(&self, agent: Agent) -> Result<PathBuf, NotOffered> {
        if self.is_loading(agent) {
            return Err(NotOffered::Loading(agent));
        }
        if let Some(program) = self.checked(agent)? {
            return Ok(program);
        }
        if let Some(why) = self.failure(agent) {
            return Err(NotOffered::NotLoaded(agent, why));
        }
        self.load(agent)?;
        Err(NotOffered::Loading(agent))
    }

    /// The same for work nobody watches, which waits until it is loaded or `cancel` ends it.
    pub(crate) fn ready(&self, agent: Agent, cancel: &Cancel) -> Result<PathBuf, NotOffered> {
        self.waited(agent, cancel)?;
        if let Some(program) = self.checked(agent)? {
            return Ok(program);
        }
        self.load(agent)?;
        self.waited(agent, cancel)?;
        if let Some(program) = self.checked(agent)? {
            return Ok(program);
        }
        Err(match self.failure(agent) {
            Some(why) => NotOffered::NotLoaded(agent, why),
            None => NotOffered::Loading(agent),
        })
    }

    /// The checked program of `agent` where it is there already.
    pub(crate) fn kept(&self, agent: Agent) -> Option<PathBuf> {
        self.checked(agent).ok().flatten()
    }

    fn checked(&self, agent: Agent) -> Result<Option<PathBuf>, NotOffered> {
        if let Some(program) = self.assumed(agent) {
            return Ok(Some(program));
        }
        let (source, fixed) = self.source(agent)?;
        Ok(source.installs.checked(&fixed))
    }

    fn is_loading(&self, agent: Agent) -> bool {
        self.0.loads.lock_or_reset(LOADS).contains(&(agent, Load::Runs))
    }

    /// Why the last load of `agent` failed, told once.
    fn failure(&self, agent: Agent) -> Option<String> {
        let mut loads = self.0.loads.lock_or_reset(LOADS);
        let at = (loads.iter()).position(|(one, load)| *one == agent && *load != Load::Runs)?;
        match loads.swap_remove(at).1 {
            Load::Failed(why) => Some(why),
            Load::Runs => None,
        }
    }

    fn waited(&self, agent: Agent, cancel: &Cancel) -> Result<(), NotOffered> {
        let mut loads = self.0.loads.lock_or_reset(LOADS);
        while loads.contains(&(agent, Load::Runs)) {
            if cancel.is_cancelled() {
                return Err(NotOffered::Loading(agent));
            }
            loads = match self.0.ended.wait_timeout(loads, LOOK) {
                Ok((loads, _)) => loads,
                Err(_) => self.0.loads.lock_or_reset(LOADS),
            };
        }
        Ok(())
    }

    /// Begins to load `agent` unless that runs already.
    fn load(&self, agent: Agent) -> Result<(), NotOffered> {
        self.source(agent)?;
        let mut loads = self.0.loads.lock_or_reset(LOADS);
        if loads.contains(&(agent, Load::Runs)) {
            return Ok(());
        }
        loads.retain(|(one, _)| *one != agent);
        loads.push((agent, Load::Runs));
        drop(loads);
        let mut under_way = UnderWay {
            programs: self.clone(),
            agent,
            failed: Some(t("Das Laden brach ab.").to_owned()),
        };
        // Dropped with the work where no thread starts, which ends the load as well.
        let work = move || under_way.failed = under_way.programs.fetched(agent).err().map(|why| why.0);
        if let Err(unstarted) = ide_core::thread::detach("server-limited-agent", work) {
            ide_core::diag::report("loading an agent for limited sessions", unstarted.error);
        }
        Ok(())
    }

    fn fetched(&self, agent: Agent) -> Result<(), Explained> {
        let (source, fixed) = self.source(agent).map_err(|why| Explained(why.to_string()))?;
        let net = Arc::clone(&source.net);
        let installer = Installer::new(
            Supervisor::global(),
            (source.environment)(),
            source.installs.clone(),
            net,
        );
        let fetched = installer.fetch(&fixed, &|_| {});
        fetched.map(drop).map_err(|error| {
            ide_core::diag::report("loading an agent for limited sessions", &error);
            Explained(error.explain())
        })
    }
}

/// A load, which has ended once this is gone, whichever way.
struct UnderWay {
    programs: Programs,
    agent: Agent,
    failed: Option<String>,
}

impl Drop for UnderWay {
    fn drop(&mut self) {
        let inner = &self.programs.0;
        let mut loads = inner.loads.lock_or_reset(LOADS);
        loads.retain(|(agent, _)| *agent != self.agent);
        loads.extend(self.failed.take().map(|why| (self.agent, Load::Failed(why))));
        drop(loads);
        inner.ended.notify_all();
    }
}

/// The agents that said they are signed in, by their commands, when, and whether with a subscription.
#[derive(Default)]
pub(crate) struct SignedIn(Mutex<Vec<(&'static str, Instant, bool)>>);

impl SignedIn {
    /// Whether `agent` has a subscription; none where it did not say so within `time`.
    pub(crate) fn plan(&self, agent: &str, time: Duration) -> Option<bool> {
        let seen = self.0.lock_or_reset("the sign-ins of the agents");
        let mut seen = seen.iter();
        let found = seen.find(|(one, at, _)| *one == agent && at.elapsed() < time);
        found.map(|(_, _, plan)| *plan)
    }

    pub(crate) fn note(&self, agent: &'static str, plan: bool) {
        let mut seen = self.0.lock_or_reset("the sign-ins of the agents");
        seen.retain(|(one, ..)| *one != agent);
        seen.push((agent, Instant::now(), plan));
    }
}

#[cfg(test)]
mod tests;
