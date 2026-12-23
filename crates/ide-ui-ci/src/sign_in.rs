//! The sign-in through the browser that a panel waits for, and whether a service offers one at all.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ide_ci::Forge;
use splat_i18n::t;

/// The sign-in through the browser of one panel, of which one waits at a time.
#[derive(Default)]
pub(crate) struct SignIn {
    waiting: RefCell<Option<Login>>,
}

struct Login {
    ticket: Ticket,
    /// The code the user types on GitHub; `None` for GitLab.
    code: Option<String>,
}

impl SignIn {
    pub(crate) fn is_waiting(&self) -> bool {
        self.waiting.borrow().is_some()
    }

    /// The code to type while a login waits, if it has one.
    pub(crate) fn code(&self) -> Option<Option<String>> {
        self.waiting.borrow().as_ref().map(|login| login.code.clone())
    }

    pub(crate) fn begin(&self, ticket: Ticket) {
        *self.waiting.borrow_mut() = Some(Login { ticket, code: None });
    }

    /// Whether `ticket` names the login that waits now.
    pub(crate) fn is_current(&self, ticket: &Ticket) -> bool {
        let waiting = self.waiting.borrow();
        waiting
            .as_ref()
            .is_some_and(|login| login.ticket.serial == ticket.serial)
    }

    pub(crate) fn set_code(&self, code: &str) {
        if let Some(login) = self.waiting.borrow_mut().as_mut() {
            login.code = Some(code.to_string());
        }
    }

    /// Stops the login that waits, so its worker lets go.
    pub(crate) fn stop(&self) {
        if let Some(login) = self.waiting.take() {
            login.ticket.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Ends the login `ticket` names; false for one that was stopped meanwhile.
    pub(crate) fn end(&self, ticket: &Ticket) -> bool {
        let current = self.is_current(ticket);
        if current {
            self.waiting.take();
        }
        current
    }
}

/// Names one login, so what an earlier, stopped one finds later changes nothing, and stops it.
#[derive(Clone)]
pub(crate) struct Ticket {
    serial: u64,
    pub(crate) cancel: Arc<AtomicBool>,
}

impl Ticket {
    pub(crate) fn new(serial: u64) -> Ticket {
        Ticket {
            serial,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    pub(crate) fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// Whether the browser login can start for `forge`; else the note that says why not.
pub(crate) fn availability(forge: &Forge) -> Result<(), &'static str> {
    let unregistered = ide_ci::is_public_host(forge) && ide_ci::product_client(forge).is_none();
    if unregistered || !ide_ci::signs_in_by_browser(forge) {
        return Err(t("Browser-Anmeldung noch nicht eingerichtet"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browser_login_waits_for_the_products_apps_on_the_public_hosts_only() {
        let forge = |url: &str, rules: &[ide_ci::HostRule]| ide_ci::candidates(url, rules).remove(0);
        for url in ["git@github.com:a/b.git", "https://gitlab.com/a/b.git"] {
            assert_eq!(
                availability(&forge(url, &[])),
                Err(t("Browser-Anmeldung noch nicht eingerichtet")),
                "{url}"
            );
        }
        let rules = [ide_ci::HostRule::parse("git.example.com=gitlab").unwrap()];
        assert_eq!(availability(&forge("https://git.example.com/a/b.git", &rules)), Ok(()));
        assert!(availability(&forge("https://codeberg.org/a/b.git", &[])).is_err());
    }

    #[test]
    fn a_stopped_login_ends_nothing_when_its_answer_comes_late() {
        let ticket = |serial| Ticket {
            serial,
            cancel: Arc::new(AtomicBool::new(false)),
        };
        let sign_in = SignIn::default();
        let first = ticket(1);
        sign_in.begin(first.clone());
        sign_in.set_code("AB-12");
        assert_eq!(sign_in.code(), Some(Some("AB-12".into())));
        sign_in.stop();
        assert!(first.stopped() && !sign_in.is_waiting());
        let second = ticket(2);
        sign_in.begin(second.clone());
        assert!(!sign_in.end(&first), "the late answer of the stopped one");
        assert!(sign_in.is_current(&second) && sign_in.code() == Some(None));
        assert!(sign_in.end(&second) && !sign_in.is_waiting());
    }
}
