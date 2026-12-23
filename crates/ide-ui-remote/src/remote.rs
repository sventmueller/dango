//! One remote workspace: its machine, its connection and its folders on this Mac; and all of the app's.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_core::lane::DISK;
use ide_core::main_soon;
use ide_mirror::{Mirror, Trigger};
use ide_remote::askpass::Listener;
use ide_remote::{Connection, State, Target};
use ide_ui_common::alert::{Alert, Role};
use objc2::MainThreadOnly;
use objc2_app_kit::NSWindow;
use splat_i18n::{t, tf};

use crate::host::{events_host, remotes_host, ssh_host, windows_host};
use crate::{ask, sheet};

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
mod server;
pub use server::carried_server;
mod tools;

pub use tools::PathsHere;

/// The programs a remote workspace looks for there and stands in for: Claude, Codex, OpenCode and the ACP agents the
/// app knows. OpenCode runs over ACP there, as its own server would need a port forwarded and a password (O56).
const AGENTS: [&str; 7] = [
    "claude",
    "codex",
    "codex-acp",
    "opencode",
    "gemini",
    "agy",
    "claude-agent-acp",
];

/// Whether another instance of the app runs beside this one, such as an older version the user keeps open.
fn other_instance_runs() -> bool {
    let Some(id) = objc2_foundation::NSBundle::mainBundle().bundleIdentifier() else {
        return false;
    };
    let ours = std::process::id();
    objc2_app_kit::NSRunningApplication::runningApplicationsWithBundleIdentifier(&id)
        .iter()
        .any(|app| u32::try_from(app.processIdentifier()).is_ok_and(|pid| pid != ours))
}

/// How long the main thread waits for a small piece of work on the disk.
const DISK_WAIT: Duration = Duration::from_millis(250);

/// What the sheets and questions of the app's remote workspaces share.
#[derive(Default)]
pub(crate) struct Shared {
    /// The accounts whose kept password the keychain refused, which it is not asked for again this session.
    pub(crate) refused: RefCell<HashSet<String>>,
    /// The sheet that asks ssh's question now and the one that asks for a machine.
    #[cfg(feature = "selftest")]
    pub(crate) asking: RefCell<Option<ask::Asking>>,
    #[cfg(feature = "selftest")]
    pub(crate) sheet: RefCell<Option<sheet::Asking>>,
}

/// The app's remote workspaces, which it keeps as long as it runs.
#[derive(Default)]
pub struct Remotes {
    list: RefCell<Vec<Weak<Remote>>>,
    /// The machines of the servers the app reaches without a workspace, by the token of their ssh's questions.
    servers: RefCell<std::collections::HashMap<String, Target>>,
    /// The app's end of ssh's questions.
    listener: RefCell<Option<Listener>>,
    shared: Rc<Shared>,
}

impl Remotes {
    /// Starts listening for ssh's questions, after removing the sockets of instances that are gone, and ends the master
    /// connections such instances left running; once, at the start of the app.
    pub fn start(&self) {
        let path = askpass_socket();
        if let Some(dir) = path.parent() {
            ide_remote::askpass::remove_stale(dir);
        }
        let remote = ide_core::cache_dir().join("remote");
        let alone = !other_instance_runs();
        let ended = ide_core::thread::detach("ending stale ssh masters", move || {
            ide_remote::end_stale(&remote, alone);
        });
        if let Err(unstarted) = ended {
            ide_core::diag::report("ending stale ssh masters", unstarted.error);
        }
        match Listener::start(path, |question| main_soon(move || ask::answer(question))) {
            Ok(listener) => *self.listener.borrow_mut() = Some(listener),
            Err(error) => ide_core::diag::report("listening for ssh's questions", error),
        }
    }

    /// The remote workspace `id` of the server on `target`'s machine known as `server`, its copy below the app's cache
    /// in a folder of that server and id (docs/phase-25.md, E385).
    pub fn of_server(&self, target: Target, server: &str, id: &str) -> Rc<Remote> {
        let short: String = server
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .take(24)
            .collect();
        let short_id: String = id.chars().take(12).collect();
        let base = ide_core::cache_dir()
            .join("remote")
            .join(format!("{short}-{short_id}"))
            .join(target.folder_name());
        self.at(target, base)
    }

    /// A connection to `target`'s machine that belongs to no workspace, as to reach its server, whose password ssh
    /// takes from the keychain where one is kept; it is not open yet.
    pub fn connection_to(&self, target: &Target) -> Arc<Connection> {
        let token = ide_remote::askpass::token();
        self.servers.borrow_mut().insert(token.clone(), target.clone());
        let dir = ide_core::cache_dir();
        let askpass = ide_remote::askpass::environment(&executable(), &askpass_socket(), &token);
        Connection::with_options(
            target.clone(),
            ide_remote::control_path(&dir),
            askpass,
            ssh_host().ssh_options(),
            None,
        )
    }

    /// The machine of a server connection whose ssh asks with `token`.
    pub fn server_by_token(&self, token: &str) -> Option<Target> {
        self.servers.borrow().get(token).cloned()
    }

    /// A new remote workspace on `target`'s machine, with folders of its own below the app's cache.
    pub fn create(&self, target: Target) -> Rc<Remote> {
        let key = ide_remote::askpass::token();
        let base = ide_core::cache_dir()
            .join("remote")
            .join(&key[..16])
            .join(target.folder_name());
        self.at(target, base)
    }

    /// The machine `target` of a stored workspace whose folder on this Mac is `base`.
    pub fn at(&self, target: Target, base: PathBuf) -> Rc<Remote> {
        let remote = Remote::at(target, base, self.shared.clone());
        let mut list = self.list.borrow_mut();
        list.retain(|remote| remote.strong_count() > 0);
        list.push(Rc::downgrade(&remote));
        remote
    }

    /// The remote workspace whose questions come with `token`.
    pub fn by_token(&self, token: &str) -> Option<Rc<Remote>> {
        self.find(|remote| remote.token == token)
    }

    /// The remote workspace `folder` belongs to, if it belongs to one.
    pub fn of_folder(&self, folder: &Path) -> Option<Rc<Remote>> {
        // A list or watcher may hold the folder with its links resolved, such as `/private/var` for `/var`.
        self.find(|remote| folder.starts_with(&remote.base))
            .or_else(|| self.find(|remote| folder.starts_with(remote.real_base.resolve(&remote.base))))
            .or_else(|| {
                // Only a path that names a copy is worth the disk, which most folders asked about are not.
                self.find(|remote| {
                    let name = remote.base.file_name();
                    folder.iter().any(|part| Some(part) == name)
                })?;
                let real = ide_ui_common::disk::real_path(folder);
                self.find(|remote| real.starts_with(remote.real_base.resolve(&remote.base)))
            })
    }

    fn find(&self, wanted: impl Fn(&Remote) -> bool) -> Option<Rc<Remote>> {
        let list = self.list.borrow();
        list.iter().filter_map(Weak::upgrade).find(|remote| wanted(remote))
    }

    /// Asks for a remote workspace's machine in a sheet of `window`, filled with `current`; `done` gets the target and
    /// the password typed, which may be empty.
    pub fn ask(&self, window: &NSWindow, current: Option<&Target>, done: impl FnOnce(Target, String) + 'static) {
        sheet::ask(window, current, &self.shared, done);
    }

    /// Keeps `password` for `target` in the keychain, behind the main thread after a short wait; an empty one forgets
    /// it.
    pub fn keep_password(&self, target: &Target, password: &str) {
        ask::keep_for(&self.shared, target, password);
    }
}

/// The socket this instance of the app hears ssh's questions at, which ssh's environment names.
fn askpass_socket() -> PathBuf {
    ide_remote::askpass::socket_path(&ide_core::cache_dir())
}

fn executable() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}

/// A remote workspace's machine, its connection and its folders on this Mac.
pub struct Remote {
    target: RefCell<Target>,
    connection: RefCell<Arc<Connection>>,
    token: String,
    /// The folder the workspace's tabs and agents start in on this Mac.
    pub base: PathBuf,
    /// `base` with its links resolved, once it is there.
    real_base: ide_ui_common::disk::RealPaths,
    /// The stand-ins of the agent programs installed there.
    bin: PathBuf,
    state: RefCell<State>,
    /// The home folder there, once a look at the machine found it.
    home: RefCell<Option<String>>,
    /// Whether the password from the keychain went to ssh in this opening already, so a wrong one is asked for.
    pub(crate) tried_password: Cell<bool>,
    pub(crate) shared: Rc<Shared>,
    /// The read-only copy of the files there, which `base` holds (E207).
    mirror: Arc<Mutex<Mirror>>,
    /// What writes the copy's files on the server, with the workspace's own queue (E211).
    store: Arc<crate::store::Writes>,
    /// What opens a file of the copy once it came from the server, by the number its fetch answers with.
    waiting: RefCell<Vec<(u64, Opening)>>,
    next_wait: Cell<u64>,
    /// The ports there forwarded to this Mac on the open connection, each with its port here (E216).
    forwards: RefCell<Vec<(u16, u16)>>,
    /// The host's processor and Dango server, as the last look at it found them.
    server: RefCell<ide_remote::server::Found>,
    /// The id the server there shows this workspace to the iPhone by, once it kept the workspace.
    served: RefCell<Option<String>>,
    /// The user chose to restart the outdated server there once nothing runs in it, which the app waits for.
    restart_due: Cell<bool>,
    /// The next look whether it can restart is on its way.
    restart_look: Cell<bool>,
}

type Opening = Box<dyn FnOnce(PathBuf)>;

/// What hears, on any thread, of paths someone else changed in a remote workspace's copy.
pub type WatcherHook = Arc<dyn Fn(&[PathBuf]) + Send + Sync>;

impl Remote {
    fn at(target: Target, base: PathBuf, shared: Rc<Shared>) -> Rc<Remote> {
        let dir = base.parent().map_or_else(|| base.clone(), Path::to_path_buf);
        let bin = dir.join("bin");
        ide_remote::registry::set(&base, Some(&bin));
        let made = base.clone();
        on_disk("making a remote workspace's copy", move || ide_mirror::prepare(&made));
        let token = ide_remote::askpass::token();
        let connection = connection(&target, &base, &bin, &token);
        let mirror = Arc::new(Mutex::new(crate::copy::mirror(&base, &target, &connection, &token)));
        let store = Arc::new(crate::store::Writes::new(mirror.clone()));
        Rc::new(Remote {
            target: RefCell::new(target),
            connection: RefCell::new(connection),
            token,
            base,
            real_base: ide_ui_common::disk::RealPaths::default(),
            bin,
            state: RefCell::new(State::Closed),
            home: RefCell::new(None),
            tried_password: Cell::new(false),
            shared,
            mirror,
            store,
            waiting: RefCell::new(Vec::new()),
            next_wait: Cell::new(0),
            forwards: RefCell::new(Vec::new()),
            server: RefCell::default(),
            served: RefCell::new(None),
            restart_due: Cell::new(false),
            restart_look: Cell::new(false),
        })
    }

    /// Whether `folder` is the workspace's folder on this Mac, also with its links resolved.
    pub fn is_base(&self, folder: &Path) -> bool {
        folder == self.base || folder == self.real_base.resolve(&self.base)
    }

    /// The home folder there, once the connection looked at the machine.
    pub fn home_there(&self) -> Option<String> {
        self.home.borrow().clone()
    }

    /// The machine and folder.
    pub fn target(&self) -> Target {
        self.target.borrow().clone()
    }

    /// Opens the connection unless it is open or opening; one that still closes opens again right after.
    pub fn connect(&self) {
        let connection = self.connection.borrow().clone();
        if matches!(connection.state(), State::Connecting | State::Connected) {
            return;
        }
        self.tried_password.set(false);
        let (token, of) = (self.token.clone(), Arc::downgrade(&connection));
        connection.open(move |state| {
            let (token, of, state) = (token.clone(), of.clone(), state.clone());
            main_soon(move || heard(&token, &of, state));
        });
        self.show(State::Connecting);
    }

    /// Closes the connection, which ends the workspace's terminals and agents.
    pub fn disconnect(&self) {
        self.connection.borrow().close_behind();
        self.show(State::Closed);
    }

    /// Points the workspace at `target` from now on, with a new connection opened.
    pub fn retarget(&self, target: Target) {
        self.disconnect();
        ide_remote::registry::set_there(&self.base, None);
        let connection = connection(&target, &self.base, &self.bin, &self.token);
        let mirror = crate::copy::mirror(&self.base, &target, &connection, &self.token);
        std::mem::replace(&mut *self.mirror.lock_ignoring_poison(), mirror).close();
        *self.connection.borrow_mut() = connection;
        *self.target.borrow_mut() = target;
        self.restart_due.set(false);
        self.home.borrow_mut().take();
        self.connect();
    }

    /// Forgets the workspace: its connection closes and its folders on this Mac go.
    pub fn forget(&self) {
        self.disconnect();
        self.mirror().close();
        ide_remote::registry::set(&self.base, None);
        ide_remote::registry::set_open(&self.base, false);
        if let Some(dir) = self.base.parent() {
            let dir = dir.to_path_buf();
            on_disk("removing a remote workspace's folder", move || ide_mirror::remove(&dir));
        }
    }

    /// The files there may have changed, as `trigger` says: the copy follows them (E210).
    pub fn sync(&self, trigger: Trigger) {
        if self.state() == State::Connected {
            self.mirror().sync(trigger);
        }
    }

    pub fn mirror(&self) -> Mirror {
        self.mirror.lock_ignoring_poison().clone()
    }

    /// Where git runs for the copy: on the server once the user let the workspace run programs there, nowhere before
    /// (E209, E212).
    pub fn git_place(&self) -> ide_git::Where {
        let mirror = self.mirror();
        match mirror.runs_there() {
            Some(true) => ide_git::Where::There(mirror.git_server()),
            _ => ide_git::Where::Waits,
        }
    }

    /// Git on the server of the copy the workspace has whenever it runs, refusing until the user let the workspace run
    /// programs there (E209), for what outlives a moment such as an agent session's checkpoints (phase 16 stage 7a).
    pub fn current_git_server(&self) -> Arc<dyn ide_git::Server> {
        Arc::new(crate::store::CurrentGit(self.mirror.clone()))
    }

    /// Asks the user whether the workspace may run programs on its server (E209).
    pub fn ask_run_there(self: &Rc<Self>) {
        crate::copy::ask_run_there(self);
    }

    /// What writes the files of the copy on the server, as saving, the file list and replacing do (E211).
    pub fn store(&self) -> Arc<dyn ide_document::Store> {
        self.store.clone()
    }

    /// What tells the copy, from any thread, that someone else changed paths in it, as the app's watcher sees them;
    /// it reaches the copy the workspace has then, also after `retarget`.
    pub fn watcher_hook(&self) -> WatcherHook {
        let mirror = self.mirror.clone();
        Arc::new(move |paths| mirror.lock_ignoring_poison().changed_here(paths))
    }

    /// `path` as the copy names it, for a path an agent, a diff, a link or a shell (OSC 7) gave from there (E214): one
    /// of the copy as it is, a relative one in the workspace's folder; `None` for a path outside the folder there,
    /// which no file of this Mac stands for (E209).
    pub fn here(&self, path: &Path) -> Option<PathBuf> {
        if path.starts_with(&self.base) {
            return Some(path.to_path_buf());
        }
        if path.is_relative() {
            return ide_remote::path_map::PathMap::new(&self.base, "/").to_here(&Path::new("/").join(path));
        }
        ide_remote::registry::path_map(&self.base)?.to_here(path)
    }

    /// Opens `path` from there or of the copy with `open`, given the path in the copy (E214); a file the copy left
    /// out, such as an ignored or a large one, comes from the server first (E210). Whether `path` is in the folder
    /// at all.
    pub fn open_in_copy(&self, path: &Path, open: impl FnOnce(PathBuf) + 'static) -> bool {
        let Some(here) = self.here(path) else {
            return false;
        };
        if here == self.base || self.state() != State::Connected {
            open(here);
            return true;
        }
        let id = self.next_wait.get() + 1;
        self.next_wait.set(id);
        self.waiting.borrow_mut().push((id, Box::new(open)));
        let (token, wanted, missing) = (self.token.clone(), here.clone(), here.clone());
        let asked = ide_ui_common::disk::asked(
            &ide_core::lane::READS,
            "looking for a file of a remote copy",
            move || wanted.exists().then_some(wanted),
            move |there| {
                let Some(remote) = remotes_host().by_token(&token) else {
                    return;
                };
                match there {
                    Some(there) => remote.fetched(id, there),
                    None => remote.fetch(id, missing),
                }
            },
        );
        if !asked {
            self.fetched(id, here);
        }
        true
    }

    /// Fetches `here` of the copy from the server for the opening `id` that waits for it.
    fn fetch(&self, id: u64, here: PathBuf) {
        let (mirror, token, wanted) = (self.mirror(), self.token.clone(), here.clone());
        let fetched = ide_core::thread::detach("fetching a file of a remote copy", move || {
            if let Err(error) = mirror.fetch(&wanted) {
                ide_core::diag::report("fetching a file of a remote copy", error);
            }
            main_soon(move || {
                if let Some(remote) = remotes_host().by_token(&token) {
                    remote.fetched(id, wanted);
                }
            });
        });
        if fetched.is_err() {
            self.fetched(id, here);
        }
    }

    fn fetched(&self, id: u64, here: PathBuf) {
        let open = {
            let mut waiting = self.waiting.borrow_mut();
            let at = waiting.iter().position(|(wanted, _)| *wanted == id);
            at.map(|at| waiting.remove(at).1)
        };
        if let Some(open) = open {
            open(here);
        }
    }

    /// Where its connection is.
    pub fn state(&self) -> State {
        self.state.borrow().clone()
    }

    /// Where a shell of the workspace is, as titles show it: `account:folder` with the folder its shell reported
    /// last, else the workspace's own, `~` standing for the home folder there.
    pub fn place(&self, reported: Option<&Path>) -> String {
        let target = self.target.borrow();
        let folder = match reported {
            Some(folder) => from_home(&folder.to_string_lossy(), self.home.borrow().as_deref()),
            None if target.folder.is_empty() => "~".to_string(),
            None => target.folder.clone(),
        };
        format!("{}:{folder}", target.account())
    }

    /// The program of a terminal of the workspace and its arguments: a local shell that waits for the connection, then
    /// `command` there, such as the login shell with the shell integration.
    pub fn terminal_program(&self, command: &str) -> (PathBuf, Vec<String>) {
        let waiting = tf("Verbinde mit {} …", &[&self.target.borrow().account()]);
        let connection = self.connection.borrow();
        connection.terminal_program(command, &waiting, &executable(), &self.bin)
    }

    /// The connection the workspace has now, for a program the app runs there over its master, such as a debug adapter
    /// (E216).
    pub fn connection(&self) -> Arc<Connection> {
        self.connection.borrow().clone()
    }

    /// The machine was looked at, with `home` as the home folder there.
    fn found(&self, home: Option<String>) {
        let there = home.as_deref().map(|home| self.target().folder_in(home));
        ide_remote::registry::set_there(&self.base, there.as_deref().map(Path::new));
        *self.home.borrow_mut() = home;
        ide_remote::registry::set_open(&self.base, self.connection.borrow().state() == State::Connected);
    }

    fn show(&self, state: State) {
        if state != State::Connected {
            ide_remote::registry::set_open(&self.base, false);
            self.forwards_ended();
        }
        *self.state.borrow_mut() = state;
        events_host().changed();
    }
}

/// Runs `work` on the disk's lane and waits for it at most [`DISK_WAIT`], as the first tab starts in what it makes; a
/// failure is reported as `doing`.
fn on_disk(doing: &'static str, work: impl FnOnce() -> std::io::Result<()> + Send + 'static) {
    let run = move || {
        if let Err(error) = work() {
            ide_core::diag::report(doing, error);
        }
    };
    if DISK.ask_within(DISK_WAIT, run).is_err() {
        ide_core::diag::report(doing, "the disk's lane refused");
    }
}

/// The connection to `target` with its socket in the folder of all remote workspaces, its questions asked for `token`,
/// and the forward its terminals and stand-ins read in `bin`.
fn connection(target: &Target, base: &Path, bin: &Path, token: &str) -> Arc<Connection> {
    // Above the workspace's own folder, whose name would push the socket's path past the 104-byte Unix socket limit
    // (Tapa's R25).
    let dir = base.ancestors().nth(2).unwrap_or(base);
    let askpass = ide_remote::askpass::environment(&executable(), &askpass_socket(), token);
    let connection = Connection::with_options(
        target.clone(),
        ide_remote::control_path(dir),
        askpass,
        ssh_host().ssh_options(),
        Some(base.to_path_buf()),
    );
    let (forward, bin) = (connection.forward(), bin.to_path_buf());
    on_disk("writing a remote workspace's forward", move || forward.save(&bin));
    connection
}

/// `folder` there with `~` for the `home` folder there.
fn from_home(folder: &str, home: Option<&str>) -> String {
    let Some(home) = home
        .map(|home| home.trim_end_matches('/'))
        .filter(|home| !home.is_empty())
    else {
        return folder.to_string();
    };
    match folder.strip_prefix(home) {
        Some("" | "/") => "~".to_string(),
        Some(rest) if rest.starts_with('/') => format!("~{rest}"),
        _ => folder.to_string(),
    }
}

/// The connection `of` the workspace with `token` said it is `state`, which is news only while it still is: the user may
/// have closed it, or pointed the workspace elsewhere, before the main thread got here.
fn heard(token: &str, of: &std::sync::Weak<Connection>, state: State) {
    let current = remotes_host().by_token(token).is_some_and(|remote| {
        let connection = remote.connection.borrow();
        std::ptr::eq(Arc::as_ptr(&connection), of.as_ptr()) && connection.state() == state
    });
    if current {
        changed(token, state);
    }
}

/// The connection of the workspace with `token` is now `state`.
fn changed(token: &str, state: State) {
    let Some(remote) = remotes_host().by_token(token) else {
        return;
    };
    remote.show(state.clone());
    if state != State::Connected {
        remote.mirror().close();
    }
    match state {
        State::Connected => {
            find_agents(&remote);
            remote.mirror().sync(Trigger::Connected);
        }
        State::Failed(message) => report(
            &remote,
            &tf("Verbindung zu {} fehlgeschlagen", &[&remote.target().account()]),
            &message,
        ),
        State::Disconnected(message) => report(
            &remote,
            &tf("Verbindung zu {} getrennt", &[&remote.target().account()]),
            &message,
        ),
        State::Closed | State::Connecting => {}
    }
}

/// Looks for the agent programs there and writes their stand-ins, so that the agent menu offers them.
fn find_agents(remote: &Rc<Remote>) {
    let connection = remote.connection.borrow().clone();
    let bin = remote.bin.clone();
    let token = remote.token.clone();
    let app = executable();
    ide_core::thread::detach_or_run("finding agents there", move || {
        let probe = connection.probe(&AGENTS);
        if let Err(error) = ide_remote::stand_in::write(&bin, &app, &connection.forward(), &probe.installed) {
            ide_core::diag::report("writing a remote workspace's stand-ins", error);
        }
        main_soon(move || {
            let remote = remotes_host().by_token(&token);
            if let Some(remote) = &remote {
                remote.found(probe.home);
                remote.found_server(probe.server);
            }
            events_host().changed();
            if let Some(remote) = remote {
                events_host().resume(&remote);
            }
        });
    });
}

/// Tells about the end of the connection in the window of the workspace, offering to connect again.
fn report(remote: &Rc<Remote>, message: &str, detail: &str) {
    if events_host().is_quitting() {
        return;
    }
    let Some(window) = windows_host().window_of(&remote.base) else {
        return;
    };
    let weak = Rc::downgrade(remote);
    Alert::new(window.mtm(), message)
        .warning()
        .informative(detail)
        .button(t("Neu verbinden"), Role::Plain)
        .button(t("Schließen"), Role::CancelOnEscape)
        .sheet(&window, move |response| {
            if ide_ui_common::alert::first(response)
                && let Some(remote) = weak.upgrade()
            {
                remote.connect();
            }
        });
}

#[cfg(test)]
mod tests;
