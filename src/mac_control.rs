//! The app's side of the use of the Mac by agents (docs/phase-45.md, E655–E662): it asks the server how it stands and
//! sends the user to System Settings for the rights of its program.

use std::time::Duration;

use ide_core::explain::Explained;
use ide_mac_control::settings::{Call, MacControl};
use ide_ui_mac_control::{ControlPage, Pane, Then};
use ide_ui_settings::Setup;
use ide_wire::capability::MAC_CONTROL;
use ide_wire::{Event, Reply};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use splat_i18n::t;

use crate::app_host::AppHost;
#[cfg(feature = "selftest")]
use crate::helper_program::is_selftest;
use crate::helper_program::{CONTROL, open_address, open_login_items, privacy};
use crate::server_workspaces::Failure;

/// How long the server may take, as launchd may have to start the program first.
const PATIENCE: Duration = Duration::from_secs(30);

/// Takes the news of it and says whether `event` was one.
pub(crate) fn heard(event: Option<&Event>) -> bool {
    let is_ours = matches!(event, Some(Event::Addon { addon, .. }) if addon == MAC_CONTROL);
    if is_ours {
        ide_ui_mac_control::changed();
    }
    is_ours
}

/// What the server's `reply` says.
fn read(reply: Result<Reply, Failure>) -> Result<MacControl, Explained> {
    match reply {
        Ok(Reply::Answer(Some(content))) => content.read().map_err(|why| Explained(why.to_string())),
        Ok(other) => Err(Explained(Failure::unexpected(&other).to_string())),
        Err(why) => Err(Explained(why.to_string())),
    }
}

impl ide_ui_mac_control::Host for AppHost {
    fn setup(&self, then: Box<dyn FnOnce(Setup)>) {
        #[cfg(feature = "selftest")]
        if is_selftest() {
            let is_on = self.context().mac_control().is_on.get();
            return then(if is_on { Setup::On } else { Setup::Off });
        }
        CONTROL.setup(then);
    }

    fn set_up(&self, on: bool, then: Box<dyn FnOnce(Result<(), Explained>)>) {
        #[cfg(feature = "selftest")]
        if is_selftest() {
            self.context().mac_control().is_on.set(on);
            return then(Ok(()));
        }
        CONTROL.set_up(on, then);
    }

    fn refuses(&self) -> Option<String> {
        let client = self.context().server().client();
        let lacks = client.is_some_and(|client| !client.can(MAC_CONTROL));
        lacks.then(|| t("Dieser Server kennt die Mac-Bedienung nicht. Starte ihn unter „Server“ neu.").to_owned())
    }

    fn ask(&self, call: Call, then: Then) {
        match ide_wire::Call::addon(MAC_CONTROL, &call) {
            Ok(call) => {
                let answered = move |_: &_, reply| then(read(reply));
                crate::server_workspaces::ask_patiently(&self.context(), None, call, PATIENCE, answered);
            }
            Err(why) => then(Err(Explained(why.to_string()))),
        }
    }

    fn open_settings(&self, pane: Pane) {
        let address = match pane {
            Pane::Background => return open_login_items(),
            Pane::Accessibility => privacy("Privacy_Accessibility"),
            Pane::ScreenRecording => privacy("Privacy_ScreenCapture"),
        };
        #[cfg(feature = "selftest")]
        if is_selftest() {
            return self.context().mac_control().opened.borrow_mut().push(address);
        }
        open_address(&address);
    }
}

struct Page(Retained<ControlPage>);

impl ide_ui_settings::OutsidePage for Page {
    fn view(&self) -> Retained<NSView> {
        self.0.view()
    }
}

impl ide_ui_settings::MacControlHost for AppHost {
    fn mac_control(&self, mtm: MainThreadMarker) -> Box<dyn ide_ui_settings::OutsidePage> {
        Box::new(Page(ControlPage::new(mtm)))
    }
}
