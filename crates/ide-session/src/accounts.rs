//! Claude accounts (E238): the login of `claude` itself, further claude.ai logins each in a configuration folder of its
//! own, and API keys. A session takes the account that is chosen when it starts; a login account shares everything of
//! the user's configuration folder but its login, so settings, skills, plugins and history are the same in each.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

/// The account `claude` uses without the app choosing one: its own login, or the key the login shell sets.
pub const OWN: &str = "own";

/// How an account signs in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// A claude.ai login that `claude` keeps in the account's configuration folder; the own account keeps the user's.
    Login,
    /// An API key from the Claude Console, which the app keeps in the keychain.
    ApiKey,
}

/// An account sessions may run with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// What the app knows it by; also names its configuration folder and its key in the keychain.
    pub id: String,
    /// The name the user gave it.
    pub name: String,
    /// How it signs in.
    pub kind: Kind,
}

impl Account {
    /// The account `claude` uses on its own.
    pub fn own(name: &str) -> Account {
        Account {
            id: OWN.into(),
            name: name.into(),
            kind: Kind::Login,
        }
    }

    /// Whether this is the account `claude` uses on its own.
    pub fn is_own(&self) -> bool {
        self.id == OWN
    }

    /// The account in the form the settings keep.
    pub fn to_json(&self) -> Value {
        let kind = match self.kind {
            Kind::Login => "login",
            Kind::ApiKey => "apiKey",
        };
        json!({"id": self.id, "name": self.name, "kind": kind})
    }

    /// An account as the settings keep it.
    pub fn from_json(value: &Value) -> Option<Account> {
        let kind = match value.get("kind")?.as_str()? {
            "login" => Kind::Login,
            "apiKey" => Kind::ApiKey,
            _ => return None,
        };
        let id = value.get("id")?.as_str()?.to_string();
        let valid = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        valid.then(|| Account {
            id,
            name: value
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            kind,
        })
    }

    /// The name of its key in the keychain.
    pub fn key_name(&self) -> String {
        format!("claude.account.{}", self.id)
    }

    /// The configuration folder of a login account other than the own one, under `accounts`.
    pub fn folder(&self, accounts: &Path) -> Option<PathBuf> {
        (self.kind == Kind::Login && !self.is_own()).then(|| accounts.join(&self.id))
    }
}

/// The accounts the settings keep, the own one first whether kept or not, named `own_name` when it has no name.
pub fn list(kept: &[Value], own_name: &str) -> Vec<Account> {
    let mut accounts: Vec<Account> = kept.iter().filter_map(Account::from_json).collect();
    accounts.dedup_by(|a, b| a.id == b.id);
    if let Some(at) = accounts.iter().position(Account::is_own) {
        let own = accounts.remove(at);
        accounts.insert(0, own);
    } else {
        accounts.insert(0, Account::own(own_name));
    }
    if accounts[0].name.is_empty() {
        accounts[0].name = own_name.into();
    }
    accounts[0].kind = Kind::Login;
    accounts
}

/// A new account id that `taken` does not have yet, from `seed`, such as the time.
pub fn new_id(seed: u128, taken: &[Account]) -> String {
    let mut n = seed;
    loop {
        let id = format!("a{n:x}");
        if !taken.iter().any(|account| account.id == id) {
            return id;
        }
        n += 1;
    }
}

/// `env`, the login shell's environment, for a session of `account`: a login account's folder in `CLAUDE_CONFIG_DIR`,
/// an API key in `ANTHROPIC_API_KEY` from `key` in the user's folder, and without a key of the shell.
pub fn apply(env: &mut Vec<(String, String)>, account: &Account, accounts: &Path, key: Option<&str>) {
    if account.is_own() {
        return;
    }
    env.retain(|(name, _)| !matches!(name.as_str(), "ANTHROPIC_API_KEY" | "ANTHROPIC_AUTH_TOKEN"));
    match account.kind {
        Kind::Login => {
            if let Some(folder) = account.folder(accounts) {
                env.retain(|(name, _)| name != "CLAUDE_CONFIG_DIR");
                env.push(("CLAUDE_CONFIG_DIR".into(), folder.to_string_lossy().into_owned()));
            }
        }
        Kind::ApiKey => {
            if let Some(key) = key {
                env.push(("ANTHROPIC_API_KEY".into(), key.to_string()));
            }
        }
    }
}

/// The account a session that starts now runs with, as the app hands it over: with the folder that holds the login
/// accounts' configuration folders, and the key of an API key account.
#[derive(Debug, Clone)]
pub struct Chosen {
    /// The account.
    pub account: Account,
    /// Where login accounts keep their configuration folders.
    pub accounts: PathBuf,
    /// The key of an API key account, read from the keychain.
    pub key: Option<String>,
}

impl Chosen {
    /// Readies `env`, the login shell's environment, for a session of the account, sharing the user's configuration
    /// with a login account's folder first; off the main thread, as it touches files.
    pub fn prepare(&self, env: &mut Vec<(String, String)>) -> io::Result<()> {
        let shared = match self.account.folder(&self.accounts) {
            Some(folder) => share(&folder, &crate::history::config_dir(env), &ide_core::home()),
            None => Ok(()),
        };
        apply(env, &self.account, &self.accounts, self.key.as_deref());
        shared
    }
}

/// The plan's usage windows of the account `env` signs in with, which `claude` at `exe` reads without a prompt, so
/// without cost; blocks until it answered, so worker threads only. None where it cannot tell, such as for an API key.
pub fn usage_of(exe: &Path, env: Vec<(String, String)>, cwd: &Path) -> Option<Vec<crate::UsageWindow>> {
    let launch = ide_claude::Launch::new(exe, env, cwd);
    let thread = ide_thread::Thread::new(ide_thread::ThreadId::from("usage"), crate::agents::CLAUDE, cwd);
    let session =
        ide_claude::session::Session::start(ide_process::Supervisor::global(), &launch, thread, |_| {}).ok()?;
    let report = session.usage().wait();
    session.close_input();
    let windows = report.ok()?.windows.into_iter().map(|window| crate::UsageWindow {
        name: window.name,
        utilization: window.utilization,
        resets_at: window.resets_at,
    });
    Some(windows.collect())
}

/// What a login account's folder never takes from the user's: the login `claude` keeps there on some systems.
const OWN_ONLY: &[&str] = &[".credentials.json", ".credentials.lock", ".claude.json"];

/// What in a name marks a login of `claude`'s, which an account never shares, should a later version keep one under
/// a new name.
const LOGIN_MARKS: &[&str] = &["credential", "auth", "token", "oauth", "keychain", "login"];

/// Whether the entry `name` of the user's configuration folder stays theirs alone.
fn own_only(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    OWN_ONLY.contains(&name) || LOGIN_MARKS.iter().any(|mark| lower.contains(mark))
}

/// What the user's `.claude.json` holds of their login, which a login account's copy leaves out.
const LOGIN_KEYS: &[&str] = &[
    "oauthAccount",
    "primaryApiKey",
    "customApiKeyResponses",
    "userID",
    "s1mAccessCache",
];

/// The `.claude.json` that belongs to configuration folder `base`: beside the home folder for `~/.claude`, inside it
/// for one `CLAUDE_CONFIG_DIR` names.
pub fn state_file(base: &Path, home: &Path) -> PathBuf {
    if base == home.join(".claude") {
        home.join(".claude.json")
    } else {
        base.join(".claude.json")
    }
}

/// Readies `folder`, a login account's configuration folder, to share everything of `base`, the user's, but the
/// login: a link to each of its entries, and a copy of its `.claude.json` without the login, whose MCP servers follow
/// the user's each time.
pub fn share(folder: &Path, base: &Path, home: &Path) -> io::Result<()> {
    std::fs::create_dir_all(folder)?;
    std::fs::create_dir_all(base)?;
    for entry in std::fs::read_dir(base)?.flatten() {
        let name = entry.file_name();
        if own_only(&name.to_string_lossy()) {
            continue;
        }
        let link = folder.join(&name);
        if link.symlink_metadata().is_err() {
            std::os::unix::fs::symlink(entry.path(), &link)?;
        }
    }
    let theirs = read_object(&state_file(base, home));
    let path = folder.join(".claude.json");
    let mut ours = match read_object(&path) {
        Some(ours) => ours,
        None => {
            let mut copy = theirs.clone().unwrap_or_default();
            for key in LOGIN_KEYS {
                copy.remove(*key);
            }
            copy
        }
    };
    let servers = theirs.and_then(|mut theirs| theirs.remove("mcpServers"));
    if ours.get("mcpServers") == servers.as_ref() && path.exists() {
        return Ok(());
    }
    match servers {
        Some(servers) => ours.insert("mcpServers".into(), servers),
        None => ours.remove("mcpServers"),
    };
    let text = serde_json::to_string_pretty(&Value::Object(ours)).map_err(io::Error::other)?;
    let partial = folder.join(".claude.json.partial");
    std::fs::write(&partial, text)?;
    std::fs::rename(&partial, &path)
}

fn read_object(path: &Path) -> Option<Map<String, Value>> {
    let text = std::fs::read_to_string(path).ok()?;
    match serde_json::from_str(&text).ok()? {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: &str, kind: Kind) -> Account {
        Account {
            id: id.into(),
            name: id.into(),
            kind,
        }
    }

    fn value(env: &[(String, String)], name: &str) -> Option<String> {
        env.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone())
    }

    #[test]
    fn the_own_account_comes_first_and_is_always_there() {
        let kept = vec![
            account("a1", Kind::ApiKey).to_json(),
            json!({"id": "own", "name": "", "kind": "apiKey"}),
        ];
        let accounts = list(&kept, "Mine");
        assert_eq!(accounts[0], Account::own("Mine"));
        assert_eq!(accounts[1].id, "a1");
        assert_eq!(list(&[], "Mine"), vec![Account::own("Mine")]);
    }

    #[test]
    fn an_account_with_an_id_that_could_leave_its_folder_is_dropped() {
        let kept = vec![
            json!({"id": "../x", "name": "x", "kind": "login"}),
            json!({"id": "b", "kind": "other"}),
        ];
        assert_eq!(list(&kept, "Mine").len(), 1);
    }

    #[test]
    fn a_login_account_gets_its_folder_and_loses_the_shells_key() {
        let mut env = vec![
            ("ANTHROPIC_API_KEY".to_string(), "shell".to_string()),
            ("CLAUDE_CONFIG_DIR".to_string(), "/x".to_string()),
        ];
        apply(&mut env, &account("a1", Kind::Login), Path::new("/accounts"), None);
        assert_eq!(value(&env, "ANTHROPIC_API_KEY"), None);
        assert_eq!(value(&env, "CLAUDE_CONFIG_DIR").as_deref(), Some("/accounts/a1"));
    }

    #[test]
    fn a_key_account_runs_in_the_users_folder_with_its_key() {
        let mut env = vec![("CLAUDE_CONFIG_DIR".to_string(), "/mine".to_string())];
        apply(
            &mut env,
            &account("k", Kind::ApiKey),
            Path::new("/accounts"),
            Some("sk-1"),
        );
        assert_eq!(value(&env, "ANTHROPIC_API_KEY").as_deref(), Some("sk-1"));
        assert_eq!(value(&env, "CLAUDE_CONFIG_DIR").as_deref(), Some("/mine"));
    }

    #[test]
    fn the_own_account_leaves_the_shell_as_it_is() {
        let mut env = vec![("ANTHROPIC_API_KEY".to_string(), "shell".to_string())];
        apply(&mut env, &Account::own("Mine"), Path::new("/accounts"), None);
        assert_eq!(value(&env, "ANTHROPIC_API_KEY").as_deref(), Some("shell"));
    }

    #[test]
    fn whatever_is_named_like_a_login_stays_the_users() {
        for name in [
            ".credentials.json",
            "oauth-cache.json",
            "AuthState",
            "tokens",
            ".claude.json",
        ] {
            assert!(own_only(name), "{name}");
        }
        for name in ["settings.json", "skills", "projects", "CLAUDE.md", "plugins"] {
            assert!(!own_only(name), "{name}");
        }
    }

    #[test]
    fn a_shared_folder_links_everything_but_the_login() {
        let root = std::env::temp_dir().join(format!("accounts-share-{}", std::process::id()));
        let (home, folder) = (root.join("home"), root.join("accounts/a1"));
        let base = home.join(".claude");
        std::fs::create_dir_all(base.join("skills")).unwrap();
        std::fs::write(base.join("settings.json"), "{}").unwrap();
        std::fs::write(base.join(".credentials.json"), "secret").unwrap();
        let state = json!({"oauthAccount": {"email": "x"}, "mcpServers": {"a": {}}, "theme": "dark"});
        std::fs::write(home.join(".claude.json"), state.to_string()).unwrap();
        share(&folder, &base, &home).unwrap();
        assert!(
            folder
                .join("skills")
                .symlink_metadata()
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(
            folder
                .join("settings.json")
                .symlink_metadata()
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(!folder.join(".credentials.json").exists());
        let ours = read_object(&folder.join(".claude.json")).unwrap();
        assert!(!ours.contains_key("oauthAccount"));
        assert_eq!(ours["theme"], "dark");
        let mut ours = ours;
        ours.insert("oauthAccount".into(), json!({"email": "y"}));
        std::fs::write(folder.join(".claude.json"), Value::Object(ours).to_string()).unwrap();
        let state = json!({"mcpServers": {"b": {}}});
        std::fs::write(home.join(".claude.json"), state.to_string()).unwrap();
        share(&folder, &base, &home).unwrap();
        let ours = read_object(&folder.join(".claude.json")).unwrap();
        assert_eq!(ours["oauthAccount"]["email"], "y");
        assert_eq!(ours["mcpServers"], json!({"b": {}}));
        let _ = std::fs::remove_dir_all(&root);
    }
}
