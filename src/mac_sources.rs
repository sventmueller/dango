//! The app's side of the Mac's sources (docs/phase-44.md, E640–E642): it asks the server how they stand and opens a draft in its app.

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

use std::time::Duration;

use ide_core::explain::Explained;
use ide_mac_sources::draft::MessageDraft;
use ide_mac_sources::settings::{Call, MacSources};
use ide_mac_sources::words;
use ide_ui_mac_sources::{Pane, SourcesPage, Then};
use ide_ui_settings::Setup;
use ide_wire::capability::MAC_SOURCES;
use ide_wire::{Event, Reply};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSView};
use objc2_foundation::NSString;
use splat_i18n::{t, tf};

use crate::app_host::AppHost;
use crate::helper_program::{SOURCES, is_selftest, open_address, open_login_items, privacy};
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

/// The page of System Settings `pane` as macOS addresses it; none for the one `SMAppService` opens itself.
fn address(pane: Pane) -> Option<String> {
    match pane {
        Pane::Background => None,
        Pane::Calendars => Some(privacy("Privacy_Calendars")),
        Pane::Reminders => Some(privacy("Privacy_Reminders")),
        Pane::Contacts => Some(privacy("Privacy_Contacts")),
        Pane::FullDiskAccess => Some(privacy("Privacy_AllFiles")),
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
        open_address(address)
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
        SOURCES.setup(then);
    }

    fn set_up(&self, on: bool, then: Box<dyn FnOnce(Result<(), Explained>)>) {
        #[cfg(feature = "selftest")]
        if is_selftest() {
            self.context().mac_sources().is_on.set(on);
            return then(Ok(()));
        }
        SOURCES.set_up(on, then);
    }

    fn refuses(&self) -> Option<String> {
        let client = self.context().server().client();
        let lacks = client.is_some_and(|client| !client.can(MAC_SOURCES));
        lacks.then(|| t("Dieser Server kennt die Mac-Quellen nicht. Starte ihn unter „Server“ neu.").to_owned())
    }

    fn ask(&self, call: Call, then: Then) {
        if call == (Call::ChooseChats {})
            && let (Some(mtm), Some(service)) = (MainThreadMarker::new(), SOURCES.service())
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
                self.open_outside(&address);
            }
            None => open_login_items(),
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
