//! The app as far as remote workspaces need one: a window that is never shown, a keychain in memory, every call noted;
//! and how the test finds a sheet's fields and buttons and waits for what the main thread does next.
#![expect(
    clippy::expect_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use ide_core::LockIgnoringPoison;
use ide_core::explain::Explained;
use ide_core::lane::Lane;
use ide_ui_remote::{Passwords, Read, Remote, Remotes};
use objc2::rc::Retained;
use objc2::{DowncastTarget, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSBackingStoreType, NSButton, NSTextField, NSView, NSWindow, NSWindowStyleMask};
use objc2_foundation::{NSDate, NSRunLoop};

pub(crate) struct Stub;

pub(crate) struct Keychain(Mutex<HashMap<String, String>>);

impl Passwords for Keychain {
    fn get(&self, account: &str) -> Read {
        Ok(self.0.lock_ignoring_poison().get(account).cloned())
    }

    fn set(&self, account: &str, password: &str) -> Result<(), Explained> {
        self.0
            .lock_ignoring_poison()
            .insert(account.to_string(), password.to_string());
        Ok(())
    }

    fn delete(&self, account: &str) -> Result<(), Explained> {
        self.0.lock_ignoring_poison().remove(account);
        Ok(())
    }
}

pub(crate) static KEYCHAIN: LazyLock<Keychain> = LazyLock::new(|| Keychain(Mutex::new(HashMap::new())));
static LANE: Lane = Lane::new("keychain-test", 1, 8);
/// The options ssh gets before its others; without a configuration or questions and with a proxy that ends at once,
/// ssh fails without the network.
pub(crate) static OPTIONS: Mutex<Vec<String>> = Mutex::new(Vec::new());
pub(crate) static STUB: Stub = Stub;

thread_local! {
    pub(crate) static REMOTES: Remotes = Remotes::default();
    static WINDOW: RefCell<Option<Retained<NSWindow>>> = const { RefCell::new(None) };
    static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

impl ide_ui_remote::RemotesHost for Stub {
    fn by_token(&self, token: &str) -> Option<Rc<Remote>> {
        REMOTES.with(|remotes| remotes.by_token(token))
    }

    fn take_server(&self, _token: &str) -> Option<ide_remote::Target> {
        None
    }

    fn of_folder(&self, folder: &Path) -> Option<Rc<Remote>> {
        REMOTES.with(|remotes| remotes.of_folder(folder))
    }
}

impl ide_ui_remote::WindowsHost for Stub {
    fn window_of(&self, _base: &Path) -> Option<Retained<NSWindow>> {
        WINDOW.with(|window| window.borrow().clone())
    }

    fn front_window(&self) -> Option<Retained<NSWindow>> {
        WINDOW.with(|window| window.borrow().clone())
    }
}

impl ide_ui_remote::SecretsHost for Stub {
    fn passwords(&self) -> &'static dyn Passwords {
        &*KEYCHAIN
    }

    fn keychain_lane(&self) -> &'static Lane {
        &LANE
    }
}

impl ide_ui_remote::SshHost for Stub {
    fn ssh_hosts(&self) -> Vec<String> {
        vec!["alpha".to_string(), "beta".to_string()]
    }

    fn ssh_options(&self) -> Vec<String> {
        OPTIONS.lock_ignoring_poison().clone()
    }
}

impl ide_ui_remote::EventsHost for Stub {
    fn changed(&self) {
        note("changed".to_string());
    }

    fn resume(&self, remote: &Rc<Remote>) {
        note(format!("resume {}", remote.target().host));
    }

    fn copy_changed(&self, _remote: &Rc<Remote>, files: &[std::path::PathBuf], rescan: bool) {
        note(format!("copy changed {files:?} {rescan}"));
    }

    fn runs_there_changed(&self, remote: &Rc<Remote>) {
        note(format!("runs there changed {}", remote.target().host));
    }

    fn running_allowed(&self, remote: &Rc<Remote>) {
        note(format!("running allowed {}", remote.target().host));
    }

    fn server_removed(&self, account: &str) {
        note(format!("server removed {account}"));
    }

    fn is_quitting(&self) -> bool {
        false
    }
}

fn note(call: String) {
    CALLS.with(|calls| calls.borrow_mut().push(call));
}

/// What the app was asked so far.
pub(crate) fn calls() -> Vec<String> {
    CALLS.with(|calls| calls.borrow().clone())
}

/// ssh's options: none of the user's configuration, no questions, and `proxy` for the way to the server.
pub(crate) fn use_proxy(proxy: &str) {
    *OPTIONS.lock_ignoring_poison() = ["-F", "/dev/null", "-o", "BatchMode=yes", "-o"]
        .map(str::to_string)
        .into_iter()
        .chain([format!("ProxyCommand={proxy}")])
        .collect();
}

/// The workspace's window, which is never shown, or none with `None`.
pub(crate) fn set_window(window: Option<&Retained<NSWindow>>) {
    WINDOW.with(|held| *held.borrow_mut() = window.cloned());
}

pub(crate) fn window(mtm: MainThreadMarker) -> Retained<NSWindow> {
    let frame = ide_ui_common::style::START_FRAME;
    // SAFETY: A plain titled window, kept by the test for as long as it runs.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: The test holds the window, so closing it must not release it as well.
    unsafe { window.setReleasedWhenClosed(false) };
    window
}

/// Runs the main thread's loop until `done` says so, for at most ten seconds; whether it did.
pub(crate) fn spin(done: impl Fn() -> bool) -> bool {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(10) {
        if done() {
            return true;
        }
        NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.02));
    }
    done()
}

fn views<T: DowncastTarget>(view: &NSView, out: &mut Vec<Retained<T>>) {
    if let Some(found) = view.downcast_ref::<T>() {
        out.push(objc2::Message::retain(found));
    }
    for sub in view.subviews().iter() {
        views(&sub, out);
    }
}

fn all<T: DowncastTarget>(sheet: &NSWindow) -> Vec<Retained<T>> {
    let mut found = Vec::new();
    if let Some(content) = sheet.contentView() {
        views(&content, &mut found);
    }
    found
}

/// The sheet `window` shows, once it shows one that says `heading`.
pub(crate) fn sheet(window: &NSWindow, heading: &str) -> Retained<NSWindow> {
    let shown = || {
        window
            .attachedSheet()
            .filter(|sheet| texts(sheet).iter().any(|text| text == heading))
    };
    assert!(spin(|| shown().is_some()), "no sheet says {heading:?}");
    shown().expect("the sheet showed")
}

pub(crate) fn texts(sheet: &NSWindow) -> Vec<String> {
    all::<NSTextField>(sheet)
        .iter()
        .filter(|field| !field.isEditable())
        .map(|field| field.stringValue().to_string())
        .collect()
}

/// The fields of the sheet that take text, in their order.
pub(crate) fn fields(sheet: &NSWindow) -> Vec<Retained<NSTextField>> {
    all::<NSTextField>(sheet)
        .into_iter()
        .filter(|field| field.isEditable())
        .collect()
}

pub(crate) fn buttons(sheet: &NSWindow) -> Vec<String> {
    all::<NSButton>(sheet)
        .iter()
        .map(|button| button.title().to_string())
        .filter(|title| !title.is_empty())
        .collect()
}

pub(crate) fn press(sheet: &NSWindow, title: &str) {
    let button = all::<NSButton>(sheet)
        .into_iter()
        .find(|button| button.title().to_string() == title)
        .unwrap_or_else(|| panic!("no button {title:?} in {:?}", buttons(sheet)));
    // SAFETY: A click without a sender, as the mouse would.
    unsafe { button.performClick(None) };
}

/// Clicks the button titled `title` of the sheet `window` shows, and waits for the sheet to go.
pub(crate) fn click(window: &NSWindow, sheet: &NSWindow, title: &str) {
    press(sheet, title);
    let gone = || window.attachedSheet().is_none_or(|shown| !std::ptr::eq(&*shown, sheet));
    assert!(spin(gone), "the sheet stays after {title:?}");
}

/// Types `text` into `field`, as the user would.
pub(crate) fn type_in(field: &NSTextField, text: &str) {
    field.setStringValue(&objc2_foundation::NSString::from_str(text));
}
