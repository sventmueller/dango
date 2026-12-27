//! The agent accounts the user keeps in the app (E238), without a window: whether the app switches them at all, their
//! list per agent and the one new sessions run with in the settings, and an API key in the keychain. The app tells the
//! user what could not be kept and moves an account's configuration folder to the Trash.

#![forbid(unsafe_code)]

pub mod switching;
pub mod wire;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ide_core::explain::Explained;
use ide_core::settings::{Declared, Key, Settings, Sharing};
use ide_secrets::{SecretError, SecretStore};
use ide_session::accounts::{self, Account, Chosen, Harness, Kind};
use serde_json::Value;
use splat_i18n::t;

/// Whether the app offers accounts besides the agents' own; off, every session runs with the agent's own login.
pub const ENABLED: Key<bool> = Key::user("agentAccounts", Sharing::PerMac, || false);

/// Whether another subscription takes over at a limit; off until the user ticks it in the account menu.
pub const AUTOMATIC: Key<bool> = Key::user("agentAccountsSwitch", Sharing::PerMac, || false);

/// Until when each account waits for its limit, in seconds since 1970 by [`Account::usage_key`].
const WAITING: Key<BTreeMap<String, u64>> = Key::user("agentAccountsWaiting", Sharing::PerMac, BTreeMap::new);

/// Claude's accounts besides the own one, as `ide_session::accounts` writes them.
const CLAUDE_ACCOUNTS: Key<Vec<Value>> = Key::user("claudeAccounts", Sharing::PerMac, Vec::new);

/// The id of the Claude account new sessions run with.
const CLAUDE_ACTIVE: Key<String> = Key::user("claudeAccount", Sharing::PerMac, || accounts::OWN.to_string());

/// Codex's accounts besides the own one.
const CODEX_ACCOUNTS: Key<Vec<Value>> = Key::user("codexAccounts", Sharing::PerMac, Vec::new);

/// The id of the Codex account new sessions run with.
const CODEX_ACTIVE: Key<String> = Key::user("codexAccount", Sharing::PerMac, || accounts::OWN.to_string());

/// The settings of the accounts, for the registry of every setting.
pub const SETTINGS: &[Declared] = &[
    ENABLED.declared(),
    CLAUDE_ACCOUNTS.declared(),
    CLAUDE_ACTIVE.declared(),
    CODEX_ACCOUNTS.declared(),
    AUTOMATIC.declared(),
    WAITING.declared(),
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
pub fn settle(settings: &mut Settings) -> std::io::Result<()> {
    // A file the app cannot read stays as it is, and so does the switch.
    if !settings.problems().is_empty() {
        return Ok(());
    }
    match first_default(&settings.user_values()) {
        Some(on) => settings.set(&ENABLED, &on),
        None => Ok(()),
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

/// The agent's name as the menu groups its accounts.
pub fn agent_name(harness: Harness) -> &'static str {
    match harness {
        Harness::Claude => "Claude",
        Harness::Codex => "Codex",
    }
}

/// Where the accounts of `harness` keep their configuration folders.
pub fn folder(harness: Harness) -> PathBuf {
    ide_core::paths::data_dir().join(format!("{}-accounts", harness.id()))
}

/// The shell line that signs `harness` in with its configuration in `folder`.
pub fn sign_in_line(harness: Harness, folder: &Path) -> String {
    let folder = ide_core::shell_quote::quote(&folder.to_string_lossy());
    match harness {
        Harness::Claude => format!("CLAUDE_CONFIG_DIR={folder} claude auth login --claudeai"),
        Harness::Codex => format!("CODEX_HOME={folder} codex login"),
    }
}

/// [`sign_in_line`] for a machine whose browser the user does not sit at: Codex then shows a code to enter elsewhere
/// instead of waiting for a page of that machine; Claude Code takes the code by itself.
pub fn sign_in_line_away(harness: Harness, folder: &Path) -> String {
    let line = sign_in_line(harness, folder);
    match harness {
        Harness::Claude => line,
        Harness::Codex => line + " --device-auth",
    }
}

/// What the own account of `harness` is called until the user names it.
fn own_name(harness: Harness) -> &'static str {
    match harness {
        Harness::Claude => t("Eigenes Claude-Konto"),
        Harness::Codex => t("Eigenes Codex-Konto"),
    }
}

/// Every account of `harness`, the own one first.
pub fn all(settings: &Settings, harness: Harness) -> Vec<Account> {
    accounts::list(&settings.get(kept(harness)), own_name(harness), harness)
}

/// The account of `harness` new sessions run with; the own one when the chosen one is gone.
pub fn active(settings: &Settings, harness: Harness) -> Account {
    let id = settings.get(chosen_id(harness));
    let mut all = all(settings, harness);
    match all.iter().position(|account| account.id == id) {
        Some(at) => all.swap_remove(at),
        None => all.swap_remove(0),
    }
}

/// Makes `id` the account of `harness` new sessions run with.
pub fn activate(settings: &mut Settings, harness: Harness, id: &str) -> std::io::Result<()> {
    settings.set(chosen_id(harness), &id.to_string())
}

/// The active account of `harness` as a session that starts now needs it; none while the app switches no accounts.
pub fn chosen(settings: &Settings, secrets: &dyn SecretStore, harness: Harness) -> Option<Chosen> {
    settings
        .get(&ENABLED)
        .then(|| chosen_for(secrets, &active(settings, harness)))
        .flatten()
}

/// `account` as a session needs it, with its key read from the keychain; none for the own account.
pub fn chosen_for(secrets: &dyn SecretStore, account: &Account) -> Option<Chosen> {
    let account = account.clone();
    if account.is_own() {
        return None;
    }
    let key = match account.kind {
        Kind::ApiKey => secrets
            .get(&account.key_name())
            .inspect_err(|error| ide_core::diag::report("reading the key of an agent's account", error))
            .ok()
            .flatten(),
        Kind::Login => None,
    };
    Some(Chosen {
        accounts: folder(account.harness),
        account,
        key,
    })
}

/// Keeps `accounts` of `harness` in the settings, the own one only once the user named it.
fn keep(settings: &mut Settings, harness: Harness, accounts: &[Account]) -> std::io::Result<()> {
    let named = |a: &&Account| !a.is_own() || a.name != own_name(harness);
    let kept: Vec<Value> = accounts.iter().filter(named).map(Account::to_json).collect();
    settings.set(self::kept(harness), &kept)
}

#[derive(Debug)]
pub struct NotAdded {
    pub why: Explained,
    /// Why its key is still in the keychain, where it could not be taken out again.
    pub left: Option<SecretError>,
}

/// Adds an account of `harness` named `name` of `kind`, with `key` in the keychain for an API key account; the new
/// account.
pub fn add(
    settings: &mut Settings,
    secrets: &dyn SecretStore,
    harness: Harness,
    name: &str,
    kind: Kind,
    key: Option<&str>,
) -> Result<Account, NotAdded> {
    let mut all = all(settings, harness);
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
        secrets.set(&account.key_name(), key.trim()).map_err(|why| NotAdded {
            why: Explained(why.to_string()),
            left: None,
        })?;
    }
    all.push(account.clone());
    if let Err(why) = keep(settings, harness, &all) {
        ide_core::diag::report("adding an agent's account", &why);
        let left = key.and_then(|_| secrets.delete(&account.key_name()).err());
        return Err(NotAdded {
            why: Explained::of(&why),
            left,
        });
    }
    Ok(account)
}

/// Names account `id` of `harness` `name`; the own account too.
pub fn rename(settings: &mut Settings, harness: Harness, id: &str, name: &str) -> std::io::Result<()> {
    let mut all = all(settings, harness);
    if let Some(account) = all.iter_mut().find(|account| account.id == id) {
        account.name = name.trim().to_string();
    }
    keep(settings, harness, &all)
}

/// An account taken out of the settings, whose key and configuration folder are still to go.
#[derive(Debug)]
pub struct Removed {
    pub account: Account,
    /// Why new sessions still run with it.
    pub still_active: Option<std::io::Error>,
}

/// Takes account `id` of `harness` out of the settings; none for the own account, which stays, and for one the settings
/// do not hold.
pub fn remove(settings: &mut Settings, harness: Harness, id: &str) -> std::io::Result<Option<Removed>> {
    let mut all = all(settings, harness);
    let Some(at) = all.iter().position(|account| account.id == id && !account.is_own()) else {
        return Ok(None);
    };
    let account = all.remove(at);
    keep(settings, harness, &all)?;
    let still_active = if settings.get(chosen_id(harness)) == id {
        activate(settings, harness, accounts::OWN).err()
    } else {
        None
    };
    Ok(Some(Removed { account, still_active }))
}

/// Deletes the key of `account` from the keychain, where it has one.
pub fn forget_key(secrets: &dyn SecretStore, account: &Account) -> Result<(), SecretError> {
    match account.kind {
        Kind::ApiKey => secrets.delete(&account.key_name()),
        Kind::Login => Ok(()),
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

    fn take_out(settings: &mut Settings, secrets: &dyn SecretStore, id: &str) {
        if let Some(removed) = remove(settings, Harness::Claude, id).unwrap() {
            assert!(removed.still_active.is_none());
            forget_key(secrets, &removed.account).unwrap();
        }
    }

    #[test]
    fn a_new_installation_settles_off_and_settles_only_once() {
        let dir = Scratch::new("accounts-new");
        let mut settings = settings(&dir);
        settle(&mut settings).unwrap();
        assert!(!settings.get(&ENABLED));
        assert!(settings.user_values().contains_key(ENABLED.declared().name));
        settings.set(&ENABLED, &true).unwrap();
        settle(&mut settings).unwrap();
        assert!(settings.get(&ENABLED), "a settled switch keeps what the user chose");
    }

    #[test]
    fn settings_of_an_earlier_version_settle_on() {
        let dir = Scratch::new("accounts-earlier");
        std::fs::write(dir.path().join("settings.json"), r#"{"fontSize": 13.0}"#).unwrap();
        let mut settings = settings(&dir);
        settle(&mut settings).unwrap();
        assert!(settings.get(&ENABLED));
    }

    #[test]
    fn an_unreadable_settings_file_stays_as_it_is() {
        let dir = Scratch::new("accounts-damaged");
        let file = dir.path().join("settings.json");
        std::fs::write(&file, "not json").unwrap();
        let mut settings = settings(&dir);
        settle(&mut settings).unwrap();
        assert!(!settings.get(&ENABLED));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "not json");
    }

    #[test]
    fn the_own_account_comes_first_and_is_kept_only_once_named() {
        let dir = Scratch::new("accounts-own");
        let mut settings = settings(&dir);
        let own = all(&settings, Harness::Claude);
        assert_eq!(own.len(), 1);
        assert!(own[0].is_own());
        assert_eq!(own[0].name, own_name(Harness::Claude));
        let secrets = Memory::default();
        let work = add(&mut settings, &secrets, Harness::Claude, "  Work ", Kind::Login, None).unwrap();
        assert_eq!(
            (work.name.as_str(), work.kind, work.harness),
            ("Work", Kind::Login, Harness::Claude)
        );
        assert!(work.id.starts_with('a'), "{}", work.id);
        let names: Vec<String> = all(&settings, Harness::Claude).into_iter().map(|a| a.name).collect();
        assert_eq!(names, vec![own_name(Harness::Claude).to_string(), "Work".to_string()]);
        assert_eq!(
            settings.get(&CLAUDE_ACCOUNTS).len(),
            1,
            "the unnamed own account is not kept"
        );
        rename(&mut settings, Harness::Claude, accounts::OWN, " Mine ").unwrap();
        assert_eq!(all(&settings, Harness::Claude)[0].name, "Mine");
        assert_eq!(settings.get(&CLAUDE_ACCOUNTS).len(), 2);
        rename(&mut settings, Harness::Claude, "gone", "Nobody").unwrap();
        let names: Vec<String> = all(&settings, Harness::Claude).into_iter().map(|a| a.name).collect();
        assert_eq!(names, vec!["Mine".to_string(), "Work".to_string()]);
        assert_eq!(
            all(&settings, Harness::Codex).len(),
            1,
            "each agent keeps its own accounts"
        );
    }

    #[test]
    fn the_active_account_is_the_own_one_until_another_is_chosen_and_after_it_is_gone() {
        let dir = Scratch::new("accounts-active");
        let mut settings = settings(&dir);
        let secrets = Memory::default();
        assert!(active(&settings, Harness::Codex).is_own());
        let work = add(&mut settings, &secrets, Harness::Codex, "Work", Kind::Login, None).unwrap();
        activate(&mut settings, Harness::Codex, &work.id).unwrap();
        assert_eq!(active(&settings, Harness::Codex), work);
        assert!(active(&settings, Harness::Claude).is_own());
        activate(&mut settings, Harness::Codex, "gone").unwrap();
        assert!(active(&settings, Harness::Codex).is_own());
    }

    #[test]
    fn a_session_gets_the_chosen_account_with_its_key_only_while_accounts_are_on() {
        let dir = Scratch::new("accounts-chosen");
        let mut settings = settings(&dir);
        let secrets = Memory::default();
        let key = add(
            &mut settings,
            &secrets,
            Harness::Claude,
            "Key",
            Kind::ApiKey,
            Some(" sk-1 "),
        )
        .unwrap();
        assert_eq!(secrets.get(&key.key_name()).unwrap().as_deref(), Some("sk-1"));
        activate(&mut settings, Harness::Claude, &key.id).unwrap();
        assert!(
            chosen(&settings, &secrets, Harness::Claude).is_none(),
            "accounts are off"
        );
        settings.set(&ENABLED, &true).unwrap();
        let got = chosen(&settings, &secrets, Harness::Claude).unwrap();
        assert_eq!(got.account, key);
        assert_eq!(got.key.as_deref(), Some("sk-1"));
        assert_eq!(got.accounts, folder(Harness::Claude));
        assert!(
            chosen(&settings, &secrets, Harness::Codex).is_none(),
            "the own account needs nothing"
        );
        let login = add(&mut settings, &secrets, Harness::Claude, "Login", Kind::Login, None).unwrap();
        assert_eq!(chosen_for(&secrets, &login).unwrap().key, None);
    }

    #[test]
    fn a_removed_account_takes_its_key_along_and_the_own_one_becomes_active() {
        let dir = Scratch::new("accounts-remove");
        let mut settings = settings(&dir);
        let secrets = Memory::default();
        let key = add(
            &mut settings,
            &secrets,
            Harness::Claude,
            "Key",
            Kind::ApiKey,
            Some("sk-2"),
        )
        .unwrap();
        let login = add(&mut settings, &secrets, Harness::Claude, "Login", Kind::Login, None).unwrap();
        activate(&mut settings, Harness::Claude, &key.id).unwrap();
        take_out(&mut settings, &secrets, &key.id);
        assert_eq!(secrets.get(&key.key_name()).unwrap(), None);
        assert_eq!(settings.get(&CLAUDE_ACTIVE), accounts::OWN);
        let ids: Vec<String> = all(&settings, Harness::Claude).into_iter().map(|a| a.id).collect();
        assert_eq!(ids, vec![accounts::OWN.to_string(), login.id.clone()]);
        activate(&mut settings, Harness::Claude, &login.id).unwrap();
        take_out(&mut settings, &secrets, accounts::OWN);
        assert_eq!(all(&settings, Harness::Claude).len(), 2, "the own account stays");
        take_out(&mut settings, &secrets, &login.id);
        assert_eq!(all(&settings, Harness::Claude).len(), 1);
        assert!(active(&settings, Harness::Claude).is_own());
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
    fn signing_in_runs_the_agent_with_the_accounts_folder_as_one_word() {
        assert_eq!(
            sign_in_line(Harness::Claude, Path::new("/x/a b")),
            "CLAUDE_CONFIG_DIR='/x/a b' claude auth login --claudeai"
        );
        assert_eq!(
            sign_in_line(Harness::Codex, Path::new("/it's")),
            r"CODEX_HOME='/it'\''s' codex login"
        );
        assert_eq!(
            sign_in_line_away(Harness::Codex, Path::new("/x")),
            "CODEX_HOME='/x' codex login --device-auth"
        );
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
