//! The Mac's side of the iPhone companion: a moment after the workspaces or their sessions change, the Mac writes what
//! it has open as one record of the shared CloudKit container, whose subscription pushes it to the iPhone. Its agent
//! threads go as records of their own (`threads`), and the iPhone's commands come back the same way (`commands`). The
//! app answers what only it knows through its [`Host`].
//!
//! # Layers
//!
//! A module names only those below it, and this file wires them to the app:
//!
//! 1. `failed`, `ran`, `held`, `store`, `viewers`, `threads`, `upload`, `writer`: what is sent, by whom, and what waits,
//!    without the app
//! 2. `state`, `host`, `back`, `answer`: the [`State`] of the link, what the app answers, the way back to the main
//!    thread, and the answer owed to a command
//! 3. `accounts`, `snapshot`, `report`, `finding`, `thread_records`, `notices`, `taken`: what one record holds
//! 4. `answering`, `removal`, `publishing`: writing the answers and the records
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
mod failed;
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
mod removal;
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

pub use answer::{Answer, Off};
pub use commands::{carry_out_forwarded, prompt, pushed};
pub use failed::Failed;
pub use finding::{find_tab, find_workspace, no_workspace, not_trusted};
pub use git::{At, outside, stale};
pub use host::{
    AccountsHost, ExtrasHost, Host, KeptAccounts, LinkHost, PlacesHost, Remote, SidebarHost, SummariesHost, Terminal,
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
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ide_cloud::{Cloud, InstanceSlot};
use ide_core::lane::DISK;
use ide_core::main_thread::main_after;
use objc2::MainThreadMarker;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSDictionary, NSMutableDictionary, NSObjectNSKeyValueCoding, NSString};

use back::on_main;
use publishing::publish;
use state::Link;
use store::Store;
use taken::KeptCommands;
use upload::RETRY;
use writer::Handover;

/// How long the server may be gone before this app writes its own record again: longer than the server takes to start
/// again, so the iPhone does not list this Mac twice meanwhile.
pub const TAKEOVER_GRACE: Duration = Duration::from_secs(45);

/// The app's server connected with `reporter` taking the reports of the windows. Until [`bridge_answered`] or
/// [`bridge`] says whether it writes to iCloud, this app writes nothing there.
pub fn serve_through(cx: &State, reporter: Reporter) {
    cx.reporter.replace(Some(reporter));
    cx.writer.borrow_mut().connected();
    report_now(cx);
}

/// The connected server answered whether its bridge writes to iCloud; what it reported by itself meanwhile is newer.
pub fn bridge_answered(cx: &Rc<State>, bridged: bool) {
    let unknown = cx.writer.borrow().is_unknown();
    if unknown {
        bridge(cx, bridged);
    }
}

/// The app's server went away: its reports stop, but where its bridge wrote to iCloud, or may have, this app takes over only after
/// [`TAKEOVER_GRACE`] without a server, since the server's record outlives a restart and the iPhone would list this
/// Mac twice meanwhile.
pub fn server_gone(cx: &Rc<State>) {
    cx.reporter.replace(None);
    let Some(grace) = cx.writer.borrow_mut().lost() else {
        return;
    };
    let back = cx.back();
    main_after(TAKEOVER_GRACE, move || {
        back.with(|cx| {
            let still_away = cx.writer.borrow().is_in_grace(grace);
            if still_away {
                bridge(cx, false);
            }
        });
    });
}

/// The connected server's iCloud bridge started or stopped writing, so this app stops or writes again.
pub fn bridge(cx: &Rc<State>, bridged: bool) {
    let bridged = bridged && cx.reporter.borrow().is_some();
    let handover = cx.writer.borrow_mut().settled(bridged);
    match handover {
        Handover::Nothing => {}
        Handover::Yields => {
            if cx.enabled.get() {
                cx.last.borrow_mut().clear();
                cx.upload.borrow_mut().owe_removal(Instant::now());
                removal::note(cx);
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
fn write_again(cx: &Rc<State>) {
    if cx.enabled.get() {
        cx.upload.borrow_mut().drop_removal();
        removal::note(cx);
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

/// Starts the link as the app launched, if the user turned it on (`enabled`); else takes this Mac off the iPhone where
/// an earlier run still owed that.
pub fn launched(cx: &Rc<State>, enabled: bool) {
    set_enabled(cx, enabled);
    if !enabled && entitled() {
        reserve(cx, true);
    }
}

/// The user turned the link on or off; on starts it, off takes this Mac off the iPhone.
pub fn set_enabled(cx: &Rc<State>, enabled: bool) {
    cx.wanted.set(enabled);
    report_now(cx);
    switch(cx, entitled() && enabled);
}

fn switch(cx: &Rc<State>, on: bool) {
    if cx.enabled.get() == on {
        return;
    }
    cx.enabled.set(on);
    cx.last.borrow_mut().clear();
    cx.due.set(None);
    if !on {
        cx.upload.borrow_mut().owe_removal(Instant::now());
        removal::note(cx);
        return publish(cx);
    }
    // While a server's bridge writes, this app's record is still to go, or the iPhone would list this Mac twice.
    if !cx.writer.borrow().is_bridged() {
        cx.upload.borrow_mut().drop_removal();
    }
    removal::note(cx);
    if let Some(mtm) = MainThreadMarker::new() {
        start(cx, mtm);
    }
}

fn start(cx: &Rc<State>, mtm: MainThreadMarker) {
    if !cx.enabled.get() {
        return;
    }
    if !needs_instance(cx) {
        if cx.link().is_some() {
            commands::launched(cx, mtm);
            // Changes before the link became available had nothing to write to.
            changed(cx);
            thread_records::republish(cx);
        }
        return;
    }
    reserve(cx, false);
}

/// Reserves an instance for the link, with `to_remove` only where an earlier run still owed the removal of a record.
fn reserve(cx: &Rc<State>, to_remove: bool) {
    if cx.opening.replace(true) {
        return;
    }
    let container = host::link_host().container().to_owned();
    let prepare = move || {
        let dir = Instance::dir();
        match removal::owed(&dir) {
            Ok(owed) if to_remove && owed.is_empty() => None,
            Ok(owed) => Some(Instance::prepare(&dir, &owed)),
            Err(why) if to_remove => Some(Err(why)),
            Err(why) => {
                ide_core::diag::report("reading which records are to go off the iPhone", why);
                Some(Instance::prepare(&dir, &[]))
            }
        }
    };
    let back = cx.back();
    let queued = DISK.ask(prepare, move |prepared| {
        let prepared = prepared.unwrap_or_else(|| Some(Err(io::Error::other("the reservation panicked"))));
        on_main(back, move |cx| opened(cx, prepared, container));
    });
    if let Err(why) = queued {
        cx.opening.set(false);
        ide_core::diag::report("reserving an iPhone companion instance", format!("{why:?}"));
        retry_open(cx);
    }
}

/// The reservation ended as `prepared`, `None` where nothing was to remove.
fn opened(cx: &Rc<State>, prepared: Option<io::Result<Instance>>, container: String) {
    cx.opening.set(false);
    match prepared {
        Some(Ok(mut instance)) => {
            let strays = std::mem::take(&mut instance.strays);
            let left = instance.left;
            let owes = cx.upload.borrow().is_removal_wanted() || left || !strays.is_empty();
            if !cx.enabled.get() && !owes {
                return;
            }
            let (link, kept) = instance.open(&container);
            let _ = cx.link.set(link);
            commands::keep_ran_in(cx, kept);
            take_left(cx, left);
            for stray in strays {
                removal::remove_stray(cx, stray);
            }
            if let Some(mtm) = MainThreadMarker::new() {
                start(cx, mtm);
            }
        }
        Some(Err(why)) => {
            ide_core::diag::report("reserving an iPhone companion instance", why);
            retry_open(cx);
        }
        None if cx.enabled.get() => retry_open(cx),
        None => {}
    }
}

/// Whether the link still lacks an instance: once one is reserved it stays, also while the server writes in this
/// app's place, or every start would reserve another.
fn needs_instance(cx: &State) -> bool {
    cx.link.get().is_none()
}

/// The link is open, and an earlier run noted whether the record of its number is `left` to remove: with the link off it
/// goes now, with the link on it is written again.
fn take_left(cx: &Rc<State>, left: bool) {
    cx.noted_removal.set(Some(left));
    if !cx.enabled.get() && left {
        cx.upload.borrow_mut().owe_removal(Instant::now());
    }
    removal::note(cx);
    let owed = cx.upload.borrow().is_removal_wanted();
    if owed {
        publish(cx);
    }
}

fn retry_open(cx: &Rc<State>) {
    let back = cx.back();
    main_after(RETRY, move || {
        back.with(open_again);
    });
}

fn open_again(cx: &Rc<State>) {
    if cx.link.get().is_some() {
        return;
    }
    if cx.enabled.get() {
        if let Some(mtm) = MainThreadMarker::new() {
            start(cx, mtm);
        }
        return;
    }
    let wanted = cx.upload.borrow().is_removal_wanted();
    reserve(cx, !wanted);
}

struct Instance {
    prefix: String,
    mac: String,
    slot: InstanceSlot,
    kept: KeptCommands,
    /// Whether an earlier run was still to remove the record of this number.
    left: bool,
    /// What earlier runs with other numbers were still to remove.
    strays: Vec<removal::Stray>,
}

impl Instance {
    fn dir() -> std::path::PathBuf {
        ide_core::paths::data_dir().join("companion")
    }

    /// An instance of the companion's folder `dir`, which notes that the records of the numbers `owed` are to go.
    fn prepare(dir: &Path, owed: &[u32]) -> io::Result<Self> {
        let id = host_id().ok_or_else(|| io::Error::other("no hardware UUID"))?;
        let slot = InstanceSlot::reserve(dir)?;
        let kept = taken::read_ran(dir, slot.number);
        let bundle = &ide_core::identity::identity().bundle_id;
        let bundle: String = bundle.bytes().map(|byte| format!("{byte:02x}")).collect();
        let prefix_of = |number: u32| format!("{id}.{bundle}.{number}");
        let strays = (owed.iter().filter(|number| **number != slot.number))
            .filter_map(|number| removal::Stray::claim(dir, *number, record_of(&prefix_of(*number))))
            .collect();
        let mac = objc2::rc::autoreleasepool(|_| computer_name()).unwrap_or_else(|| "Mac".to_owned());
        Ok(Self {
            prefix: prefix_of(slot.number),
            mac,
            left: owed.contains(&slot.number),
            strays,
            slot,
            kept,
        })
    }

    fn open(self, container: &str) -> (Link, KeptCommands) {
        let link = Link {
            cloud: Store::Cloud(Cloud::new(container)),
            removal: removal::file_in(&Instance::dir(), self.slot.number),
            _slot: self.slot,
            record: record_of(&self.prefix),
            mac: self.mac,
            prefix: self.prefix,
        };
        (link, self.kept)
    }
}

/// The record of the instance whose workspace ids start with `prefix`.
fn record_of(prefix: &str) -> String {
    format!("mac-{prefix}")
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
pub fn received_push(cx: &Rc<State>, user_info: &NSDictionary<NSString, AnyObject>) {
    // SAFETY: an NSDictionary's key type is only a compile-time parameter, the object is the same.
    let any = unsafe { &*std::ptr::from_ref(user_info).cast::<NSDictionary<AnyObject, AnyObject>>() };
    latency(&format!("raw push {any:?}"));
    if let Some(record) = ide_cloud::record_of_push(any) {
        pushed(cx, &record);
    }
}

#[cfg(test)]
mod tests;
