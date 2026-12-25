//! Open editors follow a changed choice of a language's checker, its formatter or PHP's server at once (E546, E556).

use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use ide_core::LockRepairing;
use ide_core::explain::Explained;
use ide_core::settings::Settings;
use ide_lsp::{Follows, Language, follow_checker};
use ide_secrets::SecretError;
use ide_ui_common::util::main_soon;
use splat_i18n::t;

use crate::chosen::choices;
use crate::events::Events;
use crate::held::servers::{Slot, State};
use crate::install::slots;
use crate::keys::PHP_SERVER;
use crate::refreshing::refresh_slot;
use crate::running::{end, find, follows_checker};
use crate::servers::{views_of, workspace};
use crate::{LspState, checks, host, license, lifecycle};

/// The user or a project's settings chose other checkers, formatters or another server for PHP: every editor goes to
/// the tools that serve its file now, running servers take up their checker, and those nothing uses any more end.
pub fn choices_changed() {
    let state = host::state();
    state.looked_for_tools.borrow_mut().clear();
    for view in host::all_editors() {
        lifecycle::opened_in(&state, &*view);
    }
    let php = state.php_server.borrow().clone();
    let php_changed = php.is_some_and(|before| before != Settings::load_user().get(&PHP_SERVER));
    for (folder, slot) in slots(&state) {
        if slot.language.is_companion() && views_of(&folder, slot.id).is_empty() {
            end(&state, &slot);
            if let Some(workspace) = workspace(&state, &folder) {
                workspace.slots.borrow_mut().retain(|s| s.id != slot.id);
            }
        } else if slot.language == Language::Php && php_changed {
            restart(&state, &folder, &slot);
        } else {
            follow(&state, &folder, &slot);
        }
    }
    checks::follow_choices(&state);
}

/// The server of `slot` in the window of `folder` checks as the user chose now.
fn follow(state: &LspState, folder: &Path, slot: &Rc<Slot>) {
    if !follows_checker(host::copy_of(folder).is_some(), &slot.language) {
        return;
    }
    let follows = match &*slot.state.borrow() {
        State::Running(server) => follow_checker(&slot.language, &server.settings(), &choices(folder)),
        _ => None,
    };
    match follows {
        None => {}
        Some(Follows::Restart) => restart(state, folder, slot),
        Some(Follows::Settings(settings)) => {
            let told = match &*slot.state.borrow() {
                State::Running(server) => server.did_change_configuration(settings),
                _ => Ok(()),
            };
            match told {
                Ok(()) | Err(ide_lsp::Error::NotRunning | ide_lsp::Error::ServerGone) => {}
                Err(error) => ide_ui_common::diag::report("telling a language server about its checker", error),
            }
        }
    }
}

/// Ends the server of `slot` in the window of `folder` and looks for it anew.
fn restart(state: &LspState, folder: &Path, slot: &Rc<Slot>) {
    end(state, slot);
    find(folder, slot, &Events);
    refresh_slot(state, folder, slot.id);
}

/// The servers of PHP start anew, with the license key there is now.
fn license_changed() {
    let state = host::state();
    for (folder, slot) in slots(&state) {
        if slot.language == Language::Php {
            restart(&state, &folder, &slot);
        }
    }
}

/// Hears what became of a question to the keychain.
type Done<T> = Box<dyn FnOnce(Result<T, Explained>) + Send>;

/// What the settings page hands in to hear of the keychain, told once whatever happens to the question.
struct Told<T>(Arc<Mutex<Option<Done<T>>>>);

impl<T> Clone for Told<T> {
    fn clone(&self) -> Self {
        Told(self.0.clone())
    }
}

impl<T: Send + 'static> Told<T> {
    fn new(done: impl FnOnce(Result<T, Explained>) + Send + 'static) -> Told<T> {
        Told(Arc::new(Mutex::new(Some(Box::new(done)))))
    }

    /// Tells `answer` on the main thread, unless something was told before.
    fn tell(&self, answer: Result<T, Explained>) {
        if let Some(done) = self.0.lock_or_reset("answers about a license key").take() {
            main_soon(move || done(answer));
        }
    }
}

/// What the keychain answered, or that it did not.
fn told<T>(answer: Option<Result<T, SecretError>>) -> Result<T, Explained> {
    match answer {
        Some(answer) => answer.map_err(|error| Explained::of(&error)),
        None => Err(Explained(t("Der Schlüsselbund antwortet nicht").to_string())),
    }
}

/// Hands `done` on the main thread whether a license key for Intelephense is kept, or why that is not known; the
/// keychain may ask the user first.
pub fn intelephense_key_kept(done: impl FnOnce(Result<bool, Explained>) + Send + 'static) {
    let done = Told::new(done);
    let Some(store) = host::secrets() else {
        return done.tell(Ok(false));
    };
    let theirs = done.clone();
    if !license::read(store, move |read| theirs.tell(told(read).map(|key| key.is_some()))) {
        done.tell(told(None));
    }
}

/// Keeps `key`, the license key the user bought for Intelephense, in the keychain, and hands `done` on the main thread
/// how that went; the servers of PHP then start with it. An empty key clears the one kept.
pub fn set_intelephense_key(key: String, done: impl FnOnce(Result<(), Explained>) + Send + 'static) {
    write(Some(key), done);
}

/// Forgets the license key for Intelephense, and hands `done` on the main thread how that went; the servers of PHP then
/// start without it.
pub fn clear_intelephense_key(done: impl FnOnce(Result<(), Explained>) + Send + 'static) {
    write(None, done);
}

fn write(key: Option<String>, done: impl FnOnce(Result<(), Explained>) + Send + 'static) {
    let done = Told::new(move |written: Result<(), Explained>| {
        if written.is_ok() {
            license_changed();
        }
        done(written);
    });
    let Some(store) = host::secrets() else {
        return done.tell(told(None));
    };
    let theirs = done.clone();
    if !license::write(store, key, move |written| theirs.tell(told(written))) {
        done.tell(told(None));
    }
}
