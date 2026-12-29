//! Where the app keeps what must not be in its settings — CI tokens, provider keys, dictation keys: the login
//! keychain under the app's service, one account per secret, or memory for tests and the self-test.
//!
//! ```
//! use ide_secrets::{Memory, SecretStore};
//!
//! let store = Memory::default();
//! store.set("ci:github.com", "token")?;
//! assert_eq!(store.get("ci:github.com")?.as_deref(), Some("token"));
//! store.delete("ci:github.com")?;
//! assert_eq!(store.get("ci:github.com")?, None);
//! # Ok::<(), ide_secrets::SecretError>(())
//! ```

#![forbid(unsafe_code)]

mod bounded;
mod once;
#[cfg(target_vendor = "apple")]
mod protected;
mod remembered;
mod turns;

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, LazyLock, Mutex};

use ide_core::LockIgnoringPoison;
use zeroize::Zeroizing;

pub use bounded::{Bounded, Read, keychain_lane};
pub use once::Once;
#[cfg(target_vendor = "apple")]
pub use protected::Protected;
pub use remembered::Remembered;
pub use turns::{Turn, Turns};

/// errSecItemNotFound.
#[cfg(target_vendor = "apple")]
const NOT_FOUND: i32 = -25300;

/// Why the keychain refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretError {
    /// The keychain's status code.
    pub(crate) status: i32,
    /// What the system says about it.
    pub(crate) message: String,
}

impl SecretError {
    /// The refusal of a store without status codes, for `why`.
    pub fn other(why: String) -> SecretError {
        SecretError {
            status: 0,
            message: why,
        }
    }
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the keychain refused ({}): {}", self.status, self.message)
    }
}

impl ide_core::explain::Explain for SecretError {
    fn explain(&self) -> String {
        splat_i18n::tf("Der Schlüsselbund lehnt ab: {}", &[&self.message])
    }
}

impl std::error::Error for SecretError {}

#[cfg(target_vendor = "apple")]
impl From<security_framework::base::Error> for SecretError {
    fn from(error: security_framework::base::Error) -> SecretError {
        SecretError {
            status: error.code(),
            message: error.to_string(),
        }
    }
}

pub trait SecretStore: Send + Sync {
    fn get(&self, account: &str) -> Result<Option<String>, SecretError>;
    /// Saves `secret` for `account`, in place of what was there.
    fn set(&self, account: &str, secret: &str) -> Result<(), SecretError>;
    /// Forgets the secret of `account`; nothing to forget is no error.
    fn delete(&self, account: &str) -> Result<(), SecretError>;
    /// Whether a secret is saved for `account`, for callers that only show that, as a menu does.
    fn has(&self, account: &str) -> Result<bool, SecretError> {
        Ok(self.get(account)?.map(Zeroizing::new).is_some())
    }
    /// The turn to change `account` by what is kept there, which everyone who does so through this store takes.
    fn turn(&self, account: &str) -> Turn<'_>;
}

/// The login keychain under one service name.
pub struct Keychain {
    service: String,
    turns: Turns,
}

impl Keychain {
    /// The keychain items of `service`, which is the app's bundle identifier.
    pub fn new(service: &str) -> Keychain {
        Keychain {
            service: service.to_string(),
            turns: Turns::default(),
        }
    }

    /// The keychain items of this build of the app, named like its data folders.
    pub fn of_app() -> Keychain {
        Keychain::new(ide_core::identity::identity().keychain_service())
    }
}

#[cfg(target_vendor = "apple")]
impl SecretStore for Keychain {
    fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        match security_framework::passwords::get_generic_password(&self.service, account) {
            Ok(bytes) => Ok(Some(String::from_utf8(bytes).unwrap_or_else(|invalid| {
                String::from_utf8_lossy(&Zeroizing::new(invalid.into_bytes())).into_owned()
            }))),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), SecretError> {
        Ok(security_framework::passwords::set_generic_password(
            &self.service,
            account,
            secret.as_bytes(),
        )?)
    }

    fn turn(&self, account: &str) -> Turn<'_> {
        self.turns.take(account)
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        match security_framework::passwords::delete_generic_password(&self.service, account) {
            Err(e) if e.code() != NOT_FOUND => Err(e.into()),
            _ => Ok(()),
        }
    }

    /// Asks for the item's attributes only, which the keychain answers without decrypting the secret.
    fn has(&self, account: &str) -> Result<bool, SecretError> {
        use security_framework::item::{ItemClass, ItemSearchOptions};
        let found = ItemSearchOptions::new()
            .class(ItemClass::generic_password())
            .service(&self.service)
            .account(account)
            .load_attributes(true)
            .search();
        match found {
            Ok(items) => Ok(!items.is_empty()),
            Err(e) if e.code() == NOT_FOUND => Ok(false),
            Err(e) => Err(e.into()),
        }
    }
}

/// Linux has no login keychain; until the server keeps secrets of its own, every call refuses in words.
#[cfg(not(target_vendor = "apple"))]
impl SecretStore for Keychain {
    fn get(&self, _account: &str) -> Result<Option<String>, SecretError> {
        Err(self.missing())
    }

    fn set(&self, _account: &str, _secret: &str) -> Result<(), SecretError> {
        Err(self.missing())
    }

    fn delete(&self, _account: &str) -> Result<(), SecretError> {
        Err(self.missing())
    }

    fn turn(&self, account: &str) -> Turn<'_> {
        self.turns.take(account)
    }
}

#[cfg(not(target_vendor = "apple"))]
impl Keychain {
    fn missing(&self) -> SecretError {
        SecretError {
            status: 0,
            message: format!("there is no keychain for {} on this system", self.service),
        }
    }
}

/// The store a debug build uses instead of the keychain, one for the process; `None` in a release build. macOS allows a
/// keychain item only to the very build that made it, so each rebuild would ask for the login password again.
pub fn debug_store() -> Option<Arc<dyn SecretStore>> {
    static STORE: LazyLock<Arc<Memory>> = LazyLock::new(Arc::default);
    cfg!(all(debug_assertions, target_vendor = "apple")).then(|| STORE.clone() as Arc<dyn SecretStore>)
}

/// A store that refuses everything, for code that reads secrets before the app handed its store over: a key then
/// fails to save in the user's sight instead of vanishing with the process.
pub struct NotReady;

impl NotReady {
    fn refused() -> SecretError {
        SecretError {
            status: 0,
            message: "the app's store of secrets is not ready".to_string(),
        }
    }
}

impl SecretStore for NotReady {
    fn get(&self, _account: &str) -> Result<Option<String>, SecretError> {
        Err(NotReady::refused())
    }

    fn set(&self, _account: &str, _secret: &str) -> Result<(), SecretError> {
        Err(NotReady::refused())
    }

    fn delete(&self, _account: &str) -> Result<(), SecretError> {
        Err(NotReady::refused())
    }

    fn turn(&self, _account: &str) -> Turn<'_> {
        Turn::of_nothing()
    }
}

/// Secrets kept in memory, for tests and the self-test, which leave the keychain alone.
#[derive(Default)]
pub struct Memory {
    secrets: Mutex<HashMap<String, Zeroizing<String>>>,
    turns: Turns,
}

impl SecretStore for Memory {
    fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        Ok(self
            .secrets
            .lock_ignoring_poison()
            .get(account)
            .map(|kept| kept.to_string()))
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), SecretError> {
        self.secrets
            .lock_ignoring_poison()
            .insert(account.to_string(), Zeroizing::new(secret.to_string()));
        Ok(())
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        self.secrets.lock_ignoring_poison().remove(account);
        Ok(())
    }

    fn turn(&self, account: &str) -> Turn<'_> {
        self.turns.take(account)
    }

    fn has(&self, account: &str) -> Result<bool, SecretError> {
        Ok(self.secrets.lock_ignoring_poison().contains_key(account))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_names_its_status() {
        let error = SecretError {
            status: -25293,
            message: "denied".into(),
        };
        assert_eq!(error.to_string(), "the keychain refused (-25293): denied");
    }

    #[test]
    fn memory_replaces_and_forgets() {
        let store = Memory::default();
        store.set("a", "1").unwrap();
        store.set("a", "2").unwrap();
        assert_eq!(store.get("a").unwrap().as_deref(), Some("2"));
        assert!(store.has("a").unwrap());
        store.delete("a").unwrap();
        store.delete("a").unwrap();
        assert_eq!(store.get("a").unwrap(), None);
        assert!(!store.has("a").unwrap());
    }

    #[cfg(all(debug_assertions, target_vendor = "apple"))]
    #[test]
    fn a_debug_build_keeps_its_secrets_in_one_memory_and_not_in_the_keychain() {
        let store = debug_store().unwrap();
        store.set("debug-store", "1").unwrap();
        let again = debug_store().unwrap();
        assert_eq!(again.get("debug-store").unwrap().as_deref(), Some("1"));
        assert!(!Keychain::of_app().has("debug-store").unwrap());
    }

    #[test]
    fn the_user_reads_the_systems_words_without_the_status_code() {
        use ide_core::explain::Explain;
        let error = SecretError {
            status: -25293,
            message: "denied".into(),
        };
        let words = error.explain();
        assert!(words.contains("denied") && !words.contains("-25293"), "{words}");
    }

    #[cfg(target_vendor = "apple")]
    #[test]
    fn a_keychain_error_keeps_its_status_and_the_systems_message() {
        let error = SecretError::from(security_framework::base::Error::from_code(NOT_FOUND));
        assert_eq!(error.status, NOT_FOUND);
        assert!(!error.message.is_empty());
        assert!(error.to_string().starts_with("the keychain refused (-25300): "));
    }

    #[test]
    fn a_store_that_is_not_ready_refuses_every_call_in_words() {
        let store = NotReady;
        let refused = NotReady::refused();
        assert_eq!(store.get("a"), Err(refused.clone()));
        assert_eq!(store.set("a", "1"), Err(refused.clone()));
        assert_eq!(store.delete("a"), Err(refused.clone()));
        assert!(refused.to_string().contains("not ready"));
    }

    #[test]
    fn the_apps_keychain_is_named_like_its_data_folders() {
        assert_eq!(Keychain::new("com.example.ide").service, "com.example.ide");
        assert_eq!(
            Keychain::of_app().service,
            ide_core::identity::identity().keychain_service()
        );
    }
}
