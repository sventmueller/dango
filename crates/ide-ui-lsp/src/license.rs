//! The license key the user bought for Intelephense, kept in the app's store of secrets and nowhere else (E556).

use std::sync::Arc;
use std::time::Duration;

use ide_core::lane::Answer;
use ide_secrets::{SecretError, SecretStore, keychain_lane};

/// The account the key is kept under.
const ACCOUNT: &str = "php:intelephense";

/// How long PHP's server waits for the keychain, which may first ask the user, before it starts without the key.
const WAIT: Duration = Duration::from_secs(20);

/// What was read from the store.
pub(crate) type Read = Result<Option<String>, SecretError>;

/// The key in `store` for a server that starts; `None` for none and while the keychain does not answer. Blocks, so only
/// off the main thread.
pub(crate) fn for_start(store: Arc<dyn SecretStore>) -> Option<String> {
    let read = match keychain_lane().ask_within(WAIT, move || store.get(ACCOUNT)) {
        Ok(Answer::Now(Some(read))) => read,
        Ok(_) => return None,
        Err(error) => {
            ide_ui_common::diag::report(
                "asking the keychain for the license key of a language server",
                format!("{error:?}"),
            );
            return None;
        }
    };
    read.unwrap_or_else(|error| {
        ide_ui_common::diag::report("reading the license key of a language server", error);
        None
    })
}

/// Reads the key from `store` on the keychain's lane and hands it to `then` there; `None` when nothing answered.
pub(crate) fn read(store: Arc<dyn SecretStore>, then: impl FnOnce(Option<Read>) + Send + 'static) -> bool {
    keychain_lane().ask(move || store.get(ACCOUNT), then).is_ok()
}

/// Keeps `key` in `store` on the keychain's lane, or forgets the one kept for `None`, and hands `then` how that went.
pub(crate) fn write(
    store: Arc<dyn SecretStore>,
    key: Option<String>,
    then: impl FnOnce(Option<Result<(), SecretError>>) + Send + 'static,
) -> bool {
    let work = move || match key.as_deref().map(str::trim).filter(|key| !key.is_empty()) {
        Some(key) => store.set(ACCOUNT, key),
        None => store.delete(ACCOUNT),
    };
    keychain_lane().ask(work, then).is_ok()
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    #[test]
    fn a_key_is_kept_trimmed_until_it_is_cleared() {
        let store: Arc<dyn SecretStore> = Arc::new(ide_secrets::Memory::default());
        let written = |key: Option<&str>| {
            let (sent, answered) = channel();
            assert!(write(store.clone(), key.map(str::to_string), move |answer| {
                let _ = sent.send(answer.is_some_and(|written| written.is_ok()));
            }));
            answered.recv_timeout(WAIT).unwrap()
        };
        assert_eq!(for_start(store.clone()), None);
        assert!(written(Some(" 00ABC \n")));
        assert_eq!(for_start(store.clone()).as_deref(), Some("00ABC"));
        assert!(written(None));
        assert_eq!(for_start(store.clone()), None);
    }
}
