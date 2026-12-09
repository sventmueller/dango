//! The agent accounts the user keeps in the app (E238): whether the app switches them at all, their list per agent and
//! the one new sessions run with in the settings, an API key in the keychain, an account's configuration folder in
//! the data folder.

use std::path::PathBuf;

use ide_core::explain::Explained;
use ide_core::settings::{Declared, Key, Settings, Sharing};
use ide_secrets::SecretStore;
use ide_session::accounts::{self, Account, Chosen, Harness, Kind};
use serde_json::Value;
use splat_i18n::t;

use crate::context::AppContext;

/// Whether the app offers accounts besides the agents' own; off, every session runs with the agent's own login.
pub(crate) const ENABLED: Key<bool> = Key::user("agentAccounts", Sharing::PerMac, || false);

/// Claude's accounts besides the own one, as `ide_session::accounts` writes them.
const CLAUDE_ACCOUNTS: Key<Vec<Value>> = Key::user("claudeAccounts", Sharing::PerMac, Vec::new);

/// The id of the Claude account new sessions run with.
const CLAUDE_ACTIVE: Key<String> = Key::user("claudeAccount", Sharing::PerMac, || accounts::OWN.to_string());

/// Codex's accounts besides the own one.
const CODEX_ACCOUNTS: Key<Vec<Value>> = Key::user("codexAccounts", Sharing::PerMac, Vec::new);

/// The id of the Codex account new sessions run with.
const CODEX_ACTIVE: Key<String> = Key::user("codexAccount", Sharing::PerMac, || accounts::OWN.to_string());

/// The settings of the accounts, for the registry of every setting.
pub(crate) const SETTINGS: &[Declared] = &[
    ENABLED.declared(),
    CLAUDE_ACCOUNTS.declared(),
    CLAUDE_ACTIVE.declared(),
    CODEX_ACCOUNTS.declared(),
    CODEX_ACTIVE.declared(),
];

fn kept(harness: Harness) -> &'static Key<Vec<Value>> {
    match harness {
        Harness::Claude => &CLAUDE_ACCOUNTS,
        Harness::Codex => &CODEX_ACCOUNTS,
    }
}

fn chosen_id(harness: Harness) -> &'static Key<String> {
    match harness {
        Harness::Claude => &CLAUDE_ACTIVE,
        Harness::Codex => &CODEX_ACTIVE,
    }
}

/// Fixes whether the app switches accounts the first time this version starts: on for a Mac whose settings an earlier
/// version wrote, which showed the account menu unasked, off for a new installation; call before anything writes the
/// settings.
pub(crate) fn settle_default() {
    // The self-tests' pictures show the toolbar as a new installation has it.
    if cfg!(feature = "selftest") {
        return;
    }
    let mut settings = Settings::load_user();
    // A file the app cannot read stays as it is, and so does the switch.
    if !settings.problems().is_empty() {
        return;
    }
    let Some(on) = first_default(&settings.user_values()) else {
        return;
    };
    if let Err(why) = settings.set(&ENABLED, &on) {
        eprintln!("agent accounts: {why}");
    }
}

/// What the switch starts as given `values`, the user's settings: on after an earlier version, off for a new
/// installation, whose settings hold nothing yet, none once it is set.
fn first_default(values: &serde_json::Map<String, Value>) -> Option<bool> {
    if values.contains_key(ENABLED.declared().name) {
        return None;
    }
    Some(!values.is_empty())
}

/// Whether the app switches accounts.
pub(crate) fn enabled() -> bool {
    Settings::load_user().get(&ENABLED)
}

/// The agent's name as the menu groups its accounts.
pub(crate) fn agent_name(harness: Harness) -> &'static str {
    match harness {
        Harness::Claude => "Claude",
        Harness::Codex => "Codex",
    }
}

/// Where the accounts of `harness` keep their configuration folders.
pub(crate) fn folder(harness: Harness) -> PathBuf {
    ide_core::paths::data_dir().join(format!("{}-accounts", harness.id()))
}

/// What the own account of `harness` is called until the user names it.
fn own_name(harness: Harness) -> &'static str {
    match harness {
        Harness::Claude => t("Eigenes Claude-Konto"),
        Harness::Codex => t("Eigenes Codex-Konto"),
    }
}

/// Every account of `harness`, the own one first.
pub(crate) fn all(harness: Harness) -> Vec<Account> {
    accounts::list(&Settings::load_user().get(kept(harness)), own_name(harness), harness)
}

/// The account of `harness` new sessions run with; the own one when the chosen one is gone.
pub(crate) fn active(harness: Harness) -> Account {
    let id = Settings::load_user().get(chosen_id(harness));
    let mut all = all(harness);
    match all.iter().position(|account| account.id == id) {
        Some(at) => all.swap_remove(at),
        None => all.swap_remove(0),
    }
}

/// Makes `id` the account of `harness` new sessions run with.
pub(crate) fn activate(harness: Harness, id: &str) {
    if let Err(why) = Settings::load_user().set(chosen_id(harness), &id.to_string()) {
        eprintln!("agent account: {why}");
    }
}

/// The active account of `harness` as a session that starts now needs it; none while the app switches no accounts.
pub(crate) fn chosen(secrets: &dyn SecretStore, harness: Harness) -> Option<Chosen> {
    enabled().then(|| chosen_for(secrets, &active(harness))).flatten()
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
        accounts: folder(account.harness),
        account,
        key,
    })
}

/// Keeps `accounts` of `harness` in the settings, the own one only once the user named it.
fn keep(harness: Harness, accounts: &[Account]) {
    let named = |a: &&Account| !a.is_own() || a.name != own_name(harness);
    let kept: Vec<Value> = accounts.iter().filter(named).map(Account::to_json).collect();
    if let Err(why) = Settings::load_user().set(self::kept(harness), &kept) {
        eprintln!("agent accounts: {why}");
    }
}

/// Adds an account of `harness` named `name` of `kind`, with `key` in the keychain for an API key account; the new
/// account.
pub(crate) fn add(
    cx: &AppContext,
    harness: Harness,
    name: &str,
    kind: Kind,
    key: Option<&str>,
) -> Result<Account, Explained> {
    let mut all = all(harness);
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let account = Account {
        id: accounts::new_id(seed, &all),
        name: name.trim().to_string(),
        kind,
        harness,
    };
    if let Some(key) = key {
        cx.secrets()
            .store()
            .set(&account.key_name(), key.trim())
            .map_err(|why| Explained(why.to_string()))?;
    }
    all.push(account.clone());
    keep(harness, &all);
    Ok(account)
}

/// Names account `id` of `harness` `name`; the own account too.
pub(crate) fn rename(harness: Harness, id: &str, name: &str) {
    let mut all = all(harness);
    if let Some(account) = all.iter_mut().find(|account| account.id == id) {
        account.name = name.trim().to_string();
    }
    keep(harness, &all);
}

/// Forgets account `id` of `harness`: its key leaves the keychain and its configuration folder goes to the Trash; the
/// own account stays.
pub(crate) fn remove(cx: &AppContext, harness: Harness, id: &str) {
    let mut all = all(harness);
    let Some(at) = all.iter().position(|account| account.id == id && !account.is_own()) else {
        return;
    };
    let account = all.remove(at);
    keep(harness, &all);
    if Settings::load_user().get(chosen_id(harness)) == id {
        activate(harness, accounts::OWN);
    }
    if account.kind == Kind::ApiKey {
        let _ = cx.secrets().store().delete(&account.key_name());
    }
    if let Some(folder) = account.folder(&folder(harness)) {
        trash(&folder);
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
        eprintln!("agent account folder: {why:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_turns_accounts_on_and_a_new_installation_leaves_them_off() {
        let values = |text: &str| match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(values)) => values,
            _ => serde_json::Map::new(),
        };
        assert_eq!(first_default(&values("{}")), Some(false), "a new installation");
        assert_eq!(
            first_default(&values(r#"{"version": 1, "fontSize": 13.0}"#)),
            Some(true),
            "settings of an earlier version"
        );
        assert_eq!(
            first_default(&values(r#"{"version": 1, "agentAccounts": false}"#)),
            None,
            "already settled"
        );
    }
}
