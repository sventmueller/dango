//! Reads each secret once per launch, for connections that come back again and again on their own.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use ide_core::LockIgnoringPoison;
use zeroize::Zeroizing;

use crate::{SecretError, SecretStore, Turn, Turns};

/// errSecUserCanceled and errSecAuthFailed, the answers of a user who refuses the keychain's question.
const REFUSED: [i32; 2] = [-128, -25293];

type Answer = Result<Option<Zeroizing<String>>, SecretError>;

/// Another store whose answers stay in memory until the app quits, the user's refusal included, so the keychain asks
/// about an account once however many connections need it. An account the user refused is not written either.
pub struct Once {
    store: Arc<dyn SecretStore>,
    answers: Mutex<HashMap<String, Answer>>,
    asking: Turns,
}

impl Once {
    pub fn new(store: Arc<dyn SecretStore>) -> Once {
        Once {
            store,
            answers: Mutex::default(),
            asking: Turns::default(),
        }
    }

    fn answer(&self, account: &str) -> Option<Answer> {
        self.answers.lock_ignoring_poison().get(account).cloned()
    }

    fn keep(&self, account: &str, answer: Answer) {
        self.answers.lock_ignoring_poison().insert(account.to_string(), answer);
    }

    /// Has `change` write `account` unless the user refused it, and `after` answer from then on.
    fn write(
        &self,
        account: &str,
        after: Option<&str>,
        change: impl FnOnce() -> Result<(), SecretError>,
    ) -> Result<(), SecretError> {
        let _asking = self.asking.take(account);
        if let Some(Err(refused)) = self.answer(account) {
            return Err(refused);
        }
        self.answers.lock_ignoring_poison().remove(account);
        change()?;
        self.keep(account, Ok(after.map(|secret| Zeroizing::new(secret.to_string()))));
        Ok(())
    }
}

impl SecretStore for Once {
    fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        let _asking = self.asking.take(account);
        let answer = self.answer(account).unwrap_or_else(|| {
            let read = self.store.get(account).map(|read| read.map(Zeroizing::new));
            if !matches!(&read, Err(error) if !REFUSED.contains(&error.status)) {
                self.keep(account, read.clone());
            }
            read
        });
        answer.map(|secret| secret.map(|secret| secret.to_string()))
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), SecretError> {
        self.write(account, Some(secret), || self.store.set(account, secret))
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        self.write(account, None, || self.store.delete(account))
    }

    fn turn(&self, account: &str) -> Turn<'_> {
        self.store.turn(account)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use super::*;
    use crate::Memory;

    #[derive(Default)]
    struct Asking {
        memory: Memory,
        fails_with: Option<i32>,
        asked: AtomicUsize,
    }

    impl Asking {
        fn failing(status: i32) -> Arc<Asking> {
            Arc::new(Asking {
                fails_with: Some(status),
                ..Asking::default()
            })
        }

        fn asked(&self) -> usize {
            self.asked.load(Ordering::SeqCst)
        }

        fn ask(&self) -> Result<(), SecretError> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(20));
            self.fails_with.map_or(Ok(()), |status| {
                Err(SecretError {
                    status,
                    message: "no".into(),
                })
            })
        }
    }

    impl SecretStore for Asking {
        fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
            self.ask()?;
            self.memory.get(account)
        }

        fn set(&self, account: &str, secret: &str) -> Result<(), SecretError> {
            self.ask()?;
            self.memory.set(account, secret)
        }

        fn delete(&self, account: &str) -> Result<(), SecretError> {
            self.ask()?;
            self.memory.delete(account)
        }

        fn turn(&self, account: &str) -> Turn<'_> {
            self.memory.turn(account)
        }
    }

    #[test]
    fn connections_at_the_same_time_ask_once() {
        let keychain = Arc::new(Asking::default());
        keychain.memory.set("a", "1").unwrap();
        let store = Once::new(keychain.clone());
        std::thread::scope(|threads| {
            for _ in 0..4 {
                threads.spawn(|| assert_eq!(store.get("a").unwrap().as_deref(), Some("1")));
            }
        });
        assert_eq!(keychain.asked(), 1);
    }

    #[test]
    fn a_refusal_holds_for_reads_and_writes() {
        for status in REFUSED {
            let keychain = Asking::failing(status);
            let store = Once::new(keychain.clone());
            assert!(store.get("a").is_err());
            assert!(store.get("a").is_err());
            assert!(store.set("a", "1").is_err());
            assert!(store.delete("a").is_err());
            assert_eq!(keychain.asked(), 1);
        }
    }

    #[test]
    fn another_error_is_asked_again() {
        let keychain = Asking::failing(-25308);
        let store = Once::new(keychain.clone());
        assert!(store.get("a").is_err());
        assert!(store.get("a").is_err());
        assert_eq!(keychain.asked(), 2);
    }

    #[test]
    fn a_change_is_read_back_without_asking() {
        let keychain = Arc::new(Asking::default());
        let store = Once::new(keychain.clone());
        assert_eq!(store.get("a").unwrap(), None);
        store.set("a", "1").unwrap();
        assert_eq!(store.get("a").unwrap().as_deref(), Some("1"));
        store.delete("a").unwrap();
        assert_eq!(store.get("a").unwrap(), None);
        assert_eq!(keychain.asked(), 3);
    }
}
