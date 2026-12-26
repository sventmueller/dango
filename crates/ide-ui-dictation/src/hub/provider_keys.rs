//! The keys of the providers as the settings show and change them, through the hub of a [`State`].

use std::rc::Rc;
use std::sync::Arc;

use ide_ui_common::util::main_soon;
use lowspeak::models::ApiProvider;

use super::keys::{KeyError, Keys, Question};
use super::{State, ask, back, engine, with_hub};

/// The app's dictation keys; `None` while the hub is in use further up.
pub(super) fn keys_of(state: &State) -> Option<Arc<Keys>> {
    with_hub(state, |hub| Arc::clone(&hub.keys))
}

/// Whether the app keeps a key for `provider`, for the settings.
pub fn has_key(state: &State, provider: ApiProvider) -> bool {
    keys_of(state).is_some_and(|keys| keys.has(provider))
}

/// Whether the keychain has not answered for the key of `provider` yet; asks it, without waiting.
pub fn key_loading(state: &State, provider: ApiProvider) -> bool {
    keys_of(state).is_some_and(|keys| keys.pending(provider))
}

/// Calls `then` on the main thread once the keychain answered for the key of `provider`, also when asked several times
/// meanwhile.
pub fn when_key_loaded(state: &Rc<State>, provider: ApiProvider, then: impl FnOnce() + 'static) {
    let (Some(keys), Some(back)) = (keys_of(state), back(state)) else {
        return;
    };
    if state.awaited.borrow_mut().insert(provider, Box::new(then)).is_none() {
        keys.when_known(provider, move || {
            main_soon(move || {
                back.with(|state| key_loaded(state, provider));
            });
        });
    }
}

fn key_loaded(state: &State, provider: ApiProvider) {
    let then = state.awaited.borrow_mut().remove(&provider);
    if let Some(then) = then {
        then();
    }
}

/// Asks for a key for `provider` and keeps it.
pub fn enter_key(state: &State, provider: ApiProvider) {
    if let Some(keys) = keys_of(state) {
        ask::enter(provider, &keys, None);
    }
}

/// Whether Lowspeak keeps a key for `provider`, found without reading it.
pub fn lowspeak_has_key(provider: ApiProvider) -> bool {
    engine::lowspeak_has_key(provider)
}

/// Offers to take Lowspeak's key for `provider` over, or to enter one instead.
pub fn take_over_key(state: &State, provider: ApiProvider) {
    if let Some(keys) = keys_of(state) {
        ask::ask(Question::TakeOver(provider), &keys);
    }
}

/// Deletes the app's key for `provider` from the keychain.
pub fn remove_key(state: &State, provider: ApiProvider) -> Result<(), KeyError> {
    keys_of(state).map_or(Err(KeyError::Busy), |keys| keys.remove(provider))
}
