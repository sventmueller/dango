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

pub(crate) use commands::{latency, launched, pushed};
pub(crate) use threads::changed as thread_changed;

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use dispatch2::MainThreadBound;
use ide_cloud::{Cloud, Value};
use ide_companion::{FIELD, RECORD_TYPE};
use ide_core::main_thread::main_after;
use ide_product::ICLOUD_CONTAINER;
use objc2::MainThreadMarker;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSMutableDictionary, NSObjectNSKeyValueCoding, NSString};

use crate::context::AppContext;

/// How long changes gather before the Mac writes them, so a burst of tab dots becomes one record.
const SETTLE: Duration = Duration::from_secs(1);

/// What the Mac last wrote and whether a write is due.
#[derive(Default)]
pub(crate) struct Publisher {
    /// The link, `None` in a build without the iCloud entitlements, which may not touch CloudKit.
    link: OnceCell<Option<Link>>,
    pending: Cell<bool>,
    last: RefCell<String>,
    threads: threads::Threads,
    commands: commands::Commands,
    notices: notices::Notices,
}

struct Link {
    cloud: Cloud,
    /// This Mac's record.
    record: String,
    /// Its name as the iPhone lists it.
    mac: String,
    /// What its workspace ids start with, to keep them apart from other Macs'.
    prefix: String,
}

impl Publisher {
    fn link(&self) -> Option<&Link> {
        self.link.get_or_init(Link::open).as_ref()
    }
}

impl Link {
    fn open() -> Option<Link> {
        // Only a bundle with its provisioning profile carries the iCloud entitlements; CloudKit raises without them.
        let exe = std::env::current_exe().ok()?;
        exe.parent()?
            .parent()?
            .join("embedded.provisionprofile")
            .exists()
            .then_some(())?;
        let id = host_id()?;
        Some(Link {
            cloud: Cloud::new(ICLOUD_CONTAINER),
            record: format!("mac-{id}"),
            mac: computer_name().unwrap_or_default(),
            prefix: id.chars().take(8).collect(),
        })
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

fn publish(cx: &AppContext) {
    let publisher = cx.companion();
    publisher.pending.set(false);
    let Some(link) = publisher.link() else {
        return;
    };
    let snapshot = crate::window::workspaces::snapshot(cx, &link.mac, &link.prefix);
    notices::publish(cx, link, &snapshot);
    let json = snapshot.to_json();
    if *publisher.last.borrow() == json {
        return;
    }
    publisher.last.replace(json.clone());
    link.cloud
        .save(RECORD_TYPE, &link.record, &[(FIELD, Value::Text(json))], |done| {
            if let Err(why) = done {
                ide_core::diag::report("writing the workspaces for the iPhone", why);
            }
        });
}
