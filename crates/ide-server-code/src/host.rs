//! Which language servers run for agents, and for how long: one starts for a call in a trusted folder where the machine
//! has room, ends five minutes after the last call, and gives way to an app that opens the project.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use ide_agent_core::language::{Cancellation, LanguageError};
use ide_core::LockRepairing;
use ide_lsp::symbol_search::Planned;
use ide_lsp::{Language, Registry, Server, ServerConfig, Status, keys};
use ide_process::Supervisor;
use ide_process::project_env::{self, Resolver};

use crate::place::{Place, meets, real};
use crate::servers::{Phase, Slot};
use crate::{Surroundings, memory, missing};

/// How long an app that opens a project waits for the calls that still run there.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long a server gets for each step of its end, as an app waits for it.
const GRACE: Duration = Duration::from_secs(1);
/// How long all steps of an end may take together.
const ENDING: Duration = Duration::from_secs(4);
/// How often a wait looks again.
pub(crate) const LOOK: Duration = Duration::from_millis(50);
/// How often the host looks whether a server is still wanted and allowed.
const WATCH: Duration = Duration::from_secs(1);
/// How long a project's direnv or mise may take.
const PROJECT_ENVIRONMENT: Duration = Duration::from_secs(20);

/// An app runs the language servers of this project itself, or is about to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Claimed;

/// An app's word that it runs the servers of a folder.
struct Claim {
    /// The app's connection.
    by: u64,
    folder: PathBuf,
}

/// A call an agent waits for.
struct Asking {
    id: u64,
    place: Place,
    over: Cancellation,
}

#[derive(Default)]
struct State {
    slots: Vec<Arc<Slot>>,
    asking: Vec<Asking>,
    claims: Vec<Claim>,
    next: u64,
    /// Whether a thread looks after the servers.
    watched: bool,
    closed: bool,
}

impl State {
    fn is_claimed(&self, place: &Place) -> bool {
        self.claims.iter().any(|claim| place.meets(&claim.folder))
    }

    fn is_asked(&self, slot: &Slot) -> bool {
        self.asking.iter().any(|asking| asking.place == slot.place)
    }
}

/// The language servers of one Dango server.
pub struct Host {
    pub(crate) around: Box<dyn Surroundings>,
    supervisor: Supervisor,
    state: Mutex<State>,
    registry: Mutex<Option<Arc<Registry>>>,
    environments: project_env::Cache,
}

/// Why no language server starts, as an agent reads it.
struct Absent(String);

impl Host {
    pub fn new(supervisor: &Supervisor, around: impl Surroundings + 'static) -> Arc<Host> {
        Arc::new(Host {
            around: Box::new(around),
            supervisor: supervisor.clone(),
            state: Mutex::default(),
            registry: Mutex::default(),
            environments: project_env::Cache::new(),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock_repairing("the agents' language servers", |_| {})
    }

    /// Lists a call of an agent that works in `cwd` on the open project `project` as running until [`Host::answered`];
    /// its id, its place and what cuts it off, at the latest `cancel`.
    pub(crate) fn begin(
        &self,
        project: &Path,
        cwd: &Path,
        cancel: &Cancellation,
    ) -> Result<(u64, Place, Cancellation), Claimed> {
        let place = Place::of(project, cwd);
        let over = Cancellation::new();
        let ends = over.clone();
        cancel.on_cancel(move || ends.cancel());
        let mut state = self.state();
        if state.closed || state.is_claimed(&place) {
            return Err(Claimed);
        }
        let id = state.next;
        state.next += 1;
        state.asking.push(Asking {
            id,
            place: place.clone(),
            over: over.clone(),
        });
        Ok((id, place, over))
    }

    /// The call `id` is over.
    pub(crate) fn answered(&self, id: u64) {
        let mut state = self.state();
        let Some(at) = state.asking.iter().position(|asking| asking.id == id) else {
            return;
        };
        let asking = state.asking.swap_remove(at);
        let now = Instant::now();
        for slot in state.slots.iter().filter(|slot| slot.place == asking.place) {
            slot.ask(now);
        }
    }

    /// The app of connection `by` is about to start its own servers for `folder`: no new one starts here for it, and
    /// once this returns, none runs. A call that runs has five seconds to finish, then it is cut off.
    pub fn hand_over(&self, by: u64, folder: &Path) {
        let folder = real(folder);
        {
            let mut state = self.state();
            state.claims.retain(|claim| claim.by != by || claim.folder != folder);
            state.claims.push(Claim {
                by,
                folder: folder.clone(),
            });
        }
        self.give_up(&folder);
    }

    /// The servers of the app of connection `by` for `folder` ended.
    pub fn take_back(&self, by: u64, folder: &Path) {
        let folder = real(folder);
        self.state()
            .claims
            .retain(|claim| claim.by != by || claim.folder != folder);
    }

    /// The app of connection `by` is gone, and its servers with it.
    pub fn app_left(&self, by: u64) {
        self.state().claims.retain(|claim| claim.by != by);
    }

    /// The connection of the app that said it runs the servers of `folder`.
    pub fn claimed_by(&self, folder: &Path) -> Option<u64> {
        let folder = real(folder);
        let state = self.state();
        let claim = state.claims.iter().find(|claim| meets(&claim.folder, &folder));
        claim.map(|claim| claim.by)
    }

    /// Ends every server without waiting for it, and starts none any more.
    pub fn close(&self) {
        let slots = {
            let mut state = self.state();
            state.closed = true;
            state.slots.clone()
        };
        for slot in slots {
            self.end(&slot);
        }
    }

    /// The servers that run or start, as an agent reads them.
    pub fn running(&self) -> Vec<String> {
        let slots = self.state().slots.clone();
        slots.iter().map(|slot| slot.named()).collect()
    }

    /// Ends the servers of `folder` and waits until they are gone, letting running calls finish for a while.
    fn give_up(&self, folder: &Path) {
        let until = Instant::now() + PATIENCE;
        let asked = |state: &State| state.asking.iter().any(|asking| asking.place.meets(folder));
        while asked(&self.state()) && Instant::now() < until {
            std::thread::sleep(LOOK);
        }
        self.cut_off(|place| place.meets(folder));
        let slots = self.state().slots.clone();
        let ended = slots
            .iter()
            .filter(|slot| slot.place.meets(folder))
            .map(|slot| self.end(slot));
        let ended: Vec<Server> = ended.collect::<Vec<_>>().into_iter().flatten().collect();
        for server in ended {
            if !server.wait_for(ENDING, |status| status == Status::Stopped) {
                ide_core::diag::report("ending a language server for the app", server.label());
            }
        }
    }

    /// Cancels the calls of the places `of` picks.
    fn cut_off(&self, of: impl Fn(&Place) -> bool) {
        let state = self.state();
        let cut: Vec<Cancellation> = (state.asking.iter())
            .filter(|asking| of(&asking.place))
            .map(|asking| asking.over.clone())
            .collect();
        drop(state);
        for over in cut {
            over.cancel();
        }
    }

    /// Ends `slot`; its server, if one ran.
    fn end(&self, slot: &Arc<Slot>) -> Option<Server> {
        self.state().slots.retain(|other| !Arc::ptr_eq(other, slot));
        slot.over.cancel();
        match std::mem::replace(&mut *slot.phase(), Phase::Ended) {
            Phase::Running(server) => {
                server.stop();
                Some(server)
            }
            Phase::Finding | Phase::Absent(_) | Phase::Ended => None,
        }
    }

    /// The server of `language` at `root` for `place`, started unless it is there. Blocks while it is looked for.
    pub(crate) fn slot(
        self: &Arc<Self>,
        place: &Place,
        (language, root): (&Language, &Path),
        over: &Cancellation,
    ) -> Result<Arc<Slot>, LanguageError> {
        let now = Instant::now();
        let there = |state: &State| {
            let mut slots = state.slots.iter();
            let found = slots.find(|slot| slot.place == *place && slot.language == *language && slot.root == *root);
            found.inspect(|slot| slot.ask(now)).cloned()
        };
        if let Some(why) = self.untrusted(&place.folder) {
            return Err(LanguageError::Failed(why));
        }
        if let Some(slot) = there(&self.state()) {
            return Ok(slot);
        }
        let memory = self.around.memory();
        let slot = {
            let mut state = self.state();
            if state.closed || state.is_claimed(place) || over.is_cancelled() {
                return Err(LanguageError::Cancelled);
            }
            if let Some(slot) = there(&state) {
                return Ok(slot);
            }
            let running: Vec<String> = state.slots.iter().map(|slot| slot.named()).collect();
            if let Some(why) = memory::refusal(memory, &running) {
                return Err(LanguageError::Failed(why));
            }
            let slot = Arc::new(Slot::new(place.clone(), language.clone(), root.to_path_buf()));
            slot.ask(now);
            state.slots.push(Arc::clone(&slot));
            slot
        };
        // Before the start, which may take long, so that it ends too once the user withdraws the trust.
        self.watch();
        self.start(&slot);
        Ok(slot)
    }

    /// Why nothing of `folder` may run where the user does not trust it now, as an agent reads it.
    fn untrusted(&self, folder: &Path) -> Option<String> {
        (!self.around.trusts(folder)).then(|| {
            format!(
                "The user does not trust {} on this server, so no language server runs there.",
                folder.display()
            )
        })
    }

    /// Orders `plan` for `place` so that the limits leave out as little as possible: servers that run already first, then
    /// those nearest to the project's folder.
    pub(crate) fn sort(&self, place: &Place, plan: &mut [Planned]) {
        let state = self.state();
        let runs = |planned: &Planned| {
            let mut slots = state.slots.iter().filter(|slot| slot.place == *place);
            slots.any(|slot| slot.language == planned.language && slot.root == planned.root)
        };
        plan.sort_by_cached_key(|planned| (!runs(planned), planned.root.components().count()));
    }

    fn start(&self, slot: &Arc<Slot>) {
        let found = self.config(slot);
        // Before the server reads the files, so that what changes meanwhile is told.
        slot.look();
        let mut phase = slot.phase();
        if !matches!(*phase, Phase::Finding) {
            return;
        }
        let heard = Arc::downgrade(slot);
        // Finding the server and looking at the files took a while.
        *phase = match found.and_then(|config| {
            self.untrusted(&slot.place.folder)
                .map_or(Ok(config), |why| Err(Absent(why)))
        }) {
            Err(Absent(why)) => Phase::Absent(why),
            Ok(config) => {
                let label = config.label.clone();
                let started = Server::start(&self.supervisor, config, move |event| {
                    if let Some(slot) = heard.upgrade() {
                        slot.hear(event);
                    }
                });
                match started {
                    Ok(server) => Phase::Running(server),
                    Err(error) => Phase::Absent(format!("The language server {label} does not start: {error}")),
                }
            }
        };
        let is_absent = matches!(*phase, Phase::Absent(_));
        drop(phase);
        if is_absent {
            self.forget(slot);
        }
    }

    /// Takes `slot`, whose server is not there, off the list, so that a later call looks for it anew.
    pub(crate) fn forget(&self, slot: &Arc<Slot>) {
        self.state().slots.retain(|other| !Arc::ptr_eq(other, slot));
    }

    /// How the server of `slot` starts, or why it cannot, as an agent reads it.
    fn config(&self, slot: &Slot) -> Result<ServerConfig, Absent> {
        let (language, root, folder) = (&slot.language, &slot.root, &slot.place.folder);
        let settings = self.around.settings().in_project(folder);
        let registry = self.registry();
        let launch = match language {
            Language::Php => registry.php(&settings.get(&keys::PHP_SERVER), root),
            _ => registry.find(language, root, folder),
        }
        .map_err(|absent| Absent(missing::words(&absent)))?;
        let mut config = match self.project_environment(slot)? {
            Some(environment) => registry.config_in(&launch, root, environment),
            None => registry.config(&launch, root),
        };
        if *language == Language::Go {
            config.set_go_build_tags(&settings.get(&keys::GO_BUILD_TAGS));
        }
        config.set_checker(language, &keys::choices(&settings));
        config.client_watches_files = true;
        config.stop_grace = GRACE;
        Ok(config)
    }

    fn registry(&self) -> Arc<Registry> {
        let mut registry = self.registry.lock_or_reset("where language servers are");
        Arc::clone(registry.get_or_insert_with(|| {
            let environment = self.around.environment();
            Arc::new(Registry::with_tools(
                &self.supervisor,
                environment,
                self.around.installed(),
            ))
        }))
    }

    /// The environment direnv or mise give the folder of `slot`, where its files or those of a trusted folder above ask
    /// for one; why not where the user no longer trusts it.
    fn project_environment(&self, slot: &Slot) -> Result<Option<Vec<(String, String)>>, Absent> {
        let folder = &slot.place.folder;
        let home = real(&ide_core::home());
        let top = if folder.starts_with(&home) {
            home
        } else {
            PathBuf::from("/")
        };
        let asks = project_env::config_folder(folder, &top)
            .filter(|found| *found != top)
            .filter(|found| found.starts_with(folder) || self.around.trusts(found));
        let Some(asks) = asks else { return Ok(None) };
        let environment = self.around.environment();
        let resolver = Resolver {
            supervisor: &self.supervisor,
            env: &environment,
            deadline: PROJECT_ENVIRONMENT,
            cancel: Some(&slot.over),
        };
        if let Some(why) = self.untrusted(folder) {
            return Err(Absent(why));
        }
        let (overlay, problems) = self.environments.resolve(&resolver, &asks);
        for problem in problems {
            ide_core::diag::report("project environment", format!("{}: {problem}", asks.display()));
        }
        Ok(Some(overlay.apply(&environment)))
    }

    /// Has a thread look after the servers as long as there are any.
    fn watch(self: &Arc<Self>) {
        if std::mem::replace(&mut self.state().watched, true) {
            return;
        }
        let host = Arc::downgrade(self);
        let watching = ide_core::thread::detach("code-servers", move || {
            loop {
                std::thread::sleep(WATCH);
                let Some(host) = host.upgrade() else { return };
                if !host.look_after(Instant::now()) {
                    return;
                }
            }
        });
        if let Err(unstarted) = watching {
            self.state().watched = false;
            ide_core::diag::report("looking after the agents' language servers", unstarted.error);
        }
    }

    /// Ends the servers nobody asked for a while, those of folders the user no longer trusts, and those of projects an
    /// app has open; whether any is left. The host's own thread does so every second.
    pub fn look_after(&self, now: Instant) -> bool {
        let slots = self.state().slots.clone();
        for slot in slots {
            if !self.around.trusts(&slot.place.folder) {
                self.cut_off(|place| place.project == slot.place.project);
                self.end(&slot);
            } else if self.around.app_has(&slot.place.project) {
                self.give_up(&slot.place.folder);
            } else if slot.is_idle(now) && !self.state().is_asked(&slot) {
                self.end(&slot);
            }
        }
        let mut state = self.state();
        state.watched = !state.slots.is_empty();
        state.watched
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.close();
    }
}
