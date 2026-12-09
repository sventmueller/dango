//! The Claude accounts the user keeps in the app (E238): their list and the one new sessions run with in the settings,
//! an API key in the keychain, a login account's configuration folder in the data folder.

use std::path::PathBuf;

use ide_core::explain::Explained;
use ide_core::settings::{Declared, Key, Settings, Sharing};
use ide_secrets::SecretStore;
use ide_session::accounts::{self, Account, Chosen, Kind};
use serde_json::Value;
use splat_i18n::t;

use crate::context::AppContext;

/// The accounts besides the own one, as `ide_session::accounts` writes them.
pub(crate) const ACCOUNTS: Key<Vec<Value>> = Key::user("claudeAccounts", Sharing::PerMac, Vec::new);

/// The id of the account new sessions run with.
pub(crate) const ACTIVE: Key<String> = Key::user("claudeAccount", Sharing::PerMac, || accounts::OWN.to_string());

/// The settings of the accounts, for the registry of every setting.
pub(crate) const SETTINGS: &[Declared] = &[ACCOUNTS.declared(), ACTIVE.declared()];

/// Where login accounts keep their configuration folders.
pub(crate) fn folder() -> PathBuf {
    ide_core::paths::data_dir().join("claude-accounts")
}

/// Every account, the own one first.
pub(crate) fn all() -> Vec<Account> {
    accounts::list(&Settings::load_user().get(&ACCOUNTS), t("Eigenes Claude-Konto"))
}

/// The account new sessions run with; the own one when the chosen one is gone.
pub(crate) fn active() -> Account {
    let id = Settings::load_user().get(&ACTIVE);
    let mut all = all();
    match all.iter().position(|account| account.id == id) {
        Some(at) => all.swap_remove(at),
        None => all.swap_remove(0),
    }
}

/// Makes `id` the account new sessions run with.
pub(crate) fn activate(id: &str) {
    if let Err(why) = Settings::load_user().set(&ACTIVE, &id.to_string()) {
        eprintln!("claude account: {why}");
    }
}

/// The active account as a session that starts now needs it, with its key read from the keychain.
pub(crate) fn chosen(cx: &AppContext) -> Option<Chosen> {
    chosen_for(&*cx.secrets().store(), &active())
}

/// `account` as a session needs it, with its key read from the keychain; none for the own account.
pub(crate) fn chosen_for(secrets: &dyn SecretStore, account: &Account) -> Option<Chosen> {
    let account = account.clone();
    if account.is_own() {
        return None;
    }
    let key = match account.kind {
        Kind::ApiKey => secrets.get(&account.key_name()).ok().flatten(),
        Kind::Login => None,
    };
    Some(Chosen {
        account,
        accounts: folder(),
        key,
    })
}

/// Keeps `accounts`, all but the own one, in the settings.
fn keep(accounts: &[Account]) {
    let kept: Vec<Value> = accounts.iter().filter(|a| !a.is_own()).map(Account::to_json).collect();
    if let Err(why) = Settings::load_user().set(&ACCOUNTS, &kept) {
        eprintln!("claude accounts: {why}");
    }
}

/// Adds an account named `name` of `kind`, with `key` in the keychain for an API key account; the new account.
pub(crate) fn add(cx: &AppContext, name: &str, kind: Kind, key: Option<&str>) -> Result<Account, Explained> {
    let mut all = all();
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let account = Account {
        id: accounts::new_id(seed, &all),
        name: name.trim().to_string(),
        kind,
    };
    if let Some(key) = key {
        cx.secrets()
            .store()
            .set(&account.key_name(), key.trim())
            .map_err(|why| Explained(why.to_string()))?;
    }
    all.push(account.clone());
    keep(&all);
    Ok(account)
}

/// Names account `id` `name`.
pub(crate) fn rename(id: &str, name: &str) {
    let mut all = all();
    if let Some(account) = all.iter_mut().find(|account| account.id == id) {
        account.name = name.trim().to_string();
    }
    keep(&all);
}

/// Forgets account `id`: its key leaves the keychain and its configuration folder goes to the Trash; the own account
/// stays.
pub(crate) fn remove(cx: &AppContext, id: &str) {
    let mut all = all();
    let Some(at) = all.iter().position(|account| account.id == id && !account.is_own()) else {
        return;
    };
    let account = all.remove(at);
    keep(&all);
    if Settings::load_user().get(&ACTIVE) == id {
        activate(accounts::OWN);
    }
    match account.kind {
        Kind::ApiKey => {
            let _ = cx.secrets().store().delete(&account.key_name());
        }
        Kind::Login => {
            if let Some(folder) = account.folder(&folder()) {
                trash(&folder);
            }
        }
    }
}

/// Moves `path` to the Trash, where the user can still take back a login they removed by mistake.
fn trash(path: &std::path::Path) {
    if !path.exists() {
        return;
    }
    let url = objc2_foundation::NSURL::fileURLWithPath(&objc2_foundation::NSString::from_str(&path.to_string_lossy()));
    if let Err(why) =
        objc2_foundation::NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error(&url, None)
    {
        eprintln!("claude account folder: {why:?}");
    }
}
