//! The app's connection to its server (docs/phase-22.md, E287): found at launch or started from the server app in the
//! bundle, followed while it runs, and found again after it restarted or crashed. The app works without it; what the
//! server holds is reached only once it is connected.

use ide_core::explain::Explained;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_server::handover::Ask;
use ide_server::{Client, ConnectError};
use ide_session::SessionId;
use ide_wire::{Call, ClientKind, Reply, Status};
use objc2_app_kit::{NSWorkspace, NSWorkspaceOpenConfiguration};
use objc2_foundation::{NSBundle, NSDictionary, NSString, NSURL};
use objc2_service_management::{SMAppService, SMAppServiceStatus};

use crate::context::AppContext;
use crate::leitstand::Back;
use crate::leitstand::remote::is_factory;
use crate::server_agents::Backoff;

/// How long a server the app started may take until it answers; a Mac busy at login takes more than ten seconds,
/// and tabs opened after the app gave up run without the server.
const STARTUP: Duration = Duration::from_secs(30);
/// How often the app looks for the server while it waits for one.
const RETRY: Duration = Duration::from_millis(200);
/// How long the server may take for a call.
const ASK: Duration = Duration::from_secs(5);
/// How long a quitting self-test app waits for its server to agree to end.
const QUIT: Duration = Duration::from_secs(2);

/// The notification the app posts when the server's state changed, for the settings' server page.
pub(crate) const CHANGED: &str = "IDEServerChanged";

/// The connection and what the server said last.
#[derive(Default)]
pub(crate) struct Link {
    client: RefCell<Option<Arc<Client>>>,
    status: RefCell<Option<Status>>,
    fronts: Arc<crate::server_terminal::Fronts>,
    /// The first look for the server at launch is over, connected or not.
    settled: Cell<bool>,
    /// What waits for that, such as the terminals the window restores.
    waiting: RefCell<Vec<Waiting>>,
    /// A self-test's server goes on when its app quits.
    keep: Cell<bool>,
    /// The network listener and the paired devices, as the server reported them last.
    network: RefCell<Option<network::Network>>,
    /// The user was asked to restart a server of an older build, and the app waits for it if they chose so.
    restart_due: Cell<bool>,
    /// Why the last look found no server to talk to, when more went wrong than none running.
    failure: RefCell<Option<Explained>>,
    /// A server of 1.0.48 still runs, with the status kept here, and nothing in it is reached until it restarted.
    older: Cell<bool>,
    /// The server that runs speaks no protocol of this app, so one of the two has to be updated.
    mismatch: Cell<bool>,
    /// Counts the connections, so the end of one the app already gave up on leaves the next alone.
    generation: Cell<u64>,
    /// A look for the server is under way.
    looking: Cell<bool>,
    reconnects: Reconnects,
}

/// When the server is looked for again after its connection ended.
#[derive(Default)]
struct Reconnects {
    /// When the connection was made.
    since: Cell<Option<Instant>>,
    backoff: RefCell<Backoff>,
    /// The generation whose pause runs.
    pausing: Cell<Option<u64>>,
}

impl Reconnects {
    /// The pause after the connection before `generation` ended, while a session on it was still `joining` or not.
    fn pause(&self, generation: u64, joining: bool) -> Duration {
        let up = self.since.take().map_or(Duration::ZERO, |since| since.elapsed());
        self.pausing.set(Some(generation));
        let mut backoff = self.backoff.take().after(up, joining);
        let pause = backoff.next();
        self.backoff.replace(backoff);
        pause
    }

    /// Whether the pause of `generation` ended without another look cutting it short.
    fn is_due(&self, generation: u64) -> bool {
        let due = self.pausing.get() == Some(generation);
        if due {
            self.pausing.set(None);
        }
        due
    }
}

impl Link {
    /// The server's state as it reported it last, while one answers.
    pub(crate) fn status(&self) -> Option<Status> {
        self.status.borrow().clone()
    }

    /// Why the last look found no server to talk to, when more went wrong than none running.
    pub(crate) fn failure(&self) -> Option<Explained> {
        self.failure.borrow().clone()
    }

    /// Why nothing is reached of the server that runs, where it has to restart first after an update or one of the two
    /// is too old for the other.
    pub(crate) fn outdated(&self) -> Option<Explained> {
        self.failure().filter(|_| self.older.get() || self.mismatch.get())
    }

    pub(crate) fn client(&self) -> Option<Arc<Client>> {
        self.client.borrow().clone()
    }

    /// The network listener and the paired devices, while connected.
    pub(crate) fn network(&self) -> Option<network::Network> {
        self.network.borrow().clone()
    }

    pub(crate) fn fronts(&self) -> Arc<crate::server_terminal::Fronts> {
        Arc::clone(&self.fronts)
    }
}

type Waiting = Box<dyn FnOnce(&AppContext)>;

/// Runs `then` once the first look for the server at launch is over, so a terminal starts in the server when there is
/// one rather than in the app.
pub(crate) fn when_settled(cx: &AppContext, then: impl FnOnce(&AppContext) + 'static) {
    if cx.server().settled.get() {
        then(cx);
    } else {
        cx.server().waiting.borrow_mut().push(Box::new(then));
    }
}

fn settle(cx: &AppContext) {
    cx.server().settled.set(true);
    let waiting = std::mem::take(&mut *cx.server().waiting.borrow_mut());
    for then in waiting {
        then(cx);
    }
}

/// Connects at launch, starting the server app when none answers.
pub(crate) fn launched(cx: &AppContext) {
    connect(cx.back(), true);
    crate::server_agents::watch_health(cx);
}

/// What the quitting app does about its server: a self-test's server ends with its app, so no run leaves one behind;
/// otherwise nothing, the server going on (E287).
pub(crate) fn ending_with_app(cx: &AppContext) -> Box<dyn FnOnce() + Send> {
    cx.server().fronts().leave();
    let selftest = std::env::var_os(ide_server::HOME_VAR).is_some() && !cx.server().keep.get();
    match cx.server().client().filter(|_| selftest) {
        Some(client) => Box::new(move || {
            let _ = client.call(Call::Shutdown, QUIT);
        }),
        None => Box::new(|| {}),
    }
}

/// Asks the server to restart, as the settings' button does.
pub(crate) fn restart(cx: &AppContext) {
    if cx.server().older.get() {
        return update::end_older(cx, Ask::Restart);
    }
    call(cx, Call::Restart { if_idle: false });
}

/// Asks the server to quit, as the settings' button does; running work ends with it.
pub(crate) fn quit(cx: &AppContext) {
    if cx.server().older.get() {
        return update::end_older(cx, Ask::Shutdown);
    }
    call(cx, Call::Shutdown);
}

fn call(cx: &AppContext, call: Call) {
    if let Some(client) = cx.server().client.borrow().clone() {
        off_main(move || {
            let _ = client.call(call, ASK);
        });
    }
}

pub(crate) fn off_main(f: impl FnOnce() + Send + 'static) {
    if let Err(error) = ide_ui_common::util::spawn("server-call", f) {
        ide_core::diag::report("server", format!("cannot ask the server: {}", error.0));
    }
}

fn connect(back: Back, start: bool) {
    let _ = back.with(|cx| {
        cx.server().looking.set(true);
        cx.server().reconnects.pausing.set(None);
    });
    let spawned = ide_ui_common::util::spawn("server-connect", move || look(back, start, Older::Replace));
    if let Err(error) = spawned {
        ide_core::diag::report("server", format!("cannot look for the server: {}", error.0));
    }
}

/// What a look does with a server of an older build it finds, as an update or a rebuild leaves one running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Older {
    /// Restarts it from the new one first when [`update::restarts_at_once`] says so.
    Replace,
    Keep,
}

/// Finds the server, starting it if `start` and none answers, and doing with an older one what `older` says.
fn look(back: Back, start: bool, older: Older) {
    let endpoint = ide_server::endpoint();
    let mut client = Client::connect(&endpoint, ClientKind::Mac, ide_product::VERSION);
    let missing =
        |client: &Result<Client, ConnectError>| client.as_ref().is_err_and(|error| !error.is_of_another_version());
    // A build without the server app in its bundle, as `cargo run`, has none to wait for.
    if missing(&client) && start && server_app().is_some() {
        ide_core::main_thread::main_soon(start_server);
        let deadline = std::time::Instant::now() + STARTUP;
        while missing(&client) && std::time::Instant::now() < deadline {
            std::thread::sleep(RETRY);
            client = Client::connect(&endpoint, ClientKind::Mac, ide_product::VERSION);
        }
    }
    if missing(&client) && start && server_app().is_none() && serve_here() {
        client = Client::connect(&endpoint, ClientKind::Mac, ide_product::VERSION);
    }
    let client = match client {
        Ok(client) => client,
        Err(ConnectError::Older(status)) => return update::found_older(back, start, older, *status),
        Err(error) => return not_connected(back, &error),
    };
    let mut status = status_of(&client);
    if older == Older::Replace
        && let Some(old) = status.as_ref()
        && is_stale(old)
        && update::restarts_at_once(old)
    {
        let pid = old.pid;
        match update::at_once(&client) {
            Ok(()) => {
                drop(client);
                return replaced(back, start, pid);
            }
            // Work began since, so the user is asked about what runs now.
            Err(Some(now)) => status = Some(*now),
            Err(None) => {}
        }
    }
    ide_core::main_thread::main_soon(move || {
        back.with(|cx| connected(cx, client, status));
    });
}

/// Serves in this process when the build has no server app to start, as `cargo run`, so the workspaces still have
/// their server (E384); the endpoint's lock keeps it the only one of this data folder, the state file the same.
fn serve_here() -> bool {
    let Ok(listening) = ide_server::endpoint().listen() else {
        return false;
    };
    ide_server::keep_data_private();
    let hub = ide_server::Hub::new(ide_product::VERSION, |_| {});
    hub.keep_tabs(ide_server::state_file());
    match ide_server::serve(listening, hub) {
        Ok(()) => true,
        Err(error) => {
            ide_core::diag::report("server", format!("cannot serve in the app: {error}"));
            false
        }
    }
}

/// Notes why the look found no server to talk to, for the log and, unless none was running, the settings.
fn not_connected(back: Back, error: &ConnectError) {
    ide_core::diag::report("server", format!("no server to connect to: {error}"));
    let failure = (!matches!(error, ConnectError::Unreachable(_))).then(|| Explained::of(error));
    let mismatch = error.is_of_another_version().then(|| Explained::of(error));
    ide_core::main_thread::main_soon(move || {
        let _ = back.with(|cx| {
            cx.server().looking.set(false);
            cx.server().older.set(false);
            cx.server().mismatch.set(mismatch.is_some());
            *cx.server().status.borrow_mut() = None;
            *cx.server().failure.borrow_mut() = failure;
            changed();
            settle(cx);
            crate::server_agents::unreachable(cx, mismatch);
        });
    });
}

/// Connects to the server that follows the one of process `old` once that answers; the old one answers for a moment
/// after agreeing to restart, and connecting to it would ask the user about the outdated server again.
fn replaced(back: Back, start: bool, old: u32) {
    let endpoint = ide_server::endpoint();
    let deadline = std::time::Instant::now() + STARTUP;
    while std::time::Instant::now() < deadline {
        std::thread::sleep(RETRY);
        let Ok(client) = Client::connect(&endpoint, ClientKind::Mac, ide_product::VERSION) else {
            continue;
        };
        if let Some(status) = status_of(&client).filter(|status| status.pid != old) {
            ide_core::main_thread::main_soon(move || {
                back.with(|cx| connected(cx, client, Some(status)));
            });
            return;
        }
    }
    look(back, start, Older::Keep);
}

fn status_of(client: &Client) -> Option<Status> {
    match client.call(Call::Status, ASK) {
        Ok(Reply::Status(status)) => Some(status),
        _ => None,
    }
}

/// Whether the server runs an executable other than the one in this app's bundle.
fn is_stale(status: &Status) -> bool {
    let Some(app) = server_app() else { return false };
    let Some(name) = NSBundle::bundleWithPath(&NSString::from_str(&app.to_string_lossy()))
        .and_then(|bundle| bundle.executablePath())
    else {
        return false;
    };
    let stamp = ide_server::build_stamp(std::path::Path::new(&name.to_string()));
    !stamp.is_empty() && !status.build.is_empty() && stamp != status.build
}

/// What carries out the questions of the server's add-on `addon`, `None` for one this build does not know.
fn taker(addon: &str) -> Option<fn(&AppContext, ide_server::Question)> {
    match addon {
        ide_wire::capability::WINDOW => Some(crate::server_agents::asked),
        ide_wire::capability::ORDERS => Some(crate::leitstand::remote::asked),
        ide_wire::capability::PHONE => Some(crate::companion::server::asked),
        _ => None,
    }
}

/// Tells the server that this app has no answer to `question`.
fn unanswered(cx: &AppContext, question: ide_server::Question) {
    if let Some(client) = cx.server().client() {
        off_main(move || client.answer(&question, None));
    }
}

/// The connected server told that one of its lists changed.
fn listed(cx: &AppContext, news: &ide_wire::Event) {
    match news {
        ide_wire::Event::SessionsChanged { revision } => crate::server_agents::sessions_changed(cx, *revision),
        _ => network::refresh(cx),
    }
}

fn connected(cx: &AppContext, client: Client, status: Option<Status>) {
    let back = cx.back();
    let fronts = cx.server().fronts();
    let generation = cx.server().generation.get() + 1;
    cx.server().generation.set(generation);
    cx.server().looking.set(false);
    cx.server().reconnects.since.set(Some(Instant::now()));
    client.on_event(move |event| {
        if crate::leitstand::remote::on_event(&back, event.as_ref()) {
            return;
        }
        match &event {
            Some(ide_wire::Event::TerminalFront {
                id,
                front,
                password,
                pid,
            }) => {
                fronts.heard(*id, front.clone(), *password, *pid);
                return;
            }
            Some(ide_wire::Event::TerminalEnded { id, .. }) => fronts.ended(*id),
            Some(ide_wire::Event::SessionFed { id }) => {
                let (back, id) = (back.clone(), *id);
                ide_core::main_thread::main_soon(move || {
                    back.with(|cx| match SessionId::new(id) {
                        session if is_factory(session) => crate::server_agents::factory_fed(cx, session),
                        _ => crate::server_agents::fed(cx, id),
                    });
                });
                return;
            }
            Some(news @ (ide_wire::Event::SessionsChanged { .. } | ide_wire::Event::DevicesChanged { .. })) => {
                let (back, news) = (back.clone(), news.clone());
                ide_core::main_thread::main_soon(move || {
                    back.with(|cx| {
                        if cx.server().generation.get() == generation {
                            listed(cx, &news);
                        }
                    });
                });
                return;
            }
            // No view of the app keeps the list of the terminals.
            Some(ide_wire::Event::TerminalsChanged { .. }) => return,
            _ => {}
        }
        let back = back.clone();
        let ended = event.is_none();
        ide_core::main_thread::main_soon(move || {
            back.with(|cx| {
                if ended {
                    if cx.server().generation.get() == generation {
                        dropped(cx);
                    }
                } else if !crate::companion::server::heard(cx, event.as_ref())
                    && !crate::server_workspaces::heard(cx, event.as_ref())
                    && !crate::server_tabs::heard(cx, event.as_ref())
                {
                    refresh(cx);
                }
            });
        });
    });
    let back = cx.back();
    client.on_question(move |question| {
        let back = back.clone();
        ide_core::main_thread::main_soon(move || {
            back.with(|cx| match taker(&question.addon) {
                Some(asked) => asked(cx, question),
                None => unanswered(cx, question),
            });
        });
    });
    let client = Arc::new(client);
    crate::server_agents::follow_health(cx, &client, |cx, client| {
        if cx.server().client().is_some_and(|now| Arc::ptr_eq(&now, &client)) {
            ide_core::diag::report("server", "the server stopped answering");
            dropped(cx);
        }
    });
    crate::ci_rules::tell_aside(Arc::clone(&client));
    *cx.server().client.borrow_mut() = Some(client);
    *cx.server().failure.borrow_mut() = None;
    cx.server().older.set(false);
    cx.server().mismatch.set(false);
    match status.as_ref().filter(|status| is_stale(status)) {
        Some(stale) => update::ask(cx, stale),
        None => cx.server().restart_due.set(false),
    }
    *cx.server().status.borrow_mut() = status;
    changed();
    network::refresh(cx);
    settle(cx);
    crate::leitstand::remote::connected(cx);
    crate::companion::server::connected(cx);
    crate::server_workspaces::connected(cx);
    crate::server_agents::connected(cx);
    crate::server_tabs::connected(cx);
}

/// The connection to the server ended, or stopped answering (E434): the app lets it go, tells what depends on it and
/// looks for the server again after a pause, which grows while the connections keep ending soon (E425).
fn dropped(cx: &AppContext) {
    let generation = cx.server().generation.get() + 1;
    cx.server().generation.set(generation);
    let pause = (cx.server().reconnects).pause(generation, crate::server_agents::joining_own(cx));
    *cx.server().client.borrow_mut() = None;
    *cx.server().status.borrow_mut() = None;
    *cx.server().network.borrow_mut() = None;
    changed();
    crate::leitstand::remote::lost(cx);
    crate::companion::server::disconnected(cx);
    crate::server_workspaces::disconnected(cx);
    crate::server_agents::disconnected(cx);
    let back = cx.back();
    ide_core::main_thread::main_after(pause, move || {
        back.with(|cx| {
            if cx.server().reconnects.is_due(generation) {
                retry(cx);
            }
        });
    });
}

/// Looks for the server again where no connection is open and no look runs, as the user asks for it; one that has to
/// restart first is asked by [`update`] alone.
pub(crate) fn retry(cx: &AppContext) {
    if cx.server().client().is_none() && !cx.server().looking.get() && !cx.server().older.get() {
        connect(cx.back(), true);
    }
}

/// [`retry`] once no pause runs, as the tabs on the server's sessions wait for it.
pub(crate) fn retry_after_pause(cx: &AppContext) {
    if cx.server().reconnects.pausing.get().is_none() {
        retry(cx);
    }
}

/// Reads the server's state anew, off the main thread.
fn refresh(cx: &AppContext) {
    let Some(client) = cx.server().client.borrow().clone() else {
        return;
    };
    let back = cx.back();
    off_main(move || {
        let status = status_of(&client);
        ide_core::main_thread::main_soon(move || {
            back.with(|cx| {
                *cx.server().status.borrow_mut() = status;
                changed();
                network::refresh(cx);
            });
        });
    });
}

fn changed() {
    let center = objc2_foundation::NSNotificationCenter::defaultCenter();
    // SAFETY: Posting a notification without an object or user info has no preconditions.
    unsafe { center.postNotificationName_object(&NSString::from_str(CHANGED), None) };
}

/// Whether this app's bundle has the server app, so the server can run what outlives the app.
pub(crate) fn has_server_app() -> bool {
    server_app().is_some()
}

/// The server app inside this app's bundle, which xtask names after the app's variant: `Dango Debug.app` holds
/// `Contents/Library/LoginItems/Dango Server Debug.app`.
fn server_app() -> Option<PathBuf> {
    let bundle = PathBuf::from(NSBundle::mainBundle().bundlePath().to_string());
    let stem = bundle.file_stem()?.to_string_lossy().into_owned();
    let variant = stem.strip_prefix(ide_product::NAME)?;
    let server = bundle.join(format!(
        "Contents/Library/LoginItems/{} Server{variant}.app",
        ide_product::NAME
    ));
    server.exists().then_some(server)
}

/// Where an instrumented build writes its coverage profile.
const PROFILE_VAR: &str = "LLVM_PROFILE_FILE";

/// Opens the server app, handing a self-test's home folder on, so the server keeps to the same data as the app.
fn start_server() {
    let Some(app) = server_app() else {
        return;
    };
    let Some(_mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let url = NSURL::fileURLWithPath(&NSString::from_str(&app.to_string_lossy()));
    let configuration = NSWorkspaceOpenConfiguration::configuration();
    configuration.setActivates(false);
    if let Some(home) = std::env::var_os(ide_server::HOME_VAR) {
        // Self-tests running side by side each need their own server; macOS would hand them the one running.
        configuration.setCreatesNewApplicationInstance(true);
        // launchd starts the server without the app's environment, so a coverage run's profile path goes along too.
        let mut pairs = vec![(ide_server::HOME_VAR, home)];
        pairs.extend(std::env::var_os(PROFILE_VAR).map(|file| (PROFILE_VAR, file)));
        let keys: Vec<_> = pairs.iter().map(|(key, _)| NSString::from_str(key)).collect();
        let values: Vec<_> = pairs
            .iter()
            .map(|(_, value)| NSString::from_str(&value.to_string_lossy()))
            .collect();
        let keys: Vec<&NSString> = keys.iter().map(|key| &**key).collect();
        let values: Vec<&NSString> = values.iter().map(|value| &**value).collect();
        configuration.setEnvironment(&NSDictionary::from_slices(&keys, &values));
    }
    NSWorkspace::sharedWorkspace().openApplicationAtURL_configuration_completionHandler(&url, &configuration, None);
}

/// The login item of this build's server app, which `SMAppService` knows by the server app's bundle id.
fn login_item() -> Option<objc2::rc::Retained<SMAppService>> {
    let app = server_app()?;
    let bundle = NSBundle::bundleWithPath(&NSString::from_str(&app.to_string_lossy()))?;
    let id = bundle.bundleIdentifier()?;
    // SAFETY: Any bundle id is a valid identifier; an unknown one yields a service whose status says so.
    Some(unsafe { SMAppService::loginItemServiceWithIdentifier(&id) })
}

pub(crate) fn starts_at_login() -> bool {
    login_item().is_some_and(|service| {
        // SAFETY: Reading a service's status has no preconditions.
        let status = unsafe { service.status() };
        status == SMAppServiceStatus::Enabled
    })
}

/// Lets the server start when the user logs in, or no longer; turning it off ends a running server, as macOS ends a
/// login item it no longer knows, so the caller asks first when work runs.
pub(crate) fn set_starts_at_login(on: bool) -> Result<(), Explained> {
    let service =
        login_item().ok_or_else(|| Explained(splat_i18n::t("Die Server-App fehlt im Programmpaket.").to_owned()))?;
    // SAFETY: Registering and unregistering a login item of this app's own bundle has no preconditions.
    let result = unsafe {
        if on {
            service.registerAndReturnError()
        } else {
            service.unregisterAndReturnError()
        }
    };
    // SAFETY: Reading a service's status has no preconditions.
    let denied = on && unsafe { service.status() } == SMAppServiceStatus::RequiresApproval;
    let refused = result.as_ref().err().is_some_and(|error| refused_by_user(error));
    if denied || (on && refused) {
        // SAFETY: Opening System Settings at the login items has no preconditions.
        unsafe { SMAppService::openSystemSettingsLoginItems() };
        return Err(Explained(splat_i18n::tf(
            "macOS lässt {} nicht im Hintergrund laufen. Erlaube es in den Systemeinstellungen unter Allgemein > Anmeldeobjekte & Erweiterungen und schalte die Option dann wieder ein.",
            &[ide_product::NAME],
        )));
    }
    result.map_err(|error| Explained(error.localizedDescription().to_string()))
}

/// Whether macOS turned a login item down because the user does not let the app run in the background; it answers
/// EPERM then rather than `kSMErrorLaunchDeniedByUser`.
fn refused_by_user(error: &objc2_foundation::NSError) -> bool {
    // SAFETY: The constant is an immutable string Foundation defines for the process's lifetime.
    let posix = unsafe { objc2_foundation::NSPOSIXErrorDomain };
    let code = error.code();
    (code == libc::EPERM as isize && *error.domain() == *posix)
        || isize::try_from(objc2_service_management::kSMErrorLaunchDeniedByUser) == Ok(code)
}

pub(crate) mod network;
mod update;

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;

    #[test]
    fn only_the_add_ons_the_app_knows_are_carried_out() {
        use ide_wire::capability::{ORDERS, PHONE, WINDOW};
        assert!([ORDERS, PHONE, WINDOW].iter().all(|addon| taker(addon).is_some()));
        assert!(taker("holograms").is_none(), "a newer server's goes to no handler");
    }

    #[test]
    fn a_link_before_the_server_connected_knows_nothing_of_it() {
        let link = Link::default();
        assert!(link.client().is_none());
        assert!(link.status().is_none());
        assert!(link.network().is_none());
        assert!(
            Arc::ptr_eq(&link.fronts(), &link.fronts()),
            "every terminal shares the fronts"
        );
    }

    #[test]
    fn the_server_is_looked_for_further_apart_while_its_connections_keep_ending_soon() {
        let reconnects = Reconnects::default();
        let pauses: Vec<u64> = (0..3)
            .map(|generation| {
                reconnects.since.set(Some(Instant::now()));
                let pause = reconnects.pause(generation, false).as_secs();
                assert!(reconnects.is_due(generation));
                pause
            })
            .collect();
        assert_eq!(pauses, [1, 2, 4], "a new connection alone does not start them anew");
        reconnects.pause(4, false);
        reconnects.pausing.set(None);
        assert!(!reconnects.is_due(4), "a look the user asked for cut it short");
        reconnects.pause(5, false);
        assert!(!reconnects.is_due(4) && reconnects.is_due(5));
    }

    #[test]
    fn a_test_binary_outside_a_bundle_has_no_server_app_to_start_or_log_in() {
        assert!(!has_server_app());
        let status = Status {
            build: "other".into(),
            ..Status::default()
        };
        assert!(!is_stale(&status), "without a server app no server is stale");
        start_server();
        assert!(!starts_at_login());
        assert!(set_starts_at_login(true).is_err());
    }

    #[test]
    fn what_waits_for_the_first_look_runs_once_it_is_over_and_later_at_once() {
        let cx = AppContext::default();
        let ran = Rc::new(Cell::new(0));
        let counted = Rc::clone(&ran);
        when_settled(&cx, move |_| counted.set(counted.get() + 1));
        assert_eq!(ran.get(), 0, "the look is not over");
        settle(&cx);
        assert_eq!(ran.get(), 1);
        let counted = Rc::clone(&ran);
        when_settled(&cx, move |_| counted.set(counted.get() + 1));
        assert_eq!(ran.get(), 2, "after the look it runs at once");
        settle(&cx);
        assert_eq!(ran.get(), 2, "each runs once");
    }

    #[test]
    fn without_a_connection_asking_the_server_does_nothing_and_the_app_leaves_it_running() {
        let cx = AppContext::default();
        restart(&cx);
        quit(&cx);
        assert!(cx.server().failure().is_none());
        ending_with_app(&cx)();
        assert!(cx.server().client().is_none());
    }
}
