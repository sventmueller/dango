//! The apps of this Mac: which there are, starting one and bringing it to the front.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use block2::RcBlock;
use ide_mac_control::care::{Care, care};
use ide_mac_control::wire::{App, Refused};
use objc2_app_kit::{
    NSApplicationActivationOptions, NSApplicationActivationPolicy, NSRunningApplication, NSWorkspace,
    NSWorkspaceOpenConfiguration,
};
use objc2_foundation::{NSBundle, NSError, NSString};

use crate::ax::Element;

/// How long an app may take to start and show a window.
const START: Duration = Duration::from_secs(15);
/// How long it may take to come to the front.
pub(crate) const COME: Duration = Duration::from_secs(2);
const LOOK: Duration = Duration::from_millis(50);

/// Where apps lie besides the user's own folder.
const FOLDERS: [&str; 4] = [
    "/Applications",
    "/Applications/Utilities",
    "/System/Applications",
    "/System/Applications/Utilities",
];

/// The running apps with a place in the Dock, without those that are left alone.
fn running() -> Vec<App> {
    let mut found: Vec<App> = Vec::new();
    for app in &NSWorkspace::sharedWorkspace().runningApplications() {
        if app.activationPolicy() != NSApplicationActivationPolicy::Regular {
            continue;
        }
        let (Some(id), Some(name)) = (app.bundleIdentifier(), app.localizedName()) else {
            continue;
        };
        let id = id.to_string();
        if care(&id) != Care::Never && !found.iter().any(|other| other.id == id) {
            found.push(App {
                id,
                name: name.to_string(),
                runs: true,
            });
        }
    }
    found
}

fn installed_in(folder: &Path) -> Vec<App> {
    ide_core::main_guard::blocking("listing the apps");
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                ide_core::diag::report("listing the apps", format!("{}: {error}", folder.display()));
            }
            return Vec::new();
        }
    };
    let apps = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "app"));
    apps.filter_map(|path| at(&path)).collect()
}

/// The app in the bundle at `path`, unless it is left alone.
fn at(path: &Path) -> Option<App> {
    let bundle = NSBundle::bundleWithPath(&NSString::from_str(&path.to_string_lossy()))?;
    let id = bundle.bundleIdentifier()?.to_string();
    let name = objc2_foundation::NSFileManager::defaultManager()
        .displayNameAtPath(&NSString::from_str(&path.to_string_lossy()))
        .to_string();
    (care(&id) != Care::Never).then_some(App {
        id,
        name: name.trim_end_matches(".app").to_owned(),
        runs: false,
    })
}

pub(crate) fn all() -> Vec<App> {
    let mut apps = running();
    let own = ide_core::shell_env::account_home().map(|home| home.join("Applications"));
    for folder in FOLDERS.map(PathBuf::from).into_iter().chain(own) {
        for app in installed_in(&folder) {
            if !apps.iter().any(|other| other.id == app.id) {
                apps.push(app);
            }
        }
    }
    apps
}

/// The app an agent calls `named`: by its identifier, else by its name.
pub(crate) fn named(named: &str) -> Result<App, Refused> {
    let named = named.trim();
    if named.contains('.') && care(named) == Care::Never {
        return Err(Refused::Barred);
    }
    let alike = |one: &str| one.eq_ignore_ascii_case(named) || one.to_lowercase() == named.to_lowercase();
    let apps = all();
    let found = (apps.iter().find(|app| alike(&app.id))).or_else(|| apps.iter().find(|app| alike(&app.name)));
    found.cloned().ok_or(Refused::NoApp)
}

/// How the running app `id` calls itself.
pub(crate) fn name(id: &str) -> Option<String> {
    let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(id));
    running
        .iter()
        .find_map(|app| app.localizedName())
        .map(|name| name.to_string())
}

/// The process of the app `id`; none while it does not run.
pub(crate) fn pid(id: &str) -> Option<libc::pid_t> {
    let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(id));
    running.iter().map(|app| app.processIdentifier()).find(|pid| *pid > 0)
}

/// The process of the app `id`, started in the background if it does not run, once it shows a window or had time to.
pub(crate) fn started(id: &str) -> Result<libc::pid_t, Refused> {
    ide_core::main_guard::blocking("starting an app");
    if let Some(pid) = pid(id) {
        return Ok(pid);
    }
    let workspace = NSWorkspace::sharedWorkspace();
    let place = (workspace.URLForApplicationWithBundleIdentifier(&NSString::from_str(id))).ok_or(Refused::NoApp)?;
    let configuration = NSWorkspaceOpenConfiguration::configuration();
    configuration.setActivates(false);
    let (tell, told) = mpsc::channel();
    let opened = RcBlock::new(move |app: *mut NSRunningApplication, error: *mut NSError| {
        ide_ui_common::util::guarded((), || {
            // SAFETY: AppKit hands over an app or null and an error or null for the length of the call.
            let (app, error) = unsafe { (app.as_ref(), error.as_ref()) };
            let started = match (app, error) {
                (Some(app), _) => Ok(app.processIdentifier()),
                (None, error) => Err(error.map(|error| error.localizedDescription().to_string())),
            };
            // Whoever waited may have given up.
            drop(tell.send(started));
        });
    });
    workspace.openApplicationAtURL_configuration_completionHandler(&place, &configuration, Some(&opened));
    let failed = |why: Option<String>| Refused::Failed {
        why: why.unwrap_or_else(|| "it did not start".to_owned()),
    };
    let pid = told.recv_timeout(START).map_err(|_| failed(None))?.map_err(failed)?;
    let app = Element::app(pid);
    until(START, || app.front_window().is_some());
    Ok(pid)
}

/// Waits until `is` holds; whether it does.
pub(crate) fn until(patience: Duration, is: impl Fn() -> bool) -> bool {
    let end = Instant::now() + patience;
    loop {
        if is() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(LOOK);
    }
}

pub(crate) fn is_in_front(pid: libc::pid_t) -> bool {
    NSRunningApplication::runningApplicationWithProcessIdentifier(pid).is_some_and(|app| app.isActive())
}

/// Brings the app of `pid` to the front with `window`; whether it came.
pub(crate) fn bring(pid: libc::pid_t, window: &Element) -> bool {
    // An app in the background may not activate another by AppKit alone, but accessibility may.
    Element::app(pid).set_flag("AXFrontmost", true);
    // A window that cannot be raised may lie on top already; the click looks for itself.
    let _ = window.perform("AXRaise");
    if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
        app.activateWithOptions(NSApplicationActivationOptions::empty());
    }
    until(COME, || is_in_front(pid))
}
