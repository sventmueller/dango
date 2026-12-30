//! The programs in the bundle that have rights of their own (docs/phase-44.md, E640; docs/phase-45.md, E655): the app
//! registers them with macOS, which starts them when its server asks them, and sends the user to System Settings.

use std::path::PathBuf;

use ide_core::explain::Explained;
use ide_core::main_thread::main_soon;
use ide_mac_helper::signed;
use ide_ui_settings::Setup;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSBundle, NSString, NSURL};
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use splat_i18n::tf;

/// One of them, by the release's identifier and the name the user reads.
#[derive(Clone, Copy)]
pub(crate) struct HelperProgram {
    pub(crate) id: &'static str,
    pub(crate) name: &'static str,
}

pub(crate) const SOURCES: HelperProgram = HelperProgram {
    id: ide_product::SOURCES_BUNDLE_ID,
    name: ide_product::SOURCES_NAME,
};
pub(crate) const CONTROL: HelperProgram = HelperProgram {
    id: ide_product::CONTROL_BUNDLE_ID,
    name: ide_product::CONTROL_NAME,
};

/// Whether this is a self-test's app, which registers nothing and opens nothing outside.
pub(crate) fn is_selftest() -> bool {
    std::env::var_os(ide_server::HOME_VAR).is_some()
}

impl HelperProgram {
    /// The name launchd knows this build's program by.
    pub(crate) fn service(self) -> Option<String> {
        let own = NSBundle::mainBundle().bundleIdentifier()?.to_string();
        signed::variant(&own, ide_product::BUNDLE_ID).map(|variant| signed::service(self.id, variant))
    }

    /// What launchd is told of the program, if the bundle has it.
    fn agent(self) -> Option<Retained<SMAppService>> {
        ide_core::main_guard::blocking("asking macOS about a program with rights of its own");
        let plist = format!("{}.plist", self.service()?);
        let bundle = PathBuf::from(NSBundle::mainBundle().bundlePath().to_string());
        if !bundle.join("Contents/Library/LaunchAgents").join(&plist).exists() {
            return None;
        }
        // SAFETY: Any name is valid; one macOS does not find yields a service whose status says so.
        Some(unsafe { SMAppService::agentServiceWithPlistName(&NSString::from_str(&plist)) })
    }

    fn stands(self) -> Setup {
        // SAFETY: Reading a service's status has no preconditions.
        match self.agent().map(|agent| unsafe { agent.status() }) {
            None => Setup::Missing,
            Some(SMAppServiceStatus::Enabled) => Setup::On,
            Some(SMAppServiceStatus::RequiresApproval) => Setup::NeedsApproval,
            Some(_) => Setup::Off,
        }
    }

    fn register(self, on: bool) -> Result<(), Explained> {
        let missing = || {
            Explained(tf(
                "Das Hilfsprogramm „{}“ fehlt in diesem Programmpaket.",
                &[self.name],
            ))
        };
        let agent = self.agent().ok_or_else(missing)?;
        // SAFETY: Registering and unregistering an agent of this app's own bundle has no preconditions.
        let done = unsafe {
            if on {
                agent.registerAndReturnError()
            } else {
                agent.unregisterAndReturnError()
            }
        };
        match done {
            // The page says by itself what the user has to allow.
            Err(_) if on && self.stands() == Setup::NeedsApproval => Ok(()),
            done => done.map_err(|error| Explained(error.localizedDescription().to_string())),
        }
    }

    /// Asks macOS off the main thread how the program stands.
    pub(crate) fn setup(self, then: Box<dyn FnOnce(Setup)>) {
        aside(move || self.stands(), then);
    }

    /// Lets macOS start the program when it is asked, or no longer, off the main thread.
    pub(crate) fn set_up(self, on: bool, then: Box<dyn FnOnce(Result<(), Explained>)>) {
        aside(move || self.register(on), then);
    }
}

/// Runs `work` off the main thread and hands what it found to `then` on it.
fn aside<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, then: Box<dyn FnOnce(T)>) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let then = dispatch2::MainThreadBound::new(then, mtm);
    crate::server_link::off_main(move || {
        let found = work();
        main_soon(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                then.into_inner(mtm)(found);
            }
        });
    });
}

/// The page `named` of System Settings' privacy, as macOS addresses it.
pub(crate) fn privacy(named: &str) -> String {
    format!("x-apple.systempreferences:com.apple.preference.security?{named}")
}

pub(crate) fn open_login_items() {
    // SAFETY: Opening System Settings at the login items has no preconditions.
    unsafe { SMAppService::openSystemSettingsLoginItems() };
}

/// Whether `address` opened.
pub(crate) fn open_address(address: &str) -> bool {
    let url = NSURL::URLWithString(&NSString::from_str(address));
    url.is_some_and(|url| NSWorkspace::sharedWorkspace().openURL(&url))
}
