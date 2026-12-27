//! The agent accounts of `ide_accounts` (E238) as the app keeps them: what could not be kept is told the user, and the
//! configuration folder of a removed account goes to the Trash.

use std::path::Path;

use ide_accounts::AUTOMATIC;
use ide_accounts::switching::Used;
use ide_core::explain::{Explain, Explained};
use ide_core::settings::Settings;
use ide_secrets::{SecretError, SecretStore};
use ide_session::accounts::{Account, Chosen, Harness, Kind};
use splat_i18n::t;

use crate::context::AppContext;

pub(crate) use ide_accounts::{ENABLED, SETTINGS, agent_name, chosen_for, folder};

/// [`ide_accounts::settle`] on the user's settings.
pub(crate) fn settle_default() {
    // The self-tests' pictures show the toolbar as a new installation has it.
    if cfg!(feature = "selftest") {
        return;
    }
    if let Err(why) = ide_accounts::settle(&mut Settings::load_user()) {
        crate::diag::report("settling whether to use several accounts", why);
    }
}

/// Whether the app switches accounts.
pub(crate) fn enabled() -> bool {
    Settings::load_user().get(&ENABLED)
}

/// Every account of `harness`, the own one first.
pub(crate) fn all(harness: Harness) -> Vec<Account> {
    ide_accounts::all(&Settings::load_user(), harness)
}

/// The account of `harness` new sessions run with; the own one when the chosen one is gone.
pub(crate) fn active(harness: Harness) -> Account {
    ide_accounts::active(&Settings::load_user(), harness)
}

/// Makes `id` the account of `harness` new sessions run with.
pub(crate) fn activate(harness: Harness, id: &str) {
    ide_ui_common::unsaved::kept(
        "choosing an agent's account",
        ide_accounts::activate(&mut Settings::load_user(), harness, id),
    );
}

/// The active account of `harness` as a session that starts now needs it; none while the app switches no accounts.
pub(crate) fn chosen(secrets: &dyn SecretStore, harness: Harness) -> Option<Chosen> {
    ide_accounts::chosen(&Settings::load_user(), secrets, harness)
}

/// Whether another subscription takes over at a limit.
pub(crate) fn switches() -> bool {
    Settings::load_user().get(&AUTOMATIC)
}

pub(crate) fn set_switches(on: bool) {
    ide_ui_common::unsaved::kept(
        "choosing whether to switch accounts at a limit",
        Settings::load_user().set(&AUTOMATIC, &on),
    );
}

/// An agent's session used up the plan of its account; the name of the account that takes over where the user wants that.
pub(crate) fn limit_reached(reached: &ide_ui_agent::LimitReached) -> Option<String> {
    let spent = (reached.harness, reached.account.as_str());
    ide_accounts::switching::taken_over(&mut Settings::load_user(), spent, Used::Plan, reached.resets)
}

/// Adds an account of `harness` named `name` of `kind`, with `key` in the keychain for an API key account; the new
/// account.
pub(crate) fn add<W: 'static>(
    cx: &AppContext<W>,
    harness: Harness,
    name: &str,
    kind: Kind,
    key: Option<&str>,
) -> Result<Account, Explained> {
    let secrets = cx.secrets().store();
    ide_accounts::add(&mut Settings::load_user(), &*secrets, harness, name, kind, key).map_err(|not_added| {
        if let Some(left) = &not_added.left {
            key_left(left);
        }
        not_added.why
    })
}

/// Names account `id` of `harness` `name`; the own account too.
pub(crate) fn rename(harness: Harness, id: &str, name: &str) {
    ide_ui_common::unsaved::kept(
        "naming an agent's account",
        ide_accounts::rename(&mut Settings::load_user(), harness, id, name),
    );
}

/// Tells the user that the key of an account is still in the keychain.
fn key_left(error: &SecretError) {
    crate::diag::report("deleting the key of an agent's account", error);
    let why = error.explain();
    crate::util::main_soon(move || {
        if let Some(mtm) = ide_core::main_thread::marker() {
            let title = t("Der Schlüssel ließ sich nicht aus dem Schlüsselbund entfernen.");
            ide_ui_common::alert::notice(mtm, "key-not-removed", title, &why);
        }
    });
}

/// Forgets account `id` of `harness`: its key leaves the keychain and its configuration folder goes to the Trash; the
/// own account stays, and so does all of it when the settings cannot be written.
pub(crate) fn remove<W: 'static>(cx: &AppContext<W>, harness: Harness, id: &str) {
    let removed = match ide_accounts::remove(&mut Settings::load_user(), harness, id) {
        Ok(Some(removed)) => removed,
        Ok(None) => return,
        Err(why) => {
            ide_ui_common::unsaved::kept("removing an agent's account", Err(why));
            return;
        }
    };
    if let Some(why) = removed.still_active {
        ide_ui_common::unsaved::kept("choosing an agent's account", Err(why));
    }
    if let Err(error) = ide_accounts::forget_key(&*cx.secrets().store(), &removed.account) {
        key_left(&error);
    }
    if let Some(folder) = removed.account.folder(&folder(harness))
        && ide_core::lane::UPKEEP.try_run(move || trash(&folder)).is_err()
    {
        crate::diag::report("removing an account's folder", "the upkeep lane is full");
    }
}

/// Moves `path` to the Trash, where the user can still take back a login they removed by mistake.
fn trash(path: &Path) {
    ide_core::main_guard::blocking("moving a folder to the Trash");
    if !path.exists() {
        return;
    }
    let url = objc2_foundation::NSURL::fileURLWithPath(&objc2_foundation::NSString::from_str(&path.to_string_lossy()));
    if let Err(why) =
        objc2_foundation::NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error(&url, None)
    {
        crate::diag::report(
            "moving the folder of an agent's account to the Trash",
            why.localizedDescription(),
        );
    }
}
