//! Agent accounts (E238): the login of `claude` or `codex` itself, further subscription logins each in a configuration
//! folder of its own, and API keys. A session takes the account that is chosen when it starts; an account with a folder
//! shares everything of the user's configuration folder but its login, so settings, skills, plugins and history are the
//! same in each.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

/// The account an agent uses without the app choosing one: its own login, or the key the login shell sets.
pub const OWN: &str = "own";

/// The agents whose accounts the app switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Harness {
    /// Claude through its own CLI.
    Claude,
    /// Codex over its app server.
    Codex,
}

impl Harness {
    /// Every harness, in the order the app lists them.
    pub const ALL: [Harness; 2] = [Harness::Claude, Harness::Codex];

    /// Its name in settings, keychain entries and folders.
    pub fn id(self) -> &'static str {
        match self {
            Harness::Claude => "claude",
            Harness::Codex => "codex",
        }
    }

    /// The variable that points the agent at a configuration folder.
    fn folder_variable(self) -> &'static str {
        match self {
            Harness::Claude => "CLAUDE_CONFIG_DIR",
            Harness::Codex => "CODEX_HOME",
        }
    }

    /// The variables through which a login shell may hand the agent a key, which a chosen account replaces.
    fn key_variables(self) -> &'static [&'static str] {
        match self {
            Harness::Claude => &["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"],
            Harness::Codex => &["OPENAI_API_KEY", "CODEX_API_KEY", "CODEX_ACCESS_TOKEN"],
        }
    }

    /// The user's own configuration folder of the agent under the login shell's environment `env`.
    pub fn user_folder(self, env: &[(String, String)]) -> PathBuf {
        match self {
            Harness::Claude => crate::history::config_dir(env),
            Harness::Codex => ide_codex::remote::codex_home(env).unwrap_or_else(|| ide_core::home().join(".codex")),
        }
    }

    /// What of the user's folder an account's folder never shares besides the login: for Codex its shared server's
    /// files, since that server runs with the login it started with.
    fn own_entries(self) -> &'static [&'static str] {
        match self {
            Harness::Claude => &[],
            Harness::Codex => &["app-server-daemon", "app-server-control", "ipc"],
        }
    }
}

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
    /// The agent it belongs to.
    pub harness: Harness,
}

impl Account {
    /// The account `harness` uses on its own.
    pub fn own(name: &str, harness: Harness) -> Account {
        Account {
            id: OWN.into(),
            name: name.into(),
            kind: Kind::Login,
            harness,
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

    /// An account of `harness` as the settings keep it.
    pub fn from_json(value: &Value, harness: Harness) -> Option<Account> {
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
            harness,
        })
    }

    /// The name of its key in the keychain.
    pub fn key_name(&self) -> String {
        format!("{}.account.{}", self.harness.id(), self.id)
    }

    /// What the app files its usage report under, apart from the other agents' accounts.
    pub fn usage_key(&self) -> String {
        match self.harness {
            Harness::Claude => self.id.clone(),
            Harness::Codex => format!("codex:{}", self.id),
        }
    }

    /// The configuration folder of an account other than the own one under `accounts`: a login's for Claude, any
    /// account's for Codex, which keeps an API key in its folder too.
    pub fn folder(&self, accounts: &Path) -> Option<PathBuf> {
        let has = !self.is_own() && (self.kind == Kind::Login || self.harness == Harness::Codex);
        has.then(|| accounts.join(&self.id))
    }
}

/// The accounts of `harness` the settings keep, the own one first whether kept or not, named `own_name` when it has
/// no name.
pub fn list(kept: &[Value], own_name: &str, harness: Harness) -> Vec<Account> {
    let mut accounts: Vec<Account> = kept.iter().filter_map(|v| Account::from_json(v, harness)).collect();
    accounts.dedup_by(|a, b| a.id == b.id);
    if let Some(at) = accounts.iter().position(Account::is_own) {
        let own = accounts.remove(at);
        accounts.insert(0, own);
    } else {
        accounts.insert(0, Account::own(own_name, harness));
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

/// `env`, the login shell's environment, for a session of `account`: its folder in the agent's folder variable, an API
/// key from `key` in the agent's key variables, and without a key of the shell.
pub fn apply(env: &mut Vec<(String, String)>, account: &Account, accounts: &Path, key: Option<&str>) {
    if account.is_own() {
        return;
    }
    let harness = account.harness;
    env.retain(|(name, _)| !harness.key_variables().contains(&name.as_str()));
    if let Some(folder) = account.folder(accounts) {
        env.retain(|(name, _)| name != harness.folder_variable());
        env.push((harness.folder_variable().into(), folder.to_string_lossy().into_owned()));
    }
    if let (Kind::ApiKey, Some(key)) = (&account.kind, key) {
        let variables: &[&str] = match harness {
            Harness::Claude => &["ANTHROPIC_API_KEY"],
            Harness::Codex => &["CODEX_API_KEY", "OPENAI_API_KEY"],
        };
        env.extend(variables.iter().map(|name| ((*name).to_string(), key.to_string())));
    }
}

/// The account a session that starts now runs with, as the app hands it over: with the folder that holds the login
/// accounts' configuration folders, and the key of an API key account.
#[derive(Clone)]
pub struct Chosen {
    /// The account.
    pub account: Account,
    /// Where login accounts keep their configuration folders.
    pub accounts: PathBuf,
    /// The key of an API key account, read from the keychain.
    pub key: Option<String>,
}

impl std::fmt::Debug for Chosen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Chosen")
            .field("account", &self.account)
            .field("accounts", &self.accounts)
            .field("key", &self.key.as_ref().map(|_| "…"))
            .finish()
    }
}

impl Drop for Chosen {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.key);
    }
}

impl Chosen {
    /// Readies `env`, the login shell's environment, for a session of the account, sharing the user's configuration
    /// with the account's folder first; off the main thread, as it touches files.
    pub fn prepare(&self, env: &mut Vec<(String, String)>) -> io::Result<()> {
        let harness = self.account.harness;
        let shared =
            match self.account.folder(&self.accounts) {
                Some(folder) => share(harness, &folder, &harness.user_folder(env), &ide_core::home()).and_then(|()| {
                    match (harness, &self.account.kind, &self.key) {
                        (Harness::Codex, Kind::ApiKey, Some(key)) => keep_codex_key(&folder, key),
                        _ => Ok(()),
                    }
                }),
                None => Ok(()),
            };
        apply(env, &self.account, &self.accounts, self.key.as_deref());
        shared
    }
}

/// Writes `key` as the login of Codex's folder `folder`, as `codex login --with-api-key` does, since its app server
/// signs in from `auth.json` rather than from the environment.
fn keep_codex_key(folder: &Path, key: &str) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let path = folder.join("auth.json");
    let text = json!({"auth_mode": "apikey", "OPENAI_API_KEY": key}).to_string();
    if std::fs::read_to_string(&path).is_ok_and(|kept| kept == text) {
        return Ok(());
    }
    let partial = folder.join("auth.json.partial");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&partial)?;
    std::io::Write::write_all(&mut file, text.as_bytes())?;
    std::fs::rename(&partial, &path)
}

/// The plan's usage windows of the Codex account `env` signs in with, read without opening a thread; blocks until
/// Codex answered, so worker threads only. None where it cannot tell, such as for an API key.
pub fn codex_usage_of(env: Vec<(String, String)>, cwd: &Path) -> Option<Vec<crate::UsageWindow>> {
    let launch = crate::prepare::codex_launch(&env, cwd)?;
    let limits = ide_codex::read_usage(
        ide_process::Supervisor::global(),
        &launch,
        std::time::Duration::from_secs(30),
    )
    .ok()?;
    let windows = limits.into_iter().map(|limit| crate::UsageWindow {
        name: limit.window,
        utilization: limit.utilization.map(|share| share * 100.0),
        resets_at: limit.resets_at.map(iso8601),
    });
    Some(windows.collect())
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

/// `at` as ISO 8601 in UTC, as Claude names when a window resets.
fn iso8601(at: std::time::SystemTime) -> String {
    let seconds = at
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Howard Hinnant's days-to-civil algorithm, for dates from 1970 on.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// What a login account's folder never takes from the user's: the login `claude` keeps there on some systems.
const OWN_ONLY: &[&str] = &[".credentials.json", ".credentials.lock", ".claude.json"];

/// What in a name marks a login of `claude`'s, which an account never shares, should a later version keep one under
/// a new name.
const LOGIN_MARKS: &[&str] = &["credential", "auth", "token", "oauth", "keychain", "login"];

/// Whether the entry `name` of the user's configuration folder of `harness` stays theirs alone.
fn own_only(harness: Harness, name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    OWN_ONLY.contains(&name)
        || harness.own_entries().contains(&name)
        || LOGIN_MARKS.iter().any(|mark| lower.contains(mark))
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

/// Readies `folder`, an account's configuration folder of `harness`, to share everything of `base`, the user's, but
/// the login: a link to each of its entries, and for Claude a copy of its `.claude.json` without the login, whose MCP
/// servers follow the user's each time.
pub fn share(harness: Harness, folder: &Path, base: &Path, home: &Path) -> io::Result<()> {
    std::fs::create_dir_all(folder)?;
    std::fs::create_dir_all(base)?;
    for entry in std::fs::read_dir(base)?.flatten() {
        let name = entry.file_name();
        if own_only(harness, &name.to_string_lossy()) {
            continue;
        }
        let link = folder.join(&name);
        if link.symlink_metadata().is_err() {
            std::os::unix::fs::symlink(entry.path(), &link)?;
        }
    }
    if harness == Harness::Codex {
        return Ok(());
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
            harness: Harness::Claude,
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
        let accounts = list(&kept, "Mine", Harness::Claude);
        assert_eq!(accounts[0], Account::own("Mine", Harness::Claude));
        assert_eq!(accounts[1].id, "a1");
        assert_eq!(
            list(&[], "Mine", Harness::Codex),
            vec![Account::own("Mine", Harness::Codex)]
        );
    }

    #[test]
    fn an_account_with_an_id_that_could_leave_its_folder_is_dropped() {
        let kept = vec![
            json!({"id": "../x", "name": "x", "kind": "login"}),
            json!({"id": "b", "kind": "other"}),
        ];
        assert_eq!(list(&kept, "Mine", Harness::Claude).len(), 1);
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
        apply(
            &mut env,
            &Account::own("Mine", Harness::Claude),
            Path::new("/accounts"),
            None,
        );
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
            assert!(own_only(Harness::Claude, name), "{name}");
        }
        for name in ["settings.json", "skills", "projects", "CLAUDE.md", "plugins"] {
            assert!(!own_only(Harness::Claude, name), "{name}");
        }
        for name in ["auth.json", "auth.json.lock", "app-server-daemon", "ipc"] {
            assert!(own_only(Harness::Codex, name), "{name}");
        }
        for name in ["config.toml", "sessions", "skills", "state_5.sqlite"] {
            assert!(!own_only(Harness::Codex, name), "{name}");
        }
    }

    #[test]
    fn a_codex_account_runs_in_its_folder_with_its_key_and_without_the_shells() {
        let mut env = vec![
            ("OPENAI_API_KEY".to_string(), "shell".to_string()),
            ("CODEX_HOME".to_string(), "/mine".to_string()),
        ];
        let key = Account {
            harness: Harness::Codex,
            ..account("k", Kind::ApiKey)
        };
        apply(&mut env, &key, Path::new("/codex"), Some("sk-2"));
        assert_eq!(value(&env, "CODEX_HOME").as_deref(), Some("/codex/k"));
        assert_eq!(value(&env, "OPENAI_API_KEY").as_deref(), Some("sk-2"));
        assert_eq!(value(&env, "CODEX_API_KEY").as_deref(), Some("sk-2"));
        assert_eq!(key.key_name(), "codex.account.k");
        assert_eq!(key.usage_key(), "codex:k");
    }

    #[test]
    fn a_codex_key_is_kept_as_its_login_and_only_for_the_user() {
        use std::os::unix::fs::PermissionsExt;
        let folder = std::env::temp_dir().join(format!("accounts-codex-key-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        keep_codex_key(&folder, "sk-3").unwrap();
        let kept: Value = serde_json::from_str(&std::fs::read_to_string(folder.join("auth.json")).unwrap()).unwrap();
        assert_eq!(kept["OPENAI_API_KEY"], "sk-3");
        assert_eq!(kept["auth_mode"], "apikey");
        let mode = std::fs::metadata(folder.join("auth.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_reset_time_reads_as_iso_8601() {
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_765_282_245);
        assert_eq!(iso8601(at), "2025-12-09T12:10:45Z");
        assert_eq!(iso8601(std::time::UNIX_EPOCH), "1970-01-01T00:00:00Z");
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
        share(Harness::Claude, &folder, &base, &home).unwrap();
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
        share(Harness::Claude, &folder, &base, &home).unwrap();
        let ours = read_object(&folder.join(".claude.json")).unwrap();
        assert_eq!(ours["oauthAccount"]["email"], "y");
        assert_eq!(ours["mcpServers"], json!({"b": {}}));
        let _ = std::fs::remove_dir_all(&root);
    }
}
