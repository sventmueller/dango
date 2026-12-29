//! The app's side of the Mac's sources (docs/phase-44.md, E640–E642): it registers their program with macOS, asks the
//! server how they stand and opens a draft in its app.

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

use std::path::PathBuf;
use std::time::Duration;

use ide_core::explain::Explained;
use ide_core::main_thread::main_soon;
use ide_mac_sources::draft::MessageDraft;
use ide_mac_sources::settings::{Call, MacSources};
use ide_mac_sources::{signed, words};
use ide_ui_mac_sources::{Pane, Setup, SourcesPage, Then};
use ide_wire::capability::MAC_SOURCES;
use ide_wire::{Event, Reply};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSView, NSWorkspace};
use objc2_foundation::{NSBundle, NSString, NSURL};
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use splat_i18n::{t, tf};

use crate::app_host::AppHost;
use crate::server_workspaces::Failure;

/// How long the server may take, as macOS asks the user for a source meanwhile.
const PATIENCE: Duration = Duration::from_secs(150);

/// Takes the news of the sources and says whether `event` was one.
pub(crate) fn heard(event: Option<&Event>) -> bool {
    let is_ours = matches!(event, Some(Event::Addon { addon, .. }) if addon == MAC_SOURCES);
    if is_ours {
        ide_ui_mac_sources::changed();
    }
    is_ours
}

/// Whether this is a self-test's app, which registers nothing and opens nothing outside.
fn is_selftest() -> bool {
    std::env::var_os(ide_server::HOME_VAR).is_some()
}

/// The name launchd knows this build's program by.
fn service() -> Option<String> {
    let own = NSBundle::mainBundle().bundleIdentifier()?.to_string();
    signed::variant(&own, ide_product::BUNDLE_ID).map(signed::service)
}

/// What launchd is told of the program, if the bundle has it.
fn agent() -> Option<Retained<SMAppService>> {
    ide_core::main_guard::blocking("asking macOS about the reader of the Mac's sources");
    let plist = format!("{}.plist", service()?);
    let bundle = PathBuf::from(NSBundle::mainBundle().bundlePath().to_string());
    if !bundle.join("Contents/Library/LaunchAgents").join(&plist).exists() {
        return None;
    }
    // SAFETY: Any name is valid; one macOS does not find yields a service whose status says so.
    Some(unsafe { SMAppService::agentServiceWithPlistName(&NSString::from_str(&plist)) })
}

fn setup() -> Setup {
    // SAFETY: Reading a service's status has no preconditions.
    match agent().map(|agent| unsafe { agent.status() }) {
        None => Setup::Missing,
        Some(SMAppServiceStatus::Enabled) => Setup::On,
        Some(SMAppServiceStatus::RequiresApproval) => Setup::NeedsApproval,
        Some(_) => Setup::Off,
    }
}

fn set_up(on: bool) -> Result<(), Explained> {
    let missing = || {
        Explained(tf(
            "Das Hilfsprogramm „{}“ fehlt in diesem Programmpaket.",
            &[ide_product::SOURCES_NAME],
        ))
    };
    let agent = agent().ok_or_else(missing)?;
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
        Err(_) if on && setup() == Setup::NeedsApproval => Ok(()),
        done => done.map_err(|error| Explained(error.localizedDescription().to_string())),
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

/// The page of System Settings `pane` as macOS addresses it; none for the one `SMAppService` opens itself.
fn address(pane: Pane) -> Option<&'static str> {
    match pane {
        Pane::Background => None,
        Pane::Calendars => Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Calendars"),
        Pane::Reminders => Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Reminders"),
        Pane::Contacts => Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Contacts"),
        Pane::FullDiskAccess => Some("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles"),
    }
}

impl AppHost {
    /// Whether `address` opened.
    fn open_outside(&self, address: &str) -> bool {
        if is_selftest() {
            #[cfg(feature = "selftest")]
            (self.context().mac_sources().opened.borrow_mut()).push(address.to_owned());
            return true;
        }
        let url = NSURL::URLWithString(&NSString::from_str(address));
        url.is_some_and(|url| NSWorkspace::sharedWorkspace().openURL(&url))
    }
}

/// What the server's `reply` says.
fn read(reply: Result<Reply, Failure>) -> Result<MacSources, Explained> {
    match reply {
        Ok(Reply::Answer(Some(content))) => content.read().map_err(|why| Explained(why.to_string())),
        Ok(other) => Err(Explained(Failure::unexpected(&other).to_string())),
        Err(why) => Err(Explained(why.to_string())),
    }
}

impl ide_ui_mac_sources::Host for AppHost {
    fn setup(&self, then: Box<dyn FnOnce(Setup)>) {
        #[cfg(feature = "selftest")]
        if is_selftest() {
            let is_on = self.context().mac_sources().is_on.get();
            return then(if is_on { Setup::On } else { Setup::Off });
        }
        aside(setup, then);
    }

    fn set_up(&self, on: bool, then: Box<dyn FnOnce(Result<(), Explained>)>) {
        #[cfg(feature = "selftest")]
        if is_selftest() {
            self.context().mac_sources().is_on.set(on);
            return then(Ok(()));
        }
        aside(move || set_up(on), then);
    }

    fn refuses(&self) -> Option<String> {
        let client = self.context().server().client();
        let lacks = client.is_some_and(|client| !client.can(MAC_SOURCES));
        lacks.then(|| t("Dieser Server kennt die Mac-Quellen nicht. Starte ihn unter „Server“ neu.").to_owned())
    }

    fn ask(&self, call: Call, then: Then) {
        if call == (Call::ChooseChats {})
            && let (Some(mtm), Some(service)) = (MainThreadMarker::new(), service())
        {
            // macOS brings the other program's window to the front only where the active app lets it.
            NSApplication::sharedApplication(mtm)
                .yieldActivationToApplicationWithBundleIdentifier(&NSString::from_str(&service));
        }
        match ide_wire::Call::addon(MAC_SOURCES, &call) {
            Ok(call) => {
                let answered = move |_: &_, reply| then(read(reply));
                crate::server_workspaces::ask_patiently(&self.context(), None, call, PATIENCE, answered);
            }
            Err(why) => then(Err(Explained(why.to_string()))),
        }
    }

    fn open_settings(&self, pane: Pane) {
        match address(pane) {
            Some(address) => {
                self.open_outside(address);
            }
            // SAFETY: Opening System Settings at the login items has no preconditions.
            None => unsafe { SMAppService::openSystemSettingsLoginItems() },
        }
    }

    fn open_draft(&self, draft: &MessageDraft, text: &str) -> Result<(), Explained> {
        if self.open_outside(&draft.url(text)) {
            return Ok(());
        }
        let app = words::app_name(draft.app);
        Err(Explained(tf("„{}“ lässt sich auf diesem Mac nicht öffnen.", &[app])))
    }
}

struct Page(Retained<SourcesPage>);

impl ide_ui_settings::OutsidePage for Page {
    fn view(&self) -> Retained<NSView> {
        self.0.view()
    }
}

impl ide_ui_settings::MacSourcesHost for AppHost {
    fn mac_sources(&self, mtm: MainThreadMarker) -> Box<dyn ide_ui_settings::OutsidePage> {
        Box::new(Page(SourcesPage::new(mtm)))
    }
}
