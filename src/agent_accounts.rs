//! The agent accounts the user keeps in the app (E238): whether the app switches them at all, their list per agent and
//! the one new sessions run with in the settings, an API key in the keychain, an account's configuration folder in
//! the data folder.

use std::path::{Path, PathBuf};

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
    settle(&mut Settings::load_user());
}

/// [`settle_default`] on `settings`.
fn settle(settings: &mut Settings) {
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
    all_in(&Settings::load_user(), harness)
}

fn all_in(settings: &Settings, harness: Harness) -> Vec<Account> {
    accounts::list(&settings.get(kept(harness)), own_name(harness), harness)
}

/// The account of `harness` new sessions run with; the own one when the chosen one is gone.
pub(crate) fn active(harness: Harness) -> Account {
    active_in(&Settings::load_user(), harness)
}

fn active_in(settings: &Settings, harness: Harness) -> Account {
    let id = settings.get(chosen_id(harness));
    let mut all = all_in(settings, harness);
    match all.iter().position(|account| account.id == id) {
        Some(at) => all.swap_remove(at),
        None => all.swap_remove(0),
    }
}

/// Makes `id` the account of `harness` new sessions run with.
pub(crate) fn activate(harness: Harness, id: &str) {
    activate_in(&mut Settings::load_user(), harness, id);
}

fn activate_in(settings: &mut Settings, harness: Harness, id: &str) {
    if let Err(why) = settings.set(chosen_id(harness), &id.to_string()) {
        eprintln!("agent account: {why}");
    }
}

/// The active account of `harness` as a session that starts now needs it; none while the app switches no accounts.
pub(crate) fn chosen(secrets: &dyn SecretStore, harness: Harness) -> Option<Chosen> {
    chosen_in(&Settings::load_user(), secrets, harness)
}

fn chosen_in(settings: &Settings, secrets: &dyn SecretStore, harness: Harness) -> Option<Chosen> {
    settings
        .get(&ENABLED)
        .then(|| chosen_for(secrets, &active_in(settings, harness)))
        .flatten()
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
fn keep(settings: &mut Settings, harness: Harness, accounts: &[Account]) {
    let named = |a: &&Account| !a.is_own() || a.name != own_name(harness);
    let kept: Vec<Value> = accounts.iter().filter(named).map(Account::to_json).collect();
    if let Err(why) = settings.set(self::kept(harness), &kept) {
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
    add_in(
        &mut Settings::load_user(),
        &*cx.secrets().store(),
        harness,
        name,
        kind,
        key,
    )
}

fn add_in(
    settings: &mut Settings,
    secrets: &dyn SecretStore,
    harness: Harness,
    name: &str,
    kind: Kind,
    key: Option<&str>,
) -> Result<Account, Explained> {
    let mut all = all_in(settings, harness);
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
        secrets
            .set(&account.key_name(), key.trim())
            .map_err(|why| Explained(why.to_string()))?;
    }
    all.push(account.clone());
    keep(settings, harness, &all);
    Ok(account)
}

/// Names account `id` of `harness` `name`; the own account too.
pub(crate) fn rename(harness: Harness, id: &str, name: &str) {
    rename_in(&mut Settings::load_user(), harness, id, name);
}

fn rename_in(settings: &mut Settings, harness: Harness, id: &str, name: &str) {
    let mut all = all_in(settings, harness);
    if let Some(account) = all.iter_mut().find(|account| account.id == id) {
        account.name = name.trim().to_string();
    }
    keep(settings, harness, &all);
}

/// Forgets account `id` of `harness`: its key leaves the keychain and its configuration folder goes to the Trash; the
/// own account stays.
pub(crate) fn remove(cx: &AppContext, harness: Harness, id: &str) {
    let secrets = cx.secrets().store();
    remove_in(&mut Settings::load_user(), &*secrets, harness, id, &folder(harness));
}

/// [`remove`] with the settings, the keychain and the folder of the accounts' configuration folders.
fn remove_in(settings: &mut Settings, secrets: &dyn SecretStore, harness: Harness, id: &str, folders: &Path) {
    let mut all = all_in(settings, harness);
    let Some(at) = all.iter().position(|account| account.id == id && !account.is_own()) else {
        return;
    };
    let account = all.remove(at);
    keep(settings, harness, &all);
    if settings.get(chosen_id(harness)) == id {
        activate_in(settings, harness, accounts::OWN);
    }
    if account.kind == Kind::ApiKey {
        let _ = secrets.delete(&account.key_name());
    }
    if let Some(folder) = account.folder(folders) {
        trash(&folder);
    }
}

/// Moves `path` to the Trash, where the user can still take back a login they removed by mistake.
fn trash(path: &Path) {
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
    use ide_core::testing::Scratch;
    use ide_secrets::Memory;

    use super::*;

    fn settings(dir: &Scratch) -> Settings {
        Settings::load(dir.path().join("settings.json"))
    }

    #[test]
    fn a_new_installation_settles_off_and_settles_only_once() {
        let dir = Scratch::new("accounts-new");
        let mut settings = settings(&dir);
        settle(&mut settings);
        assert!(!settings.get(&ENABLED));
        assert!(settings.user_values().contains_key(ENABLED.declared().name));
        settings.set(&ENABLED, &true).unwrap();
        settle(&mut settings);
        assert!(settings.get(&ENABLED), "a settled switch keeps what the user chose");
    }

    #[test]
    fn settings_of_an_earlier_version_settle_on() {
        let dir = Scratch::new("accounts-earlier");
        std::fs::write(dir.path().join("settings.json"), r#"{"fontSize": 13.0}"#).unwrap();
        let mut settings = settings(&dir);
        settle(&mut settings);
        assert!(settings.get(&ENABLED));
    }

    #[test]
    fn an_unreadable_settings_file_stays_as_it_is() {
        let dir = Scratch::new("accounts-damaged");
        let file = dir.path().join("settings.json");
        std::fs::write(&file, "not json").unwrap();
        let mut settings = settings(&dir);
        settle(&mut settings);
        assert!(!settings.get(&ENABLED));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "not json");
    }

    #[test]
    fn the_own_account_comes_first_and_is_kept_only_once_named() {
        let dir = Scratch::new("accounts-own");
        let mut settings = settings(&dir);
        let own = all_in(&settings, Harness::Claude);
        assert_eq!(own.len(), 1);
        assert!(own[0].is_own());
        assert_eq!(own[0].name, own_name(Harness::Claude));
        let secrets = Memory::default();
        let work = add_in(&mut settings, &secrets, Harness::Claude, "  Work ", Kind::Login, None).unwrap();
        assert_eq!(
            (work.name.as_str(), work.kind, work.harness),
            ("Work", Kind::Login, Harness::Claude)
        );
        assert!(work.id.starts_with('a'), "{}", work.id);
        let names: Vec<String> = all_in(&settings, Harness::Claude).into_iter().map(|a| a.name).collect();
        assert_eq!(names, vec![own_name(Harness::Claude).to_string(), "Work".to_string()]);
        assert_eq!(
            settings.get(&CLAUDE_ACCOUNTS).len(),
            1,
            "the unnamed own account is not kept"
        );
        rename_in(&mut settings, Harness::Claude, accounts::OWN, " Mine ");
        assert_eq!(all_in(&settings, Harness::Claude)[0].name, "Mine");
        assert_eq!(settings.get(&CLAUDE_ACCOUNTS).len(), 2);
        rename_in(&mut settings, Harness::Claude, "gone", "Nobody");
        let names: Vec<String> = all_in(&settings, Harness::Claude).into_iter().map(|a| a.name).collect();
        assert_eq!(names, vec!["Mine".to_string(), "Work".to_string()]);
        assert_eq!(
            all_in(&settings, Harness::Codex).len(),
            1,
            "each agent keeps its own accounts"
        );
    }

    #[test]
    fn the_active_account_is_the_own_one_until_another_is_chosen_and_after_it_is_gone() {
        let dir = Scratch::new("accounts-active");
        let mut settings = settings(&dir);
        let secrets = Memory::default();
        assert!(active_in(&settings, Harness::Codex).is_own());
        let work = add_in(&mut settings, &secrets, Harness::Codex, "Work", Kind::Login, None).unwrap();
        activate_in(&mut settings, Harness::Codex, &work.id);
        assert_eq!(active_in(&settings, Harness::Codex), work);
        assert!(active_in(&settings, Harness::Claude).is_own());
        activate_in(&mut settings, Harness::Codex, "gone");
        assert!(active_in(&settings, Harness::Codex).is_own());
    }

    #[test]
    fn a_session_gets_the_chosen_account_with_its_key_only_while_accounts_are_on() {
        let dir = Scratch::new("accounts-chosen");
        let mut settings = settings(&dir);
        let secrets = Memory::default();
        let key = add_in(
            &mut settings,
            &secrets,
            Harness::Claude,
            "Key",
            Kind::ApiKey,
            Some(" sk-1 "),
        )
        .unwrap();
        assert_eq!(secrets.get(&key.key_name()).unwrap().as_deref(), Some("sk-1"));
        activate_in(&mut settings, Harness::Claude, &key.id);
        assert!(
            chosen_in(&settings, &secrets, Harness::Claude).is_none(),
            "accounts are off"
        );
        settings.set(&ENABLED, &true).unwrap();
        let chosen = chosen_in(&settings, &secrets, Harness::Claude).unwrap();
        assert_eq!(chosen.account, key);
        assert_eq!(chosen.key.as_deref(), Some("sk-1"));
        assert_eq!(chosen.accounts, folder(Harness::Claude));
        assert!(
            chosen_in(&settings, &secrets, Harness::Codex).is_none(),
            "the own account needs nothing"
        );
        let login = add_in(&mut settings, &secrets, Harness::Claude, "Login", Kind::Login, None).unwrap();
        assert_eq!(chosen_for(&secrets, &login).unwrap().key, None);
    }

    #[test]
    fn a_removed_account_takes_its_key_along_and_the_own_one_becomes_active() {
        let dir = Scratch::new("accounts-remove");
        let mut settings = settings(&dir);
        let secrets = Memory::default();
        let folders = dir.path().join("claude-accounts");
        let key = add_in(
            &mut settings,
            &secrets,
            Harness::Claude,
            "Key",
            Kind::ApiKey,
            Some("sk-2"),
        )
        .unwrap();
        let login = add_in(&mut settings, &secrets, Harness::Claude, "Login", Kind::Login, None).unwrap();
        activate_in(&mut settings, Harness::Claude, &key.id);
        remove_in(&mut settings, &secrets, Harness::Claude, &key.id, &folders);
        assert_eq!(secrets.get(&key.key_name()).unwrap(), None);
        assert_eq!(settings.get(&CLAUDE_ACTIVE), accounts::OWN);
        let ids: Vec<String> = all_in(&settings, Harness::Claude).into_iter().map(|a| a.id).collect();
        assert_eq!(ids, vec![accounts::OWN.to_string(), login.id.clone()]);
        activate_in(&mut settings, Harness::Claude, &login.id);
        remove_in(&mut settings, &secrets, Harness::Claude, accounts::OWN, &folders);
        assert_eq!(all_in(&settings, Harness::Claude).len(), 2, "the own account stays");
        remove_in(&mut settings, &secrets, Harness::Claude, &login.id, &folders);
        assert_eq!(all_in(&settings, Harness::Claude).len(), 1);
        assert!(active_in(&settings, Harness::Claude).is_own());
    }

    #[test]
    fn the_accounts_of_each_agent_have_a_name_and_a_folder_of_their_own() {
        assert_eq!(agent_name(Harness::Claude), "Claude");
        assert_eq!(agent_name(Harness::Codex), "Codex");
        assert_ne!(folder(Harness::Claude), folder(Harness::Codex));
        assert!(folder(Harness::Codex).ends_with("codex-accounts"));
        assert_ne!(own_name(Harness::Claude), own_name(Harness::Codex));
    }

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
