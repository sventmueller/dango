//! Lending a server the browser for a sign-in: the browser comes back to this Mac, whichever server signs in.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ide_connectors::address::{NotOutward, leads_outward};
use ide_core::main_thread::main_soon;
use ide_oauth::{Halt, Returned, callback, listen};
use ide_ui_common::util::ns;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::NSURL;
use splat_i18n::{t, tf};

/// How long the user may take in the browser.
const PATIENCE: Duration = Duration::from_secs(600);

/// A sign-in in the browser that the page waits for.
#[derive(Debug, Clone)]
pub(crate) struct Waiting {
    pub(crate) state: String,
    stopped: Arc<AtomicBool>,
}

impl Waiting {
    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }
}

/// Why a sign-in in the browser brought nothing back.
#[derive(Debug)]
pub(crate) enum NotReturned {
    Halted(Halt),
    /// The page was not opened, as its address leads into the user's own network or nowhere.
    NotOpened(NotOutward),
}

/// Opens `address` and has `then` know on the main thread what the browser brought back to `port`.
pub(crate) fn sign_in(
    address: String,
    port: u16,
    state: String,
    then: impl FnOnce(Result<Returned, NotReturned>) + Send + 'static,
) -> Waiting {
    let waiting = Waiting {
        state: state.clone(),
        stopped: Arc::default(),
    };
    let stopped = Arc::clone(&waiting.stopped);
    let page = t("Anmeldung abgeschlossen. Du kannst dieses Fenster schließen und zur App zurückkehren.");
    let wait = move || {
        let is_stopped = || stopped.load(Ordering::Relaxed);
        let returned = listen(port).map_err(NotReturned::Halted).and_then(|listener| {
            may_open(&address).map_err(NotReturned::NotOpened)?;
            if !is_stopped() {
                main_soon(move || open(&address));
            }
            callback(&listener, &state, PATIENCE, &is_stopped, page).map_err(NotReturned::Halted)
        });
        main_soon(move || then(returned));
    };
    if let Err(why) = ide_ui_common::util::spawn("connector-sign-in", wait) {
        ide_core::diag::report("waiting for the browser", why);
    }
    waiting
}

/// Whether the browser may go to `address`, which a service named: the server that signs in cannot tell where a name
/// leads from this Mac.
fn may_open(address: &str) -> Result<(), NotOutward> {
    #[cfg(feature = "selftest")]
    if selftest_probe::opened() {
        return Ok(());
    }
    leads_outward(address)
}

/// Opens a page of the web; another scheme would reach whichever app claims it.
fn open(address: &str) {
    #[cfg(feature = "selftest")]
    if selftest_probe::opened() {
        return;
    }
    if !address.starts_with("https://") {
        return;
    }
    if let Some(url) = NSURL::URLWithString(&ns(address)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

/// Why the browser brought nothing back; none where the user stopped it.
pub(crate) fn why(not: &NotReturned) -> Option<String> {
    let halt = match not {
        NotReturned::Halted(halt) => halt,
        NotReturned::NotOpened(NotOutward::Inward) => {
            let why = t("Die Anmeldeseite des Dienstes liegt in einem privaten Netz und wurde deshalb nicht geöffnet.");
            return Some(why.to_owned());
        }
        NotReturned::NotOpened(NotOutward::Unknown(error)) => {
            let error = error.to_string();
            return Some(tf("Die Anmeldeseite des Dienstes wurde nicht gefunden: {}", &[&error]));
        }
    };
    Some(match halt {
        Halt::Cancelled => return None,
        Halt::Denied => t("Die Anmeldung wurde im Browser abgelehnt.").to_owned(),
        Halt::Expired => t("Die Anmeldung ist abgelaufen; starte sie neu.").to_owned(),
        Halt::StateMismatch => {
            t("Die Antwort des Browsers gehörte zu einer anderen Anmeldung und wurde nicht angenommen.").to_owned()
        }
        Halt::PortInUse(port) => tf(
            "Port {} ist von einem anderen Programm belegt; über ihn kehrt der Browser zur App zurück.",
            &[&port.to_string()],
        ),
        Halt::Refused(reason) => tf("Der Dienst hat die Anmeldung abgelehnt: {}", &[reason]),
    })
}

#[cfg(feature = "selftest")]
mod selftest_probe;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_in_the_own_network_is_not_opened_and_the_user_hears_why() {
        let refused = may_open("https://nas.local/authorize").unwrap_err();
        assert!(matches!(refused, NotOutward::Inward));
        assert!(why(&NotReturned::NotOpened(refused)).is_some());
        assert!(why(&NotReturned::Halted(Halt::Cancelled)).is_none());
    }
}
