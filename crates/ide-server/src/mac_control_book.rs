//! What the hub keeps of the use of other apps (docs/phase-45.md, E658, E661–E663): the program that does it, what the
//! user allowed and what agents did lately; `mac_control` and `tools::mac` work on it.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use ide_core::LockRepairing;
use ide_mac_control::Helper;
use ide_mac_control::settings::{Allowed, MacStep};
use ide_mac_control::wire::Refused;
use ide_secrets::SecretStore;
use serde::{Deserialize, Serialize};

/// Where the switch and what the user allowed for good are kept.
const ACCOUNT: &str = "mac-control";
/// How many steps are remembered, and how much the user can allow, the oldest leaving first.
pub(crate) const STEPS: usize = 50;
const ALLOWED: usize = 200;
const GRANTS: usize = 256;

/// What the user let the agent of one thread do in one app, until the thread or the server ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Grant {
    Look,
    /// Every step without another question.
    Use,
}

/// What survives the server, kept where no agent can change it as it could a file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    on: bool,
    allowed: Vec<Allowed>,
}

#[derive(Default)]
struct Given {
    /// None before it was read.
    stored: Option<Stored>,
    /// The agent's key, the app's identifier and what the user let it do.
    grants: Vec<(String, String, Grant)>,
    /// The agents the user stopped, who are asked for again even where something is allowed for good.
    halted: HashSet<String>,
    /// How often the user took something back.
    taken_back: u64,
}

#[derive(Default)]
pub(crate) struct MacControl {
    kept: OnceLock<Kept>,
    given: Mutex<Given>,
    steps: Mutex<Vec<MacStep>>,
}

struct Kept {
    helper: Arc<dyn Helper>,
    secrets: Arc<dyn SecretStore>,
}

impl MacControl {
    pub(crate) fn keep(&self, helper: Arc<dyn Helper>, secrets: Arc<dyn SecretStore>) {
        drop(self.kept.set(Kept { helper, secrets }));
    }

    pub(crate) fn is_kept(&self) -> bool {
        self.kept.get().is_some()
    }

    pub(crate) fn helper(&self) -> Result<&dyn Helper, Refused> {
        self.kept.get().map(|kept| &*kept.helper).ok_or(Refused::Away)
    }

    fn given<R>(&self, work: impl FnOnce(&mut Given, &Stored) -> R) -> R {
        let mut given = self.given.lock_repairing("what agents may do on the Mac", |_| {});
        if given.stored.is_none() {
            given.stored = self.read().ok();
        }
        // Nothing is allowed where it cannot be read, and the next question tries again.
        let stored = given.stored.clone().unwrap_or_default();
        work(&mut given, &stored)
    }

    /// What was kept, or why it cannot be read now.
    fn read(&self) -> Result<Stored, Refused> {
        let kept = self.kept.get().ok_or(Refused::Away)?;
        let told = |why: &dyn std::fmt::Display| ide_core::diag::report("what agents may do on the Mac", why);
        match kept.secrets.get(ACCOUNT) {
            Ok(Some(text)) => Ok((serde_json::from_str(&text).inspect_err(|why| told(why))).unwrap_or_default()),
            Ok(None) => Ok(Stored::default()),
            Err(why) => {
                told(&why);
                Err(Refused::Failed { why: why.to_string() })
            }
        }
    }

    /// Changes what is kept; where that fails, or what was kept before cannot be read, all of it stays as it was.
    fn change(&self, change: impl FnOnce(&mut Given, &mut Stored)) -> Result<(), Refused> {
        let kept = self.kept.get().ok_or(Refused::Away)?;
        self.given(|given, _| {
            let mut changed = match &given.stored {
                Some(stored) => stored.clone(),
                None => self.read()?,
            };
            change(given, &mut changed);
            let failed = |why: String| Refused::Failed { why };
            let text = serde_json::to_string(&changed).map_err(|error| failed(error.to_string()))?;
            (kept.secrets.set(ACCOUNT, &text)).map_err(|error| failed(error.to_string()))?;
            given.stored = Some(changed);
            Ok(())
        })
    }

    pub(crate) fn is_on(&self) -> bool {
        self.is_kept() && self.given(|_, stored| stored.on)
    }

    pub(crate) fn switch(&self, on: bool) -> Result<(), Refused> {
        self.change(|given, stored| {
            given.grants.clear();
            given.taken_back += 1;
            stored.on = on;
        })
    }

    pub(crate) fn allowed(&self) -> Vec<Allowed> {
        self.given(|_, stored| stored.allowed.clone())
    }

    /// How often the user took something back, for [`grant`](Self::grant) and [`allow`](Self::allow).
    pub(crate) fn taken_back(&self) -> u64 {
        self.given(|given, _| given.taken_back)
    }

    /// Whether the user let every agent of `project` look at `app` for good.
    pub(crate) fn is_allowed(&self, project: &Path, app: &str) -> bool {
        self.given(|_, stored| (stored.allowed.iter()).any(|allowed| allowed.app == app && allowed.project == project))
    }

    /// Whether the agent `key` may look at `app` without a question, which is allowed `for_good` or to it alone.
    pub(crate) fn may_look(&self, key: &str, app: &str, for_good: bool) -> bool {
        self.given(|given, _| {
            let once = given.grants.iter().any(|(by, of, _)| by == key && of == app);
            !given.halted.contains(key) && (once || for_good)
        })
    }

    pub(crate) fn may_use(&self, key: &str, app: &str) -> bool {
        self.given(|given, _| {
            let mut grants = given.grants.iter();
            !given.halted.contains(key) && grants.any(|(by, of, grant)| by == key && of == app && *grant == Grant::Use)
        })
    }

    /// Lets the agent `key` do `grant` in `app`, unless the user took something back since `asked`.
    pub(crate) fn grant(&self, asked: u64, key: &str, app: &str, grant: Grant) {
        self.given(|given, _| {
            if given.taken_back != asked {
                return;
            }
            given.halted.remove(key);
            given
                .grants
                .retain(|(by, of, had)| !(by == key && of == app && *had == grant));
            given.grants.push((key.to_owned(), app.to_owned(), grant));
            let over = given.grants.len().saturating_sub(GRANTS);
            given.grants.drain(..over);
        });
    }

    /// Lets every agent look at an app for good, unless the user took something back since `asked`.
    pub(crate) fn allow(&self, asked: u64, allowed: Allowed) -> Result<(), Refused> {
        self.change(|given, stored| {
            if given.taken_back != asked {
                return;
            }
            let is_same = |other: &Allowed| other.app == allowed.app && other.project == allowed.project;
            stored.allowed.retain(|other| !is_same(other));
            stored.allowed.push(allowed);
            let over = stored.allowed.len().saturating_sub(ALLOWED);
            stored.allowed.drain(..over);
        })
    }

    pub(crate) fn forget(&self, project: &Path, app: &str) -> Result<(), Refused> {
        self.change(|given, stored| {
            given.grants.retain(|(_, of, _)| of != app);
            given.taken_back += 1;
            (stored.allowed).retain(|allowed| !(allowed.app == app && allowed.project == project));
        })
    }

    /// Takes back all the user allowed.
    pub(crate) fn forget_all(&self) -> Result<(), Refused> {
        if !self.is_kept() {
            return Ok(());
        }
        self.change(|given, stored| {
            given.grants.clear();
            given.taken_back += 1;
            stored.allowed.clear();
        })
    }

    /// The user stopped the agent `key`.
    pub(crate) fn halt(&self, key: &str) {
        self.given(|given, _| {
            given.grants.retain(|(by, ..)| by != key);
            given.halted.insert(key.to_owned());
        });
    }

    pub(crate) fn add_step(&self, step: MacStep) {
        let mut steps = self.steps.lock_repairing("what agents did on the Mac", |_| {});
        steps.push(step);
        let over = steps.len().saturating_sub(STEPS);
        steps.drain(..over);
    }

    pub(crate) fn steps(&self) -> Vec<MacStep> {
        self.steps.lock_repairing("what agents did on the Mac", |_| {}).clone()
    }
}

#[cfg(test)]
mod tests {
    use ide_mac_control::stand_in::Mac;

    use super::*;

    fn book(secrets: &Arc<ide_secrets::Memory>) -> MacControl {
        let book = MacControl::default();
        book.keep(Arc::new(Mac::open()), secrets.clone());
        book
    }

    fn allowed() -> Allowed {
        Allowed {
            project: "/p".into(),
            app: "a.b".into(),
            name: "A".into(),
        }
    }

    #[test]
    fn what_is_allowed_for_good_survives_the_server_and_what_a_thread_may_does_not() {
        let secrets = Arc::new(ide_secrets::Memory::default());
        let first = book(&secrets);
        assert!(!first.is_on());
        first.switch(true).unwrap();
        first.allow(first.taken_back(), allowed()).unwrap();
        first.grant(first.taken_back(), "k", "a.b", Grant::Use);
        let project = Path::new("/p");
        assert!(first.may_use("k", "a.b") && !first.may_use("other", "a.b"));
        let second = book(&secrets);
        assert!(second.is_on() && second.is_allowed(project, "a.b"));
        assert!(!second.may_use("k", "a.b") && !second.is_allowed(Path::new("/other"), "a.b"));
    }

    #[test]
    fn an_answer_that_comes_after_the_user_took_something_back_allows_nothing() {
        let book = book(&Arc::default());
        let asked = book.taken_back();
        book.switch(false).unwrap();
        book.allow(asked, allowed()).unwrap();
        book.grant(asked, "k", "a.b", Grant::Look);
        assert!(!book.is_allowed(Path::new("/p"), "a.b") && !book.may_look("k", "a.b", false));
    }

    #[test]
    fn a_stopped_agent_is_asked_for_again_though_the_app_is_allowed_for_good() {
        let book = book(&Arc::default());
        book.allow(book.taken_back(), allowed()).unwrap();
        book.grant(book.taken_back(), "k", "a.b", Grant::Use);
        book.halt("k");
        assert!(!book.may_look("k", "a.b", true) && !book.may_use("k", "a.b"));
        assert!(book.may_look("other", "a.b", true));
        book.grant(book.taken_back(), "k", "a.b", Grant::Look);
        assert!(book.may_look("k", "a.b", true) && !book.may_use("k", "a.b"));
    }

    /// Secrets that can be locked, as the keychain is at times.
    #[derive(Default)]
    struct Lockable(ide_secrets::Memory, std::sync::atomic::AtomicBool);

    impl SecretStore for Lockable {
        fn get(&self, account: &str) -> Result<Option<String>, ide_secrets::SecretError> {
            if self.1.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(ide_secrets::SecretError::other("locked".into()));
            }
            self.0.get(account)
        }

        fn set(&self, account: &str, secret: &str) -> Result<(), ide_secrets::SecretError> {
            self.0.set(account, secret)
        }

        fn delete(&self, account: &str) -> Result<(), ide_secrets::SecretError> {
            self.0.delete(account)
        }

        fn turn(&self, account: &str) -> ide_secrets::Turn<'_> {
            self.0.turn(account)
        }
    }

    #[test]
    fn what_cannot_be_read_for_a_while_is_not_written_over() {
        let secrets = Arc::new(Lockable::default());
        let open = || {
            let book = MacControl::default();
            book.keep(Arc::new(Mac::open()), secrets.clone());
            book
        };
        let first = open();
        first.allow(first.taken_back(), allowed()).unwrap();
        let lock = |on| secrets.1.store(on, std::sync::atomic::Ordering::SeqCst);
        lock(true);
        let second = open();
        assert!(!second.is_allowed(Path::new("/p"), "a.b") && second.switch(true).is_err());
        lock(false);
        second.switch(true).unwrap();
        assert!(second.is_on() && second.is_allowed(Path::new("/p"), "a.b"));
    }
}
