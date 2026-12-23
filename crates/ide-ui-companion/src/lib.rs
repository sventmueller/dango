//! The Mac's side of the iPhone companion: a moment after the workspaces or their sessions change, the Mac writes what
//! it has open as one record of the shared CloudKit container, whose subscription pushes it to the iPhone. Its agent
//! threads go as records of their own (`threads`), and the iPhone's commands come back the same way (`commands`). The
//! app answers what only it knows through its [`Host`].

mod accounts;
mod alerts;
mod answer;
mod awake;
#[cfg(feature = "checkpoints")]
mod changes;
mod commands;
pub mod diff;
mod fetch;
mod files;
mod git;
mod host;
mod live;
mod notices;
#[cfg(feature = "selftest")]
pub mod probe;
mod report;
mod settle;
mod snapshot;
mod store;
mod terminal;
#[cfg(test)]
mod testing;
mod threads;
mod view;
mod viewers;

pub use answer::{Answer, Failed, Off};
pub use commands::{find_tab, find_workspace, latency, no_workspace, not_trusted, pushed};
pub use git::{At, outside, stale};
pub use host::{
    AccountsHost, ExtrasHost, Host, KeptAccounts, PlacesHost, Remote, SidebarHost, StateHost, SummariesHost, Terminal,
    TerminalsHost, TrustPolicyHost, install,
};
#[cfg(feature = "selftest")]
pub use probe::carry_out_here;
pub use report::{LOCAL, carry_out_forwarded, report};
pub use snapshot::{agent_status, shown, snapshot, workspace_id};

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::io;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ide_cloud::{Cloud, InstanceSlot, Priority, Value};
use ide_companion::{FIELD, RECORD_TYPE};
use ide_core::explain::Explained;
use ide_core::lane::DISK;
use ide_core::main_thread::{main_after, main_soon};
use objc2::MainThreadMarker;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSDictionary, NSMutableDictionary, NSObjectNSKeyValueCoding, NSString};
use store::Store;

/// How often the Mac writes the record at most; the first change after a quiet second goes at once, the ones after it
/// gather, so a burst of tab dots becomes one record.
const SETTLE: Duration = Duration::from_secs(1);
/// How long changes gather into one write while no iPhone was in front lately (E280).
const SETTLE_AWAY: Duration = Duration::from_secs(10);
/// Renew the snapshot's server timestamp even when its contents have not changed.
const HEARTBEAT: Duration = Duration::from_secs(60);
const RETRY: Duration = Duration::from_secs(10);
/// How long the server may be gone before this app writes its own record again: longer than the server takes to start
/// again, so the iPhone does not list this Mac twice meanwhile (F13).
pub const TAKEOVER_GRACE: Duration = Duration::from_secs(45);

/// What the Mac last wrote and whether a write is due; the app keeps one and hands it out through [`StateHost::state`].
#[derive(Default)]
pub struct State {
    /// The link, `None` in a build without the iCloud entitlements, which may not touch CloudKit.
    link: OnceCell<Link>,
    opening: Cell<bool>,
    run_id: OnceCell<u64>,
    /// Whether the user turned the link on, as the settings said last.
    enabled: Cell<bool>,
    settle: settle::Settle,
    last: RefCell<String>,
    due: Cell<Option<Instant>>,
    writing: Cell<bool>,
    dirty: Cell<bool>,
    remove: Cell<bool>,
    threads: threads::Threads,
    commands: commands::Commands,
    /// The notifications sent lately, which both the threads and the notices count (E275).
    alerts: RefCell<alerts::Alerts>,
    live: live::Live,
    notices: notices::Notices,
    /// What the user set, whether or not this build may use iCloud, which the app's server follows.
    wanted: Cell<bool>,
    /// The app's server writes to iCloud in this app's place, which then writes nothing there itself.
    bridged: Cell<bool>,
    /// The app's server connected and did not say yet whether it writes to iCloud, so this app holds still.
    unsure: Cell<bool>,
    /// Takes what the app tells its server about its windows, while one is connected.
    reporter: RefCell<Option<Reporter>>,
    /// [`report::modes_now`] as of the last report, so a tab's new mode goes to the server at once.
    modes_reported: Cell<u64>,
    /// Counts the times a server went away and came back, so a takeover after the grace runs only for the last.
    gone: Cell<u64>,
}

/// What takes this app's reports for its server.
pub type Reporter = Rc<dyn Fn(ide_companion::Report)>;

struct Link {
    cloud: Store,
    /// Keeps the instance number reserved until the process exits.
    _slot: InstanceSlot,
    record: String,
    /// Its name as the iPhone lists it.
    mac: String,
    /// What its workspace ids start with, to keep them apart from other instances'.
    prefix: String,
}

impl State {
    /// Window and tab numbers are local to a run. Keep old commands from matching a reused number.
    fn run_id(&self) -> u64 {
        *self
            .run_id
            .get_or_init(|| RandomState::new().hash_one(std::process::id()))
    }

    fn link(&self) -> Option<&Link> {
        if !writes(self.enabled.get(), self.bridged.get() || self.unsure.get()) {
            return None;
        }
        self.link.get()
    }

    /// What this Mac's workspace ids start with, once the link is open.
    pub fn prefix(&self) -> Option<String> {
        self.link().map(|link| link.prefix.clone())
    }
}

/// Whether this app writes to iCloud itself: only with the link on and while its server does not write in its place,
/// so there is exactly one writer.
fn writes(enabled: bool, bridged: bool) -> bool {
    enabled && !bridged
}

/// The app's server connected with `reporter` taking the reports of the windows. Until [`bridge_answered`] or
/// [`bridge`] says whether it writes to iCloud, this app writes nothing there.
pub fn serve_through(cx: &State, reporter: Reporter) {
    cx.gone.set(cx.gone.get() + 1);
    cx.reporter.replace(Some(reporter));
    cx.unsure.set(true);
    report_now(cx);
}

/// The connected server answered whether its bridge writes to iCloud; what it reported by itself meanwhile is newer.
pub fn bridge_answered(cx: &State, bridged: bool) {
    if cx.unsure.get() {
        bridge(cx, bridged);
    }
}

/// The app's server went away: its reports stop, but where its bridge wrote to iCloud, or may have, this app takes over only after
/// [`TAKEOVER_GRACE`] without a server, since the server's record outlives a restart and the iPhone would list this
/// Mac twice meanwhile (F13).
pub fn server_gone(cx: &State) {
    cx.reporter.replace(None);
    let gone = cx.gone.get() + 1;
    cx.gone.set(gone);
    if !cx.bridged.get() && !cx.unsure.get() {
        return bridge(cx, false);
    }
    main_after(TAKEOVER_GRACE, move || {
        let cx = state();
        if takes_over(&cx, gone) {
            bridge(&cx, false);
        }
    });
}

/// Whether the server that went away as the `gone`th time is still away, so this app writes to iCloud again.
fn takes_over(cx: &State, gone: u64) -> bool {
    cx.gone.get() == gone && cx.reporter.borrow().is_none()
}

/// The connected server's iCloud bridge started or stopped writing, so this app stops or writes again.
pub fn bridge(cx: &State, bridged: bool) {
    let bridged = bridged && cx.reporter.borrow().is_some();
    let (was, unsure) = (cx.bridged.replace(bridged), cx.unsure.replace(false));
    if bridged && !was && cx.link.get().is_some() && cx.enabled.get() {
        // The server writes under an instance prefix of its own, so this app's record goes.
        cx.last.borrow_mut().clear();
        cx.remove.set(true);
        publish(cx);
    } else if !bridged && (was || unsure) {
        if was {
            cx.last.borrow_mut().clear();
            cx.due.set(None);
        }
        if let Some(mtm) = MainThreadMarker::new() {
            start(cx, mtm);
        }
    }
    report_now(cx);
}

/// Tells the server about the windows, when one is connected.
pub fn report_now(cx: &State) {
    let reporter = cx.reporter.borrow().clone();
    if let Some(reporter) = reporter {
        reporter(report::report(cx));
    }
}

/// The app's state of the link, on the main thread.
fn state() -> Rc<State> {
    host::state_host().state()
}

/// Runs `then` on the main thread with the app's state.
fn on_main(then: impl FnOnce(&State) + Send + 'static) {
    main_soon(move || then(&state()));
}

/// Whether this build may use iCloud: only a bundle with its provisioning profile carries the entitlements, and
/// CloudKit raises without them.
pub fn entitled() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.join("embedded.provisionprofile")))
        .is_some_and(|profile| profile.exists())
}

/// Starts the link as the app launched, if the user turned it on (`enabled`).
pub fn launched(enabled: bool, _mtm: MainThreadMarker) {
    set_enabled(enabled);
}

/// The user turned the link on or off; on starts it, off takes this Mac off the iPhone.
pub fn set_enabled(enabled: bool) {
    let Some(cx) = host::installed().map(|host| host.state()) else {
        return;
    };
    cx.wanted.set(enabled);
    report_now(&cx);
    let on = entitled() && enabled;
    if cx.enabled.get() == on {
        return;
    }
    cx.enabled.set(on);
    cx.last.borrow_mut().clear();
    cx.due.set(None);
    cx.remove.set(!on);
    if !on {
        publish(&cx);
    }
    if on && let Some(mtm) = MainThreadMarker::new() {
        start(&cx, mtm);
    }
}

fn start(cx: &State, mtm: MainThreadMarker) {
    if !cx.enabled.get() {
        return;
    }
    if !needs_instance(cx) {
        if cx.link().is_some() {
            commands::launched(cx, mtm);
            // Changes before the link became available had nothing to write to.
            changed();
            threads::republish(cx);
        }
        return;
    }
    if cx.opening.replace(true) {
        return;
    }
    let container = host::state_host().container().to_owned();
    let queued = DISK.ask(Instance::prepare, move |prepared| {
        on_main(move |cx| opened(cx, prepared, container));
    });
    if let Err(why) = queued {
        cx.opening.set(false);
        ide_core::diag::report("reserving an iPhone companion instance", format!("{why:?}"));
        retry_open();
    }
}

fn opened(cx: &State, prepared: Option<io::Result<Instance>>, container: String) {
    cx.opening.set(false);
    if !cx.enabled.get() {
        return;
    }
    match prepared {
        Some(Ok(instance)) => {
            let (link, kept) = instance.open(&container);
            let _ = cx.link.set(link);
            commands::keep_ran_in(cx, kept);
            if let Some(mtm) = MainThreadMarker::new() {
                start(cx, mtm);
            }
        }
        Some(Err(why)) => {
            ide_core::diag::report("reserving an iPhone companion instance", why);
            retry_open();
        }
        None => retry_open(),
    }
}

/// Whether the link still lacks an instance: once one is reserved it stays, also while the server writes in this
/// app's place, or every start would reserve another.
fn needs_instance(cx: &State) -> bool {
    cx.link.get().is_none()
}

fn retry_open() {
    main_after(RETRY, move || {
        let cx = state();
        if cx.link.get().is_none()
            && let Some(mtm) = MainThreadMarker::new()
        {
            start(&cx, mtm);
        }
    });
}

struct Instance {
    prefix: String,
    mac: String,
    slot: InstanceSlot,
    kept: commands::KeptCommands,
}

impl Instance {
    fn prepare() -> io::Result<Self> {
        let id = host_id().ok_or_else(|| io::Error::other("no hardware UUID"))?;
        let dir = ide_core::paths::data_dir().join("companion");
        let slot = InstanceSlot::reserve(&dir)?;
        let kept = commands::read_ran(&dir, slot.number);
        let bundle = &ide_core::identity::identity().bundle_id;
        let bundle: String = bundle.bytes().map(|byte| format!("{byte:02x}")).collect();
        let prefix = format!("{id}.{bundle}.{}", slot.number);
        let mac = objc2::rc::autoreleasepool(|_| computer_name()).unwrap_or_else(|| "Mac".to_owned());
        Ok(Self {
            prefix,
            mac,
            slot,
            kept,
        })
    }

    fn open(self, container: &str) -> (Link, commands::KeptCommands) {
        let link = Link {
            cloud: Store::Cloud(Cloud::new(container)),
            _slot: self.slot,
            record: format!("mac-{}", self.prefix),
            mac: self.mac,
            prefix: self.prefix,
        };
        (link, self.kept)
    }
}

/// The name the Mac's sharing settings give it; Foundation's own way to it is deprecated.
pub fn computer_name() -> Option<String> {
    let file = NSString::from_str("/Library/Preferences/SystemConfiguration/preferences.plist");
    // SAFETY: the file is a property list whose root is a dictionary with string keys, or it yields nil.
    let preferences = unsafe { NSMutableDictionary::<NSString, AnyObject>::dictionaryWithContentsOfFile(&file) }?;
    let name = preferences.valueForKeyPath(&NSString::from_str("System.System.ComputerName"))?;
    name.downcast_ref::<NSString>().map(ToString::to_string)
}

/// This Mac's hardware UUID in hex, which stays when the Mac is renamed.
pub fn host_id() -> Option<String> {
    let mut id = [0u8; 16];
    let wait = libc::timespec { tv_sec: 1, tv_nsec: 0 };
    // SAFETY: `id` has the 16 bytes of a uuid_t and `wait` lives for the call.
    let failed = unsafe { libc::gethostuuid(id.as_mut_ptr(), &wait) } != 0;
    (!failed).then(|| id.iter().map(|b| format!("{b:02x}")).collect())
}

/// A push arrived with `user_info`, as the app delegate's `application:didReceiveRemoteNotification:` hands it over.
pub fn received_push(user_info: &NSDictionary<NSString, AnyObject>) {
    // SAFETY: an NSDictionary's key type is only a compile-time parameter, the object is the same.
    let any = unsafe { &*std::ptr::from_ref(user_info).cast::<NSDictionary<AnyObject, AnyObject>>() };
    latency(&format!("raw push {any:?}"));
    if let Some(record) = ide_cloud::record_of_push(any) {
        pushed(&record);
    }
}

/// The workspaces or their sessions changed; the record follows a moment later.
pub fn changed() {
    let Some(cx) = host::installed().map(|host| host.state()) else {
        return;
    };
    if cx.link().is_none() && cx.reporter.borrow().is_none() {
        return;
    }
    let window = if commands::in_front(&cx) { SETTLE } else { SETTLE_AWAY };
    if let Some(wait) = cx.settle.changed(Instant::now(), window) {
        soon_or_after(wait, || publish(&state()));
    }
}

/// Runs `then` on the main thread after `wait`, without a timer when it is zero.
fn soon_or_after(wait: Duration, then: impl FnOnce() + Send + 'static) {
    if wait.is_zero() {
        main_soon(then);
    } else {
        main_after(wait, then);
    }
}

/// An agent tab changed or closed; its record follows a moment later.
pub fn thread_changed() {
    if let Some(host) = host::installed() {
        let cx = host.state();
        threads::changed(&cx);
        if cx.reporter.borrow().is_some() && report::modes_now() != cx.modes_reported.get() {
            changed();
        }
    }
}

/// The command poll also renews the snapshot when no workspace changed.
fn heartbeat(cx: &State) {
    if !cx.settle.pending() && cx.due.get().is_none_or(|due| Instant::now() >= due) {
        publish(cx);
    }
}

fn publish(cx: &State) {
    cx.settle.fired(Instant::now());
    report_now(cx);
    if cx.writing.get() {
        cx.dirty.set(true);
        return;
    }
    if cx.remove.replace(false) {
        if let Some(link) = cx.link.get() {
            cx.writing.set(true);
            link.cloud.delete(&link.record, move |done| {
                finished(
                    done.map_err(|why| Explained(why.to_string())),
                    "taking this instance off the iPhone",
                );
            });
        }
        return;
    }
    let Some(link) = cx.link() else {
        return;
    };
    let snapshot = snapshot::snapshot(cx, &link.mac, &link.prefix);
    notices::publish(cx, link, &snapshot);
    let json = snapshot.to_json();
    let now = Instant::now();
    if *cx.last.borrow() == json && cx.due.get().is_some_and(|due| now < due) {
        return;
    }
    cx.last.replace(json.clone());
    cx.due.set(Some(now + HEARTBEAT));
    cx.writing.set(true);
    link.cloud
        .at(Priority::State)
        .save(RECORD_TYPE, &link.record, &[(FIELD, Value::Text(json))], move |done| {
            finished(
                done.map_err(|why| Explained(why.to_string())),
                "writing the workspaces for the iPhone",
            );
        });
}

fn finished(done: Result<(), Explained>, what: &'static str) {
    on_main(move |cx| {
        cx.writing.set(false);
        if let Err(why) = done {
            ide_core::diag::report(what, why);
            cx.last.borrow_mut().clear();
            cx.due.set(Some(Instant::now() + RETRY));
        }
        let dirty = cx.dirty.replace(false);
        if cx.remove.get() || cx.enabled.get() && cx.due.get().is_none() {
            publish(cx);
        } else if dirty {
            changed();
        }
    });
}

/// The way back to the app's state from a worker thread's answer, which carries no objects (E97).
#[derive(Clone, Copy)]
struct Back;

impl Back {
    /// Runs `then` with the app's state; on the main thread.
    #[expect(
        clippy::unnecessary_wraps,
        reason = "callers treat a state that is gone like the app's own Back"
    )]
    fn with<R>(self, then: impl FnOnce(&State) -> R) -> Option<R> {
        Some(then(&state()))
    }
}

impl State {
    fn back(&self) -> Back {
        Back
    }
}

fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> Result<(), ide_core::explain::Explained> {
    ide_ui_common::util::spawn(name, work)
}

#[cfg(test)]
mod tests;
