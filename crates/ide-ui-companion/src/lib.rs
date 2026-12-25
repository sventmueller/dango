//! The Mac's side of the iPhone companion: a moment after the workspaces or their sessions change, the Mac writes what
//! it has open as one record of the shared CloudKit container, whose subscription pushes it to the iPhone. Its agent
//! threads go as records of their own (`threads`), and the iPhone's commands come back the same way (`commands`). The
//! app answers what only it knows through its [`Host`].
//!
//! # Layers
//!
//! A module names only those below it, and this file wires them to the app:
//!
//! 1. `answer`, `ran`, `held`, `store`, `viewers`, `threads`, `upload`, `writer`: what is sent, by whom, and what waits,
//!    without the app
//! 2. `state`, `host`, `back`: the [`State`] of the link, what the app answers, and the way back to the main thread
//! 3. `accounts`, `snapshot`, `report`, `finding`, `thread_records`, `notices`, `taken`: what one record holds
//! 4. `answering`, `publishing`: writing the answers and the records
//! 5. `git`, `changes`, `files`, `live`, `terminal`, `fetch`: answering one kind of question
//! 6. `commands`: taking the iPhone's commands and carrying them out

mod accounts;
mod alerts;
mod answer;
mod answering;
mod awake;
mod back;
#[cfg(feature = "checkpoints")]
mod changes;
mod commands;
pub mod diff;
mod fetch;
mod files;
mod finding;
mod git;
mod held;
mod host;
mod latency;
mod live;
mod notices;
#[cfg(feature = "selftest")]
pub mod probe;
mod publishing;
mod ran;
mod report;
mod settle;
mod snapshot;
mod state;
mod store;
mod taken;
mod terminal;
mod terminal_lines;
#[cfg(test)]
mod testing;
mod thread_records;
mod threads;
mod upload;
mod view;
mod viewers;
mod writer;

pub use answer::{Answer, Failed, Off};
pub use commands::{carry_out_forwarded, prompt, pushed};
pub use finding::{find_tab, find_workspace, no_workspace, not_trusted};
pub use git::{At, outside, stale};
pub use host::{
    AccountsHost, ExtrasHost, Host, KeptAccounts, PlacesHost, Remote, SidebarHost, StateHost, SummariesHost, Terminal,
    TerminalsHost, TrustPolicyHost, install,
};
pub use latency::latency;
#[cfg(feature = "selftest")]
pub use probe::carry_out_here;
pub use publishing::{changed, report_now, thread_changed};
pub use report::{LOCAL, report};
pub use snapshot::{agent_status, shown, snapshot, workspace_id};
pub use state::{Reporter, State};

use std::io;
use std::time::{Duration, Instant};

use ide_cloud::{Cloud, InstanceSlot};
use ide_core::lane::DISK;
use ide_core::main_thread::main_after;
use objc2::MainThreadMarker;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSDictionary, NSMutableDictionary, NSObjectNSKeyValueCoding, NSString};

use back::{on_main, state};
use publishing::{RETRY, publish};
use state::Link;
use store::Store;
use taken::KeptCommands;
use writer::Handover;

/// How long the server may be gone before this app writes its own record again: longer than the server takes to start
/// again, so the iPhone does not list this Mac twice meanwhile (F13).
pub const TAKEOVER_GRACE: Duration = Duration::from_secs(45);

/// The app's server connected with `reporter` taking the reports of the windows. Until [`bridge_answered`] or
/// [`bridge`] says whether it writes to iCloud, this app writes nothing there.
pub fn serve_through(cx: &State, reporter: Reporter) {
    cx.reporter.replace(Some(reporter));
    cx.writer.borrow_mut().connected();
    report_now(cx);
}

/// The connected server answered whether its bridge writes to iCloud; what it reported by itself meanwhile is newer.
pub fn bridge_answered(cx: &State, bridged: bool) {
    let unknown = cx.writer.borrow().is_unknown();
    if unknown {
        bridge(cx, bridged);
    }
}

/// The app's server went away: its reports stop, but where its bridge wrote to iCloud, or may have, this app takes over only after
/// [`TAKEOVER_GRACE`] without a server, since the server's record outlives a restart and the iPhone would list this
/// Mac twice meanwhile (F13).
pub fn server_gone(cx: &State) {
    cx.reporter.replace(None);
    let Some(grace) = cx.writer.borrow_mut().lost() else {
        return;
    };
    main_after(TAKEOVER_GRACE, move || {
        let cx = state();
        let still_away = cx.writer.borrow().is_in_grace(grace);
        if still_away {
            bridge(&cx, false);
        }
    });
}

/// The connected server's iCloud bridge started or stopped writing, so this app stops or writes again.
pub fn bridge(cx: &State, bridged: bool) {
    let bridged = bridged && cx.reporter.borrow().is_some();
    let handover = cx.writer.borrow_mut().settled(bridged);
    match handover {
        Handover::Nothing => {}
        Handover::Yields => {
            if cx.link.get().is_some() && cx.enabled.get() {
                cx.last.borrow_mut().clear();
                cx.upload.borrow_mut().owe_removal(Instant::now());
                publish(cx);
            }
        }
        Handover::Resumes => write_again(cx),
        Handover::TakesOver => {
            cx.last.borrow_mut().clear();
            cx.due.set(None);
            write_again(cx);
        }
    }
    report_now(cx);
}

/// This app is the one that writes to iCloud again, if the link is on.
fn write_again(cx: &State) {
    if cx.enabled.get() {
        cx.upload.borrow_mut().drop_removal();
    }
    if let Some(mtm) = MainThreadMarker::new() {
        start(cx, mtm);
    }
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
    switch(&cx, entitled() && enabled);
}

fn switch(cx: &State, on: bool) {
    if cx.enabled.get() == on {
        return;
    }
    cx.enabled.set(on);
    cx.last.borrow_mut().clear();
    cx.due.set(None);
    if !on {
        cx.upload.borrow_mut().owe_removal(Instant::now());
        return publish(cx);
    }
    // While a server's bridge writes, this app's record is still to go, or the iPhone would list this Mac twice.
    if !cx.writer.borrow().is_bridged() {
        cx.upload.borrow_mut().drop_removal();
    }
    if let Some(mtm) = MainThreadMarker::new() {
        start(cx, mtm);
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
            thread_records::republish(cx);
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
    kept: KeptCommands,
}

impl Instance {
    fn prepare() -> io::Result<Self> {
        let id = host_id().ok_or_else(|| io::Error::other("no hardware UUID"))?;
        let dir = ide_core::paths::data_dir().join("companion");
        let slot = InstanceSlot::reserve(&dir)?;
        let kept = taken::read_ran(&dir, slot.number);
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

    fn open(self, container: &str) -> (Link, KeptCommands) {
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

#[cfg(test)]
mod tests;
