//! The API keys of dictation, in the app's own keychain items (R4): Lowspeak's items are read only when the user
//! agreed to take a key over, since every read of another app's item makes macOS ask and "Always Allow" would change
//! that item. The app's own items are read once per session, and the main thread waits for the keychain only briefly,
//! as it may ask the user first.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use lowspeak::config::api_keys::KeyStore;
use lowspeak::models::ApiProvider;

/// How long the main thread waits for the keychain; a key read later is there for the next ask, and a dictation
/// started meanwhile reads it off the main thread.
const MAIN_WAIT: Duration = Duration::from_millis(500);

/// The providers dictation may need a key of.
pub const PROVIDERS: [ApiProvider; 2] = [ApiProvider::OpenAi, ApiProvider::Groq];

/// The keychain account of `provider`'s key, under the app's own service.
pub(super) fn account(provider: ApiProvider) -> &'static str {
    match provider {
        ApiProvider::OpenAi => "dictation.openai",
        ApiProvider::Groq => "dictation.groq",
    }
}

/// Where the app keeps the dictation's keys. Each account is asked for once per session, off the calling thread: what
/// was read, none kept and a refusal alike stay.
pub trait Secrets: Send + Sync {
    /// The secret of `account`, waiting at most `limit` for the keychain, without a limit for `None`; `None` while it
    /// has not answered.
    fn get(&self, account: &str, limit: Option<Duration>) -> Option<Result<Option<String>, Refused>>;
    /// Runs `then` once the keychain answered for `account`, on whichever thread heard the answer.
    fn when(&self, account: &str, then: Box<dyn FnOnce() + Send>);
    /// Keeps `secret` for `account`, or forgets the one kept for `None`, waiting at most `limit` for the keychain: its
    /// answer, else `None`, when the change counts as made.
    fn write(&self, account: &str, secret: Option<&str>, limit: Duration) -> Option<Result<(), Refused>>;
}

/// Why the keychain refused, for the log and in the words the user reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// The reason with its status code.
    pub reason: String,
    /// What the user reads.
    pub explained: String,
}

/// The app's dictation keys.
pub(super) struct Keys {
    secrets: Arc<dyn Secrets>,
}

impl Keys {
    pub(super) fn new(secrets: Arc<dyn Secrets>) -> Keys {
        Keys { secrets }
    }

    /// The key, waiting at most `MAIN_WAIT` for the keychain on the main thread and as long as it takes elsewhere.
    pub(super) fn get(&self, provider: ApiProvider) -> Option<String> {
        let limit = objc2::MainThreadMarker::new().map(|_| MAIN_WAIT);
        self.read(provider, limit)
    }

    fn read(&self, provider: ApiProvider, limit: Option<Duration>) -> Option<String> {
        match self.secrets.get(account(provider), limit) {
            Some(Ok(key)) => key.filter(|k| !k.is_empty()),
            Some(Err(_)) | None => None,
        }
    }

    pub(super) fn has(&self, provider: ApiProvider) -> bool {
        self.get(provider).is_some()
    }

    /// Whether the keychain has not answered for the key yet.
    pub(super) fn pending(&self, provider: ApiProvider) -> bool {
        self.secrets.get(account(provider), Some(Duration::ZERO)).is_none()
    }

    /// Runs `then` once the keychain answered for the key, on whichever thread heard the answer.
    pub(super) fn when_known(&self, provider: ApiProvider, then: impl FnOnce() + Send + 'static) {
        self.secrets.when(account(provider), Box::new(then));
    }

    /// Keeps `key` for the provider its prefix names; the provider, or why not.
    pub(super) fn save(&self, key: &str) -> Result<ApiProvider, KeyError> {
        let key = key.trim();
        let provider = ApiProvider::from_api_key(key).ok_or(KeyError::UnknownFormat)?;
        match self.secrets.write(account(provider), Some(key), MAIN_WAIT) {
            Some(Err(refused)) => Err(KeyError::Keychain(refused)),
            Some(Ok(())) | None => Ok(provider),
        }
    }

    pub(super) fn remove(&self, provider: ApiProvider) -> Result<(), KeyError> {
        match self.secrets.write(account(provider), None, MAIN_WAIT) {
            Some(Err(refused)) => Err(KeyError::Keychain(refused)),
            Some(Ok(())) | None => Ok(()),
        }
    }
}

/// Why a key was not kept, read or removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyError {
    /// Its prefix names no provider.
    UnknownFormat,
    /// The keychain refused.
    Keychain(Refused),
    /// Lowspeak keeps no key for the provider any more.
    NotInLowspeak,
    /// Lowspeak's item could not be read.
    Lowspeak(super::engine::EngineError),
    /// The dictation is busy with something else.
    Busy,
}

impl std::fmt::Display for KeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            KeyError::UnknownFormat => f.write_str("unknown key format"),
            KeyError::Keychain(refused) => f.write_str(&refused.reason),
            KeyError::NotInLowspeak => f.write_str("Lowspeak has no key any more"),
            KeyError::Lowspeak(error) => write!(f, "{error}"),
            KeyError::Busy => f.write_str("busy"),
        }
    }
}

impl ide_core::explain::Explain for KeyError {
    fn explain(&self) -> String {
        match self {
            KeyError::UnknownFormat => {
                splat_i18n::t("Das ist kein Schlüssel von OpenAI (sk-…) oder Groq (gsk_…).").to_string()
            }
            KeyError::Keychain(refused) => refused.explained.clone(),
            KeyError::NotInLowspeak => splat_i18n::t("Lowspeak hat keinen Schlüssel mehr.").to_string(),
            KeyError::Lowspeak(error) => error.explain(),
            KeyError::Busy => splat_i18n::t("Das Diktat ist gerade beschäftigt.").to_string(),
        }
    }
}

/// The keys as lowspeak's pipeline asks for them.
pub(super) struct Shared(pub Arc<Keys>);

impl KeyStore for Shared {
    fn load(&self, provider: ApiProvider) -> Option<String> {
        self.0.get(provider)
    }
}

/// What the app asks before a dictation that needs a key it lacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Question {
    /// Lowspeak keeps a key for the provider: take it over?
    TakeOver(ApiProvider),
    /// Enter a key for the provider.
    Enter(ApiProvider),
}

/// The question for a dictation whose missing key is `missing`, once per provider and run; `lowspeak_has` tells
/// whether Lowspeak keeps a key, asked without reading it.
pub(super) fn question(
    missing: Option<ApiProvider>,
    asked: &mut HashSet<ApiProvider>,
    lowspeak_has: impl Fn(ApiProvider) -> bool,
) -> Option<Question> {
    let provider = missing?;
    if !asked.insert(provider) {
        return None;
    }
    Some(if lowspeak_has(provider) {
        Question::TakeOver(provider)
    } else {
        Question::Enter(provider)
    })
}

/// What became of taking Lowspeak's key over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TakeOver {
    Done(ApiProvider),
    /// Lowspeak's item was gone, or macOS did not hand it out; the user may enter a key instead.
    Unread(KeyError),
}

/// Reads Lowspeak's key for `provider` once, through `read`, and keeps it as the app's own.
pub(super) fn take_over(
    keys: &Keys,
    provider: ApiProvider,
    read: impl FnOnce(ApiProvider) -> Result<Option<String>, super::engine::EngineError>,
) -> TakeOver {
    match read(provider) {
        Ok(Some(key)) => match keys.save(&key) {
            Ok(saved) => TakeOver::Done(saved),
            Err(error) => TakeOver::Unread(error),
        },
        Ok(None) => TakeOver::Unread(KeyError::NotInLowspeak),
        Err(error) => TakeOver::Unread(KeyError::Lowspeak(error)),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::sync::Mutex;

    use ide_core::LockIgnoringPoison;

    use super::*;

    /// A keychain that answers at once, or while `silent` holds its answers back, and keeps the limits it was asked
    /// with.
    #[derive(Default)]
    struct Memory {
        silent: bool,
        refuses: bool,
        kept: Mutex<HashMap<String, String>>,
        limits: Mutex<Vec<Option<Duration>>>,
        waiting: Mutex<Vec<Box<dyn FnOnce() + Send>>>,
    }

    impl Memory {
        fn refusal(&self) -> Result<(), Refused> {
            if self.refuses {
                return Err(Refused {
                    reason: "status -128".into(),
                    explained: "Der Schlüsselbund lehnt ab: -128".into(),
                });
            }
            Ok(())
        }
    }

    impl Secrets for Memory {
        fn get(&self, account: &str, limit: Option<Duration>) -> Option<Result<Option<String>, Refused>> {
            self.limits.lock_ignoring_poison().push(limit);
            if self.silent {
                return None;
            }
            Some(
                self.refusal()
                    .map(|()| self.kept.lock_ignoring_poison().get(account).cloned()),
            )
        }

        fn when(&self, _: &str, then: Box<dyn FnOnce() + Send>) {
            self.waiting.lock_ignoring_poison().push(then);
        }

        fn write(&self, account: &str, secret: Option<&str>, limit: Duration) -> Option<Result<(), Refused>> {
            self.limits.lock_ignoring_poison().push(Some(limit));
            if self.silent {
                return None;
            }
            let written = self.refusal();
            let mut kept = self.kept.lock_ignoring_poison();
            match secret {
                _ if written.is_err() => {}
                Some(secret) => drop(kept.insert(account.into(), secret.into())),
                None => drop(kept.remove(account)),
            }
            Some(written)
        }
    }

    fn keys() -> Keys {
        Keys::new(Arc::new(Memory::default()))
    }

    /// A keychain that asks the user first, as for a build signed anew, holds the main thread no longer than
    /// `MAIN_WAIT` and leaves the key pending rather than missing.
    #[test]
    fn a_key_the_keychain_holds_back_is_waited_for_only_so_long() {
        let store = Arc::new(Memory {
            silent: true,
            ..Memory::default()
        });
        let secrets: Arc<dyn Secrets> = store.clone();
        let keys = Keys::new(secrets);
        assert_eq!(keys.read(ApiProvider::OpenAi, Some(MAIN_WAIT)), None);
        assert!(keys.pending(ApiProvider::OpenAi));
        assert_eq!(
            keys.save("sk-late"),
            Ok(ApiProvider::OpenAi),
            "a later refusal is reported"
        );
        assert_eq!(
            *store.limits.lock_ignoring_poison(),
            [Some(MAIN_WAIT), Some(Duration::ZERO), Some(MAIN_WAIT)]
        );
        let (told, heard) = std::sync::mpsc::channel();
        keys.when_known(ApiProvider::OpenAi, move || told.send(()).unwrap());
        assert!(heard.try_recv().is_err(), "not before the answer");
        for then in std::mem::take(&mut *store.waiting.lock_ignoring_poison()) {
            then();
        }
        assert!(heard.try_recv().is_ok());
    }

    #[test]
    fn a_refusal_is_an_answer_and_tells_the_user_the_apps_words() {
        use ide_core::explain::Explain;
        let keys = Keys::new(Arc::new(Memory {
            refuses: true,
            ..Memory::default()
        }));
        assert!(!keys.pending(ApiProvider::Groq) && !keys.has(ApiProvider::Groq));
        let error = keys.save("gsk_new").unwrap_err();
        assert_eq!(error.to_string(), "status -128");
        assert_eq!(error.explain(), "Der Schlüsselbund lehnt ab: -128");
        assert_eq!(keys.remove(ApiProvider::Groq), Err(error));
    }

    #[test]
    fn each_provider_is_asked_once_and_lowspeak_is_offered_only_where_it_has_a_key() {
        let mut asked = HashSet::new();
        let has = |provider| provider == ApiProvider::Groq;
        assert_eq!(question(None, &mut asked, has), None, "nothing is missing");
        assert_eq!(
            question(Some(ApiProvider::OpenAi), &mut asked, has),
            Some(Question::Enter(ApiProvider::OpenAi))
        );
        assert_eq!(question(Some(ApiProvider::OpenAi), &mut asked, has), None, "once a run");
        assert_eq!(
            question(Some(ApiProvider::Groq), &mut asked, has),
            Some(Question::TakeOver(ApiProvider::Groq))
        );
    }

    #[test]
    fn a_key_taken_over_is_read_once_and_kept_as_the_apps_own() {
        let keys = keys();
        let reads = Cell::new(0);
        let read = |_| {
            reads.set(reads.get() + 1);
            Ok(Some("gsk_from_lowspeak".to_string()))
        };
        assert_eq!(
            take_over(&keys, ApiProvider::Groq, read),
            TakeOver::Done(ApiProvider::Groq)
        );
        assert_eq!(reads.get(), 1);
        assert_eq!(keys.get(ApiProvider::Groq).as_deref(), Some("gsk_from_lowspeak"));
        assert_eq!(
            keys.secrets.get(account(ApiProvider::Groq), None),
            Some(Ok(Some("gsk_from_lowspeak".to_string())))
        );
    }

    #[test]
    fn a_refused_or_missing_key_leaves_the_store_alone() {
        let keys = keys();
        let refused = take_over(&keys, ApiProvider::OpenAi, |_| {
            Err(super::super::engine::EngineError::Lowspeak("user denied".to_string()))
        });
        assert!(matches!(refused, TakeOver::Unread(reason) if reason.to_string().contains("denied")));
        assert!(matches!(
            take_over(&keys, ApiProvider::OpenAi, |_| Ok(None)),
            TakeOver::Unread(_)
        ));
        assert!(!keys.has(ApiProvider::OpenAi));
    }

    #[test]
    fn keys_are_filed_by_their_prefix_and_removed_per_provider() {
        let keys = keys();
        assert_eq!(keys.save("  sk-test \n"), Ok(ApiProvider::OpenAi));
        assert_eq!(keys.get(ApiProvider::OpenAi).as_deref(), Some("sk-test"));
        assert!(keys.save("not a key").is_err());
        keys.remove(ApiProvider::OpenAi).unwrap();
        assert!(!keys.has(ApiProvider::OpenAi));
        assert_eq!(Shared(Arc::new(keys)).load(ApiProvider::Groq), None);
    }
}
