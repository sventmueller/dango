//! The sync of the user's settings between their Macs (B28, E112–E114): a folder in iCloud Drive named like the app's
//! data folder, with a file per Mac that only that Mac writes. Reading and writing go through `NSFileCoordinator`, on
//! a worker thread with a time limit, since iCloud fetches evicted files only when they are read; an `NSFilePresenter`
//! hears when another Mac wrote. Changes reach this Mac through the settings' one writer, which tells the windows.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use ide_core::explain::Explain;
use ide_core::settings::{Key, Settings};
use ide_settings_files::{
    Change, Decided, Local, SHORTCUT, SyncError, confirm, device_id_in, round_in, still_due, take_shortcuts, write_own,
    written_within,
};
use ide_settings_sync::Round;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AllocAnyThread, DefinedClass, MainThreadMarker, define_class, msg_send};
use objc2_foundation::{
    NSFileCoordinator, NSFileCoordinatorReadingOptions, NSFileCoordinatorWritingOptions, NSFileManager,
    NSFilePresenter, NSObject, NSObjectProtocol, NSOperationQueue, NSURL,
};
use serde_json::{Map, Value};

pub(crate) use crate::state::records::SyncStatus;
use crate::state::records::{SettingsSync, SyncedFolder};
use crate::state::rounds::Source;
use crate::window::AppContext;
use crate::window::Back;
use ide_ui_common::reading::Ticket;

/// Whether this Mac syncs its settings; off at first.
pub(crate) const ENABLED: Key<bool> = Key::user("settingsSync", ide_core::settings::Sharing::PerMac, || false);
/// The folder the user picked in place of iCloud Drive's, after macOS refused access to it.
pub(crate) const FOLDER: Key<Option<PathBuf>> =
    Key::user("settingsSyncFolder", ide_core::settings::Sharing::PerMac, || None);

/// How long reading the folder may take before the round gives up.
const LIMIT: Duration = Duration::from_secs(20);
/// How long local changes rest before they go out.
const SETTLE: Duration = Duration::from_secs(1);

impl SyncedFolder {
    fn new(folder: PathBuf) -> SyncedFolder {
        let presenter = ProtocolObject::from_retained(Presenter::new(&folder));
        NSFileCoordinator::addFilePresenter(&presenter);
        SyncedFolder { folder, presenter }
    }
}

impl SettingsSync {
    /// Watches `folder`, made where it is missing, and no other one from now on.
    fn watch(&self, folder: PathBuf) -> std::io::Result<()> {
        let mut watched = self.watched.borrow_mut();
        watched.take_if(|watched| watched.folder != folder);
        std::fs::create_dir_all(&folder)?;
        watched.get_or_insert_with(|| SyncedFolder::new(folder));
        Ok(())
    }
}

/// The folder in iCloud Drive, named like the app's data folder, so debug and release builds keep apart.
fn icloud_folder() -> PathBuf {
    let name = ide_core::paths::data_dir()
        .file_name()
        .map_or_else(|| ide_product::BUNDLE_ID.into(), |n| n.to_string_lossy().into_owned());
    ide_core::paths::home()
        .join("Library/Mobile Documents/com~apple~CloudDocs")
        .join(name)
}

/// Whether iCloud Drive is on for this Mac's user.
fn icloud_on() -> bool {
    let signed_in = NSFileManager::defaultManager().ubiquityIdentityToken().is_some();
    signed_in
        && ide_core::paths::home()
            .join("Library/Mobile Documents/com~apple~CloudDocs")
            .is_dir()
}

/// The folder the sync uses: the one the user picked, else iCloud Drive's.
fn folder() -> PathBuf {
    Settings::load_user().get(&FOLDER).unwrap_or_else(icloud_folder)
}

/// What a round reads now: the sync's folder, none while the sync is off.
fn source() -> Source {
    Settings::load_user().get(&ENABLED).then(folder)
}

/// This Mac's id, made once and kept in the data folder, never synced.
fn device_id() -> Result<String, SyncError> {
    let machine = machine().map_err(SyncError::Io)?;
    device_id_in(&ide_core::paths::data_dir().join("device-id"), &machine)
}

/// The hardware UUID of this Mac.
fn machine() -> std::io::Result<String> {
    let mut uuid = [0u8; 16];
    let wait = libc::timespec { tv_sec: 5, tv_nsec: 0 };
    // SAFETY: `uuid` has the 16 bytes a `uuid_t` takes, and both pointers are valid for the call.
    if unsafe { libc::gethostuuid(uuid.as_mut_ptr(), &raw const wait) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(uuid.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub(crate) fn status(cx: &AppContext) -> SyncStatus {
    let status = cx.settings_sync().status.borrow().clone();
    if !Settings::load_user().get(&ENABLED) {
        return SyncStatus::Off;
    }
    if status == SyncStatus::Off && Settings::load_user().get(&FOLDER).is_none() && !icloud_on() {
        return SyncStatus::NoICloud;
    }
    status
}

/// Whether the sync can be turned on: iCloud Drive is on, or the user picked a folder.
pub(crate) fn available() -> bool {
    icloud_on() || Settings::load_user().get(&FOLDER).is_some()
}

/// At launch: starts the sync when it is on.
pub(crate) fn launched(cx: &AppContext, mtm: MainThreadMarker) {
    if Settings::load_user().get(&ENABLED) {
        start(cx, mtm);
    }
}

/// Turns the sync on or off and remembers it.
pub(crate) fn set_enabled(cx: &AppContext, mtm: MainThreadMarker, on: bool) {
    let mut settings = Settings::load_user();
    if !ide_ui_common::unsaved::kept("saving the settings sync's switch", settings.set(&ENABLED, &on)) {
        return;
    }
    if on {
        start(cx, mtm);
    } else {
        drop(cx.settings_sync().watched.take());
        *cx.settings_sync().status.borrow_mut() = SyncStatus::Off;
    }
}

/// Uses `picked` in place of iCloud Drive's folder, as the way around a refused access.
pub(crate) fn use_folder(cx: &AppContext, mtm: MainThreadMarker, picked: &Path) {
    let mut settings = Settings::load_user();
    if !ide_ui_common::unsaved::kept(
        "saving the settings sync's folder",
        settings.set(&FOLDER, &Some(picked.to_path_buf())),
    ) {
        return;
    }
    if settings.get(&ENABLED) {
        start(cx, mtm);
    }
}

/// Watches the sync's folder and asks for a round.
fn start(cx: &AppContext, mtm: MainThreadMarker) {
    if let Err(error) = cx.settings_sync().watch(folder()) {
        *cx.settings_sync().status.borrow_mut() = SyncStatus::Failed(error.explain());
        return;
    }
    *cx.settings_sync().status.borrow_mut() = SyncStatus::Running;
    request(mtm);
}

/// A setting changed here, or another Mac wrote: a round follows once things rest.
pub(crate) fn request(mtm: MainThreadMarker) {
    if !Settings::load_user().get(&ENABLED) {
        return;
    }
    let cx = AppContext::get(mtm);
    let asked = cx.settings_sync().rounds.borrow_mut().ask();
    crate::util::main_after(SETTLE, move || {
        let Some(mtm) = ide_core::main_thread::marker() else {
            return;
        };
        let cx = AppContext::get(mtm);
        let ticket = {
            let mut rounds = cx.settings_sync().rounds.borrow_mut();
            rounds.rests(asked).then(|| rounds.begin(source())).flatten()
        };
        if let Some(ticket) = ticket
            && let Some(folder) = ticket.source().clone()
        {
            run_round(cx.back(), ticket, folder);
        }
    });
}

fn request_again() {
    if let Some(mtm) = MainThreadMarker::new() {
        request(mtm);
    }
}

/// What a round decided, and the values of this Mac it read for that.
type Read = (Decided, Map<String, Value>);

/// Reads the folder and decides on a worker thread, within `LIMIT`; the main thread applies.
fn run_round(back: Back, ticket: Ticket<Source>, folder: PathBuf) {
    let read = folder.clone();
    let decide = move || {
        let device = device_id()?;
        let local = Local::read(&Settings::load_user(), &ide_keymap::Keymap::user_path());
        let decided = round_in(&read, &device, &local, registry::is_shared, coordinated_read)?;
        Ok((decided, local.values))
    };
    within_limit("settings-sync", decide, move |outcome| {
        back.with(|cx| finished(cx, ticket, folder, outcome.and_then(|decided| decided)));
    });
}

/// Runs `job` on a worker thread and hands `then` its answer on the main thread, or that it took longer than `LIMIT`.
fn within_limit<T: Send + 'static>(
    name: &'static str,
    job: impl FnOnce() -> T + Send + 'static,
    then: impl FnOnce(Result<T, SyncError>) + Send + 'static,
) {
    let (sent, received) = mpsc::channel();
    if let Err(why) = crate::util::spawn(name, move || {
        let _ = sent.send(job());
    }) {
        return then(Err(SyncError::NoThread(why)));
    }
    let waited = ide_ui_common::util::spawn_with("settings-sync-wait", then, move |then| {
        let outcome = received.recv_timeout(LIMIT).map_err(|_| SyncError::TimedOut);
        crate::util::main_soon(move || then(outcome));
    });
    if let Err((then, why)) = waited {
        then(Err(SyncError::NoThread(why)));
    }
}

fn coordinated_read(path: &Path) -> Result<Vec<u8>, SyncError> {
    let url = NSURL::fileURLWithPath(&crate::util::ns(&path.to_string_lossy()));
    let read: RefCell<Result<Vec<u8>, SyncError>> = RefCell::new(Err(SyncError::NotRead));
    let block = RcBlock::new(|at: NonNull<NSURL>| {
        crate::util::guarded((), || {
            // SAFETY: The coordinator hands a valid URL for the call.
            let at = unsafe { at.as_ref() };
            if let Some(path) = at.path() {
                *read.borrow_mut() = std::fs::read(path.to_string()).map_err(SyncError::Io);
            }
        });
    });
    let coordinator = NSFileCoordinator::initWithFilePresenter(NSFileCoordinator::alloc(), None);
    let mut error = None;
    coordinator.coordinateReadingItemAtURL_options_error_byAccessor(
        &url,
        NSFileCoordinatorReadingOptions::empty(),
        Some(&mut error),
        &block,
    );
    drop(block);
    if let Some(error) = error {
        return Err(SyncError::Coordinator(error.localizedDescription().to_string()));
    }
    read.into_inner()
}

fn coordinated_write(path: &Path, bytes: &[u8]) -> Result<(), SyncError> {
    let url = NSURL::fileURLWithPath(&crate::util::ns(&path.to_string_lossy()));
    let outcome: RefCell<Result<(), SyncError>> = RefCell::new(Err(SyncError::NotWritten));
    let block = RcBlock::new(|at: NonNull<NSURL>| {
        crate::util::guarded((), || {
            // SAFETY: The coordinator hands a valid URL for the call.
            let at = unsafe { at.as_ref() };
            if let Some(path) = at.path() {
                *outcome.borrow_mut() =
                    ide_core::atomic_write::write(Path::new(&path.to_string()), bytes).map_err(SyncError::Io);
            }
        });
    });
    let coordinator = NSFileCoordinator::initWithFilePresenter(NSFileCoordinator::alloc(), None);
    let mut error = None;
    coordinator.coordinateWritingItemAtURL_options_error_byAccessor(
        &url,
        NSFileCoordinatorWritingOptions::ForReplacing,
        Some(&mut error),
        &block,
    );
    drop(block);
    if let Some(error) = error {
        return Err(SyncError::Coordinator(error.localizedDescription().to_string()));
    }
    outcome.into_inner()
}

/// Applies what a round decided through the settings' writer, which tells the windows, then has the shortcuts and this
/// Mac's file in `folder` written. The file comes last, with only what was really applied: a change it names but this
/// Mac does not have would go back to the other Macs as undone. A setting that no longer has the value the round read
/// was changed here meanwhile and stays.
fn finished(cx: &AppContext, ticket: Ticket<Source>, folder: PathBuf, outcome: Result<Read, SyncError>) {
    let counts = cx.settings_sync().rounds.borrow_mut().decided(&ticket, source());
    if !counts {
        return;
    }
    let (mut decided, read) = match outcome {
        Ok(read) => read,
        Err(why) => return ended(cx, &ticket, status_of(why)),
    };
    crate::menu::shortcuts_readable(cx, decided.shortcuts.as_deref());
    let mut settings = Settings::load_user();
    let (shortcuts, changes): (Vec<_>, Vec<_>) =
        (std::mem::take(&mut decided.round.apply).into_iter()).partition(|(name, _)| name.starts_with(SHORTCUT));
    let changes = still_due(&mut decided.round, changes, &read, &settings.user_values());
    for (name, value) in changes.clone() {
        let written = match value {
            Some(value) => settings.set_value(&name, value),
            None => settings.remove(&name),
        };
        if let Err(error) = written {
            crate::diag::report("taking over a synced setting", error);
        }
    }
    let write = move || {
        if !changes.is_empty() {
            written_within(LIMIT / 2);
            confirm(&mut decided.round, &changes, &Settings::load_user());
        }
        let shortcuts = shortcuts_due(&mut decided.round, shortcuts, &read);
        let applied = take_shortcuts(&ide_keymap::Keymap::user_path(), &mut decided.round, &shortcuts);
        let written = write_own(
            &folder,
            &decided.round.own,
            decided.written.as_deref(),
            coordinated_write,
        );
        let status = if decided.round.newer.is_empty() {
            SyncStatus::Running
        } else {
            SyncStatus::Paused
        };
        let waits = applied.as_ref().err().map(|why| &why.0).or(decided.waits.as_ref());
        let status = waits.map_or(status, |why| SyncStatus::Waits(why.clone()));
        (written.map(|()| status), applied.is_ok() && !shortcuts.is_empty())
    };
    let back = cx.back();
    within_limit("settings-sync-write", write, move |outcome| {
        let (outcome, shortcuts_changed) = outcome.unwrap_or_else(|why| (Err(why), false));
        back.with(|cx| {
            if shortcuts_changed && let Some(mtm) = ide_core::main_thread::marker() {
                crate::menu::reinstall(cx, mtm);
            }
            ended(cx, &ticket, outcome.unwrap_or_else(status_of));
        });
    });
}

/// Those of `changes` to the shortcuts that no change made here since the round `read` them replaces, by command.
fn shortcuts_due(round: &mut Round, changes: Vec<Change>, read: &Map<String, Value>) -> Vec<Change> {
    if changes.is_empty() {
        return changes;
    }
    let now = Local::read(&Settings::load_user(), &ide_keymap::Keymap::user_path());
    // A file that cannot be read now fails as a whole when the changes are made in it, which says why.
    let due = match now.shortcuts {
        Some(_) => changes,
        None => still_due(round, changes, read, &now.values),
    };
    let command = |name: String| name.strip_prefix(SHORTCUT).map(str::to_owned).unwrap_or(name);
    due.into_iter().map(|(name, value)| (command(name), value)).collect()
}

fn status_of(why: SyncError) -> SyncStatus {
    match why {
        SyncError::Waits(why) => SyncStatus::Waits(why),
        why => SyncStatus::Failed(why.explain()),
    }
}

/// The round `ticket` is over and left the sync at `status`, unless the user turned it off or picked another folder
/// meanwhile.
fn ended(cx: &AppContext, ticket: &Ticket<Source>, status: SyncStatus) {
    let sync = cx.settings_sync();
    let over = sync.rounds.borrow_mut().over(ticket, &source());
    if over.counts {
        *sync.status.borrow_mut() = status;
    }
    if over.again {
        request_again();
    }
}

/// `keybindings.json` changed from outside the app: the sync takes it over, and shortcuts that could not be read before
/// go back into the menus.
pub(crate) fn keybindings_changed(cx: &AppContext) {
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    if cx.settings_sync().shortcuts_unreadable.get() {
        crate::menu::reinstall(cx, mtm);
    }
    request(mtm);
}

pub(crate) struct PresenterIvars {
    url: Retained<NSURL>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Presenter` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "IDESettingsSyncPresenter"]
    #[ivars = PresenterIvars]
    pub(crate) struct Presenter;

    unsafe impl NSObjectProtocol for Presenter {}

    unsafe impl NSFilePresenter for Presenter {
        #[unsafe(method_id(presentedItemURL))]
        fn presented_item_url(&self) -> Option<Retained<NSURL>> {
            Some(self.ivars().url.clone())
        }

        #[unsafe(method_id(presentedItemOperationQueue))]
        fn presented_item_operation_queue(&self) -> Retained<NSOperationQueue> {
            NSOperationQueue::mainQueue()
        }

        #[unsafe(method(presentedSubitemDidChangeAtURL:))]
        fn presented_subitem_did_change(&self, _url: &NSURL) {
            crate::util::guarded((), request_again);
        }

        #[unsafe(method(presentedItemDidChange))]
        fn presented_item_did_change(&self) {
            crate::util::guarded((), request_again);
        }
    }
);

impl Presenter {
    fn new(folder: &Path) -> Retained<Presenter> {
        let url = NSURL::fileURLWithPath_isDirectory(&crate::util::ns(&folder.to_string_lossy()), true);
        let this = Self::alloc().set_ivars(PresenterIvars { url });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }
}

mod registry;
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

#[cfg(test)]
mod tests;
