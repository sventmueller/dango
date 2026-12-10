//! The Mac's side of the iPhone companion: a moment after the workspaces or their sessions change, the Mac writes what
//! it has open as one record of the shared CloudKit container, whose subscription pushes it to the iPhone. Its agent
//! threads go as records of their own (`threads`), and the iPhone's commands come back the same way (`commands`).

mod answer;
mod changes;
mod ci;
mod commands;
mod diff;
mod fetch;
mod files;
mod git;
mod notices;
mod orders;
mod terminal;
mod threads;
mod view;

pub(crate) use commands::{latency, pushed};
pub(crate) use threads::changed as thread_changed;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::io;
use std::rc::Rc;
use std::time::{Duration, Instant};

use dispatch2::MainThreadBound;
use ide_cloud::{Cloud, InstanceSlot, Value};
use ide_companion::{FIELD, RECORD_TYPE};
use ide_core::explain::Explained;
use ide_core::lane::DISK;
use ide_core::main_thread::{main_after, main_soon};
use ide_core::settings::{Declared, Key, Settings, Sharing};
use ide_product::ICLOUD_CONTAINER;
use objc2::MainThreadMarker;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSMutableDictionary, NSObjectNSKeyValueCoding, NSString};

use crate::context::AppContext;

/// Whether the iPhone app may see and steer this Mac; off, the Mac writes nothing to iCloud and reads no commands.
pub(crate) const ENABLED: Key<bool> = Key::user("iphoneCompanion", Sharing::PerMac, || false);

/// The settings of the iPhone link, for the registry of every setting.
pub(crate) const SETTINGS: &[Declared] = &[ENABLED.declared()];

/// How long changes gather before the Mac writes them, so a burst of tab dots becomes one record.
const SETTLE: Duration = Duration::from_secs(1);
/// Renew the snapshot's server timestamp even when its contents have not changed.
const HEARTBEAT: Duration = Duration::from_secs(60);
const RETRY: Duration = Duration::from_secs(10);

/// What the Mac last wrote and whether a write is due.
#[derive(Default)]
pub(crate) struct Publisher {
    /// The link, `None` in a build without the iCloud entitlements, which may not touch CloudKit.
    link: OnceCell<Link>,
    opening: Cell<bool>,
    run_id: OnceCell<u64>,
    /// Whether the user turned the link on, as the settings said last.
    enabled: Cell<bool>,
    pending: Cell<bool>,
    last: RefCell<String>,
    due: Cell<Option<Instant>>,
    writing: Cell<bool>,
    dirty: Cell<bool>,
    remove: Cell<bool>,
    threads: threads::Threads,
    commands: commands::Commands,
    notices: notices::Notices,
}

struct Link {
    cloud: Cloud,
    /// Keeps the instance number reserved until the process exits.
    _slot: InstanceSlot,
    /// This instance's record.
    record: String,
    /// Its name as the iPhone lists it.
    mac: String,
    /// What its workspace ids start with, to keep them apart from other instances'.
    prefix: String,
}

impl Publisher {
    /// Window and tab numbers are local to a run. Keep old commands from matching a reused number.
    pub(crate) fn run_id(&self) -> u64 {
        *self
            .run_id
            .get_or_init(|| RandomState::new().hash_one(std::process::id()))
    }

    fn link(&self) -> Option<&Link> {
        if !self.enabled.get() {
            return None;
        }
        self.link.get()
    }
}

/// Whether this build may use iCloud: only a bundle with its provisioning profile carries the entitlements, and
/// CloudKit raises without them.
pub(crate) fn entitled() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.join("embedded.provisionprofile")))
        .is_some_and(|profile| profile.exists())
}

/// Starts the link as the app launched, if the user turned it on.
pub(crate) fn launched(cx: &Rc<AppContext>, mtm: MainThreadMarker) {
    cx.companion()
        .enabled
        .set(entitled() && Settings::load_user().get(&ENABLED));
    start(cx, mtm);
}

/// The settings `names` changed; turning the link on starts it, turning it off takes this Mac off the iPhone.
pub(crate) fn settings_changed(cx: &Rc<AppContext>, names: &[String]) {
    if !names.iter().any(|name| name == ENABLED.declared().name) {
        return;
    }
    let publisher = cx.companion();
    let on = entitled() && Settings::load_user().get(&ENABLED);
    if publisher.enabled.get() == on {
        return;
    }
    publisher.enabled.set(on);
    publisher.last.borrow_mut().clear();
    publisher.due.set(None);
    publisher.remove.set(!on);
    if !on {
        publish(cx);
    }
    if on && let Some(mtm) = MainThreadMarker::new() {
        start(cx, mtm);
    }
}

fn start(cx: &Rc<AppContext>, mtm: MainThreadMarker) {
    let publisher = cx.companion();
    if !publisher.enabled.get() {
        return;
    }
    if publisher.link().is_some() {
        commands::launched(cx, mtm);
        // Changes before the link became available had nothing to write to.
        changed(cx);
        threads::republish(cx);
        return;
    }
    if publisher.opening.replace(true) {
        return;
    }
    let back = cx.back();
    let queued = DISK.ask(Instance::prepare, move |prepared| {
        main_soon(move || {
            back.with(|cx| opened(cx, prepared));
        })
    });
    if let Err(why) = queued {
        publisher.opening.set(false);
        ide_core::diag::report("reserving an iPhone companion instance", format!("{why:?}"));
        retry_open(cx);
    }
}

fn opened(cx: &Rc<AppContext>, prepared: Option<io::Result<Instance>>) {
    let publisher = cx.companion();
    publisher.opening.set(false);
    if !publisher.enabled.get() {
        return;
    }
    match prepared {
        Some(Ok(instance)) => {
            let _ = publisher.link.set(instance.open());
            if let Some(mtm) = MainThreadMarker::new() {
                start(cx, mtm);
            }
        }
        Some(Err(why)) => {
            ide_core::diag::report("reserving an iPhone companion instance", why);
            retry_open(cx);
        }
        None => retry_open(cx),
    }
}

fn retry_open(cx: &AppContext) {
    let back = cx.back();
    main_after(RETRY, move || {
        back.with(|cx| {
            if cx.companion().link.get().is_none()
                && let Some(mtm) = MainThreadMarker::new()
            {
                start(cx, mtm);
            }
        });
    });
}

struct Instance {
    prefix: String,
    mac: String,
    slot: InstanceSlot,
}

impl Instance {
    fn prepare() -> io::Result<Self> {
        let id = host_id().ok_or_else(|| io::Error::other("no hardware UUID"))?;
        let slot = InstanceSlot::reserve(&ide_core::paths::data_dir().join("companion"))?;
        let bundle = &ide_core::identity::identity().bundle_id;
        let bundle: String = bundle.bytes().map(|byte| format!("{byte:02x}")).collect();
        let prefix = format!("{id}.{bundle}.{}", slot.number);
        let mac = objc2::rc::autoreleasepool(|_| computer_name()).unwrap_or_else(|| "Mac".to_owned());
        Ok(Self { prefix, mac, slot })
    }

    fn open(self) -> Link {
        Link {
            cloud: Cloud::new(ICLOUD_CONTAINER),
            _slot: self.slot,
            record: format!("mac-{}", self.prefix),
            mac: self.mac,
            prefix: self.prefix,
        }
    }
}

/// The name the Mac's sharing settings give it; Foundation's own way to it is deprecated.
fn computer_name() -> Option<String> {
    let file = NSString::from_str("/Library/Preferences/SystemConfiguration/preferences.plist");
    // SAFETY: the file is a property list whose root is a dictionary with string keys, or it yields nil.
    let preferences = unsafe { NSMutableDictionary::<NSString, AnyObject>::dictionaryWithContentsOfFile(&file) }?;
    let name = preferences.valueForKeyPath(&NSString::from_str("System.System.ComputerName"))?;
    name.downcast_ref::<NSString>().map(ToString::to_string)
}

/// This Mac's hardware UUID in hex, which stays when the Mac is renamed.
fn host_id() -> Option<String> {
    let mut id = [0u8; 16];
    let wait = libc::timespec { tv_sec: 1, tv_nsec: 0 };
    // SAFETY: `id` has the 16 bytes of a uuid_t and `wait` lives for the call.
    let failed = unsafe { libc::gethostuuid(id.as_mut_ptr(), &wait) } != 0;
    (!failed).then(|| id.iter().map(|b| format!("{b:02x}")).collect())
}

/// The workspaces or their sessions changed; the record follows a moment later.
pub(crate) fn changed(cx: &Rc<AppContext>) {
    let publisher = cx.companion();
    if publisher.link().is_none() || publisher.pending.replace(true) {
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let back = MainThreadBound::new(Rc::downgrade(cx), mtm);
    main_after(SETTLE, move || {
        let cx = MainThreadMarker::new().and_then(|mtm| back.get(mtm).upgrade());
        if let Some(cx) = cx {
            publish(&cx);
        }
    });
}

/// The command poll also renews the snapshot when no workspace changed.
fn heartbeat(cx: &AppContext) {
    let publisher = cx.companion();
    if !publisher.pending.get() && publisher.due.get().is_none_or(|due| Instant::now() >= due) {
        publish(cx);
    }
}

fn publish(cx: &AppContext) {
    let publisher = cx.companion();
    publisher.pending.set(false);
    if publisher.writing.get() {
        publisher.dirty.set(true);
        return;
    }
    let back = cx.back();
    if publisher.remove.replace(false) {
        if let Some(link) = publisher.link.get() {
            publisher.writing.set(true);
            link.cloud.delete(&link.record, move |done| {
                finished(back, done.map_err(Explained), "taking this instance off the iPhone");
            });
        }
        return;
    }
    let Some(link) = publisher.link() else {
        return;
    };
    let snapshot = crate::window::workspaces::snapshot(cx, &link.mac, &link.prefix);
    notices::publish(cx, link, &snapshot);
    let json = snapshot.to_json();
    let now = Instant::now();
    if *publisher.last.borrow() == json && publisher.due.get().is_some_and(|due| now < due) {
        return;
    }
    publisher.last.replace(json.clone());
    publisher.due.set(Some(now + HEARTBEAT));
    publisher.writing.set(true);
    link.cloud
        .save(RECORD_TYPE, &link.record, &[(FIELD, Value::Text(json))], move |done| {
            finished(back, done.map_err(Explained), "writing the workspaces for the iPhone");
        });
}

fn finished(back: crate::leitstand::Back, done: Result<(), Explained>, what: &'static str) {
    main_soon(move || {
        back.with(|cx| {
            let publisher = cx.companion();
            publisher.writing.set(false);
            if let Err(why) = done {
                ide_core::diag::report(what, why);
                publisher.last.borrow_mut().clear();
                publisher.due.set(Some(Instant::now() + RETRY));
            }
            let dirty = publisher.dirty.replace(false);
            if publisher.remove.get() || publisher.enabled.get() && publisher.due.get().is_none() {
                publish(cx);
            } else if dirty {
                changed(cx);
            }
        });
    });
}
