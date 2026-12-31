//! The normal sign-ins of the agents on this server, which the central agent works with as the user's threads do
//! (docs/phase-43.md, E666). They stay where the agent keeps them, as renewing a copy would sign the threads out.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_process::Supervisor;
use ide_process::sandbox::Hull;
use ide_process::tool::{Helper, which};
use ide_session::accounts::{Harness, Kind, state_file};
use serde_json::Value;
use splat_i18n::{t, tf};

use super::agents::{Agent, NotDone};
use crate::hub::Hub;
use crate::models::SUBSCRIPTION;
use crate::tool_proofs::random;

/// The variables of the login shell.
pub(crate) type Variables = Vec<(String, String)>;

/// How long an agent may take to say whether it is signed in, or to forget a talk.
const ASKED: Duration = Duration::from_secs(20);
/// How long its answer counts, as the settings ask several times in a row.
const COUNTS: Duration = if cfg!(test) {
    Duration::ZERO
} else {
    Duration::from_secs(10)
};
/// The folder beside the connectors with a file for each talk that is still to leave OpenCode's database.
const TALKS: &str = "limited-talks";

/// The hosts `agent` speaks to: its model, and where the sign-in is renewed.
pub(super) fn hosts(agent: Agent) -> &'static [&'static str] {
    match agent {
        Agent::Claude => &["api.anthropic.com", "platform.claude.com", "claude.ai"],
        Agent::Codex | Agent::OpenCode => &["chatgpt.com", "auth.openai.com", "api.openai.com"],
    }
}

/// The command with which the user signs `agent` in.
fn command(agent: Agent) -> &'static str {
    match agent {
        Agent::Claude => "claude auth login",
        Agent::Codex => "codex login",
        Agent::OpenCode => "opencode auth login",
    }
}

fn var<'a>(env: &'a [(String, String)], name: &str) -> Option<&'a str> {
    ide_process::tool::var(env, name).filter(|value| !value.is_empty())
}

/// What a thread of `agent` that starts now runs with: the login shell's variables and the account the user chose.
pub(crate) fn environment(hub: &Hub, agent: Agent) -> Variables {
    let mut env = hub.agents().login_environment().to_vec();
    let harness = match agent {
        Agent::Claude => Harness::Claude,
        Agent::Codex => Harness::Codex,
        Agent::OpenCode => return env,
    };
    // The key of an account with one lies with the app.
    let chosen = account(hub, harness).filter(|chosen| chosen.account.kind == Kind::Login);
    if let Some(Err(error)) = chosen.map(|chosen| chosen.prepare(&mut env)) {
        ide_core::diag::report("sharing the settings with an account", error);
    }
    env
}

/// The account the user chose, which on a Mac the app keeps.
fn account(hub: &Hub, harness: Harness) -> Option<ide_session::accounts::Chosen> {
    if hub.accounts().are_kept() || cfg!(test) {
        return hub.accounts().chosen(harness);
    }
    let settings = ide_core::settings::Settings::load_user();
    ide_accounts::chosen(&settings, &ide_secrets::NotReady, harness)
}

/// Whether an agent is signed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Status {
    SignedIn {
        /// With a subscription rather than a key that is paid by use.
        plan: bool,
    },
    Out,
    /// Its database belongs to a version that was not measured.
    Unfit(String),
}

impl Status {
    /// What the user has to do before `agent` can answer; none where it can.
    pub(crate) fn hint(&self, agent: Agent) -> Option<String> {
        match self {
            Status::SignedIn { .. } => None,
            Status::Out => Some(tf(
                "{} ist auf diesem Server nicht angemeldet. Melde dich dort im Terminal mit „{}“ an, wie für deine Threads.",
                &[agent.name(), command(agent)],
            )),
            Status::Unfit(found) => {
                let found = found.clone();
                Some(NotDone::Version { agent, found }.to_string())
            }
        }
    }
}

/// Whether `agent` is signed in on the server of `hub`. Only a yes counts for a while, as the user may sign in any
/// moment and then expects to see it.
pub(crate) fn status(hub: &Hub, agent: Agent) -> Status {
    let seen = &hub.connectors().signed_in;
    if let Some(plan) = seen.plan(agent.command(), COUNTS) {
        return Status::SignedIn { plan };
    }
    let status = ask(agent, hub.connectors().agents.kept(agent), &environment(hub, agent));
    if let Status::SignedIn { plan } = status {
        seen.note(agent.command(), plan);
    }
    status
}

/// Asks `agent` itself, as each keeps its sign-in in another way: its program `kept` here, or the user's own.
fn ask(agent: Agent, kept: Option<PathBuf>, env: &[(String, String)]) -> Status {
    // The program would send a key of the shell to its vendor, though it belongs to another service.
    if agent == Agent::Claude && var(env, "ANTHROPIC_BASE_URL").is_some() {
        return Status::Out;
    }
    let installed = which(agent.command(), var(env, "PATH"));
    if agent == Agent::OpenCode
        && let Some(installed) = &installed
        && let Some(said) = said(installed, &["--version"], env)
        && let Err(NotDone::Version { found, .. }) = agent.measured(&said)
    {
        return Status::Unfit(found);
    }
    let Some(program) = kept.or(installed) else {
        return Status::Out;
    };
    let args: &[&str] = match agent {
        Agent::Claude => &["auth", "status"],
        Agent::Codex => &["login", "status"],
        // Else it asks a server of the user's, which may have another database.
        Agent::OpenCode => &["auth", "list", "--standalone", "--format", "json"],
    };
    said(&program, args, env).map_or(Status::Out, |said| status_of(agent, &said))
}

/// What `program` says to `args`; none where it fails, as it does without a sign-in.
fn said(program: &Path, args: &[&str], env: &[(String, String)]) -> Option<String> {
    let output = helper(env).run(program, args, &std::env::temp_dir(), &mut |_| {});
    let output = output.inspect_err(|error| ide_core::diag::report("asking an agent for its sign-in", error));
    let output = output.ok().filter(ide_process::tool::Output::succeeded)?;
    Some(output.stdout + &output.stderr)
}

fn helper(env: &[(String, String)]) -> Helper<'_> {
    Helper {
        supervisor: Supervisor::global(),
        env,
        timeout: ASKED,
        cancel: None,
    }
}

fn status_of(agent: Agent, said: &str) -> Status {
    let json = || {
        let start = said.find(['{', '['])?;
        let mut values = serde_json::Deserializer::from_str(&said[start..]).into_iter::<Value>();
        let told = values.next()?;
        told.inspect_err(|error| ide_core::diag::report("reading an agent's sign-in", error))
            .ok()
    };
    let plan = match agent {
        Agent::Claude => json()
            .filter(|told| told["loggedIn"] == true)
            .map(|told| told.get("authMethod").is_some_and(|method| method == "claude.ai")),
        Agent::Codex => said.contains("Logged in").then(|| said.contains("ChatGPT")),
        Agent::OpenCode => json().and_then(|told| {
            let openai = told.as_array()?.iter().find(|one| one["id"] == "openai")?;
            let kept = openai["connections"].as_array()?.iter();
            let mut kept = kept.filter(|one| one["type"] == "credential").peekable();
            kept.peek()?;
            Some(kept.any(|one| one["method"] == "oauth"))
        }),
    };
    plan.map_or(Status::Out, |plan| Status::SignedIn { plan })
}

/// The models `agent` has with its sign-in, by id and name: first the one its vendor picks.
pub(crate) fn models(agent: Agent, env: &[(String, String)]) -> Vec<(String, String)> {
    let named: Vec<String> = match agent {
        Agent::Claude => ["opus", "sonnet", "haiku"].map(str::to_owned).into(),
        Agent::Codex => codex_models(&Harness::Codex.user_folder(env)),
        Agent::OpenCode => Vec::new(),
    };
    let id = |model: &str| format!("{SUBSCRIPTION}{}/{model}", agent.command());
    let first = (id(""), String::new());
    std::iter::once(first)
        .chain(named.into_iter().map(|model| (id(&model), model)))
        .collect()
}

/// What the plan offers, as Codex wrote it down when it last asked.
fn codex_models(folder: &Path) -> Vec<String> {
    let read = ide_core::atomic_write::read_json::<Value>(&folder.join("models_cache.json"));
    let cache = read.unwrap_or_else(|error| {
        ide_core::diag::report("reading the models of a subscription", error);
        None
    });
    let models = cache.as_ref().and_then(|cache| cache["models"].as_array());
    let shown = models
        .into_iter()
        .flatten()
        .filter(|model| model["visibility"] == "list");
    shown
        .filter_map(|model| model["slug"].as_str().map(str::to_owned))
        .collect()
}

/// The sign-in one session works with.
#[derive(Debug, Clone)]
pub(crate) struct Login {
    agent: Agent,
    model: Option<String>,
    env: Variables,
    /// Where talks are noted that are still to leave a database of the user's.
    talks: PathBuf,
}

impl Login {
    /// That of `agent` for the model `id` in `env`; none where `id` is a model of the server or another agent's.
    pub(crate) fn of(agent: Agent, id: &str, env: Variables, connectors: &Path) -> Option<Login> {
        let model = id
            .strip_prefix(SUBSCRIPTION)?
            .strip_prefix(agent.command())?
            .strip_prefix('/')?;
        let is_plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.".contains(&b);
        let is_model = model.bytes().all(is_plain) && !model.starts_with('-');
        is_model.then(|| Login {
            agent,
            model: Some(model.to_owned()).filter(|model| !model.is_empty()),
            env,
            talks: connectors.with_file_name(TALKS),
        })
    }

    /// What the user has to do before `program` can answer with it, asked now; none where it can.
    pub(crate) fn missing(&self, program: PathBuf) -> Option<String> {
        ask(self.agent, Some(program), &self.env).hint(self.agent)
    }

    pub(super) fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }

    /// The variables that lead the agent to its sign-in; `home` is the session's own folder.
    pub(super) fn variables(&self, home: &Path) -> io::Result<Vec<(&'static str, String)>> {
        let text = |path: PathBuf| {
            let text = path.into_os_string().into_string();
            text.map_err(|_| io::Error::other("a folder has no readable name"))
        };
        let given = |names: &[&'static str]| -> Vec<(&'static str, String)> {
            let given = names
                .iter()
                .filter_map(|name| Some((*name, var(&self.env, name)?.to_owned())));
            given.collect()
        };
        Ok(match self.agent {
            Agent::Claude => {
                let mut env = given(&[
                    "ANTHROPIC_API_KEY",
                    "ANTHROPIC_AUTH_TOKEN",
                    "CLAUDE_CODE_OAUTH_TOKEN",
                    // The name of its entry in the keychain.
                    "USER",
                ]);
                let folder = Harness::Claude.user_folder(&self.env);
                let own = ide_core::home();
                // Naming the usual folder would have it look for another entry in the keychain.
                if folder == own.join(".claude") {
                    env.push(("HOME", text(own)?));
                } else {
                    env.push(("CLAUDE_CONFIG_DIR", text(folder)?));
                }
                env
            }
            Agent::Codex => {
                let mut env = given(&["CODEX_API_KEY"]);
                env.push(("CODEX_HOME", text(Harness::Codex.user_folder(&self.env))?));
                // Its threads and logs are of no use here, and those of the user stay shut.
                env.push(("CODEX_SQLITE_HOME", text(home.to_path_buf())?));
                env
            }
            Agent::OpenCode => vec![("OPENCODE_DB", text(self.database())?)],
        })
    }

    /// The database of the user's OpenCode, which holds its sign-in beside their threads.
    fn database(&self) -> PathBuf {
        let data =
            || var(&self.env, "XDG_DATA_HOME").map_or_else(|| ide_core::home().join(".local/share"), PathBuf::from);
        let folder = data().join("opencode");
        folder.join(var(&self.env, "OPENCODE_DB").unwrap_or("opencode.db"))
    }

    /// `hull` with what the agent needs of its folder to work with its sign-in and to renew it, and nothing of the
    /// user's threads and settings.
    pub(super) fn opened(&self, hull: Hull) -> Hull {
        match self.agent {
            Agent::Claude => {
                let folder = Harness::Claude.user_folder(&self.env);
                let state = state_file(&folder, &ide_core::home());
                let names = [".credentials.json", ".oauth_refresh.lock", ".storage-write.lock"];
                let hull = opened(hull, &folder, &names).keychain();
                if state.is_file() { hull.reads(&[state]) } else { hull }
            }
            Agent::Codex => {
                let folder = Harness::Codex.user_folder(&self.env);
                let names = ["auth.", "installation_id"];
                let hull = opened(hull, &folder, &names);
                let read = ["models_cache.json", "rules"].map(|name| folder.join(name));
                let read: Vec<PathBuf> = read.into_iter().filter(|path| path.exists()).collect();
                let hull = hull.reads(&read);
                if self.codex_store().is_some() {
                    hull.keychain()
                } else {
                    hull
                }
            }
            Agent::OpenCode => {
                let database = self.database();
                let name = database.file_name().map(|name| name.to_string_lossy().into_owned());
                match (database.parent(), name) {
                    (Some(folder), Some(name)) => opened(hull, folder, &[&name]),
                    _ => hull,
                }
            }
        }
    }

    /// Where the user has Codex keep its sign-in, where that is not its usual file: the session leaves their
    /// configuration out.
    pub(super) fn codex_store(&self) -> Option<&'static str> {
        let file = Harness::Codex.user_folder(&self.env).join("config.toml");
        let text = match std::fs::read_to_string(file) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
            Err(error) => {
                ide_core::diag::report("reading where Codex keeps its sign-in", error);
                return None;
            }
        };
        let lines = text.lines().take_while(|line| !line.trim_start().starts_with('['));
        let mut values = lines.filter_map(|line| {
            let (name, value) = line.split_once('=')?;
            (name.trim() == "cli_auth_credentials_store").then(|| value.trim().to_owned())
        });
        let value = values.next()?;
        ["keyring", "auto"]
            .into_iter()
            .find(|store| value.starts_with(&format!("\"{store}\"")) || value.starts_with(&format!("'{store}'")))
    }

    /// A talk in the database the agent shares with the user's threads, gone once this is dropped; none where the agent
    /// writes down nothing.
    pub(super) fn talk(&self, program: &Path) -> io::Result<Option<Talk>> {
        if self.agent != Agent::OpenCode {
            return Ok(None);
        }
        let id = format!("ses_{}", random()?);
        std::fs::create_dir_all(&self.talks)?;
        let note = self.talks.join(format!("{}-{id}", std::process::id()));
        ide_core::atomic_write::write_private(&note, b"")?;
        Ok(Some(Talk {
            id,
            note,
            program: program.to_path_buf(),
            env: self.env.clone(),
        }))
    }
}

/// `hull` with those entries of `folder` open that begin with one of `names`, where there is such a folder.
fn opened(hull: Hull, folder: &Path, names: &[&str]) -> Hull {
    if folder.is_dir() {
        hull.part(folder, names)
    } else {
        hull
    }
}

/// One talk of OpenCode.
#[derive(Debug)]
pub(super) struct Talk {
    pub(super) id: String,
    note: PathBuf,
    program: PathBuf,
    env: Variables,
}

impl Drop for Talk {
    fn drop(&mut self) {
        forget(&self.program, &self.env, &self.id, &self.note);
    }
}

/// Removes the talk `id` from OpenCode's database, and then its note; one that stays noted goes with the next start.
fn forget(program: &Path, env: &[(String, String)], id: &str, note: &Path) {
    let args = ["session", "delete", "--standalone", id];
    let output = helper(env).run(program, &args, &std::env::temp_dir(), &mut |_| {});
    let gone = output.map_err(io::Error::from).and_then(|output| {
        let said = output.stdout.clone() + &output.stderr;
        if output.succeeded() || said.to_lowercase().contains("not found") {
            std::fs::remove_file(note)
        } else {
            Err(io::Error::other(said))
        }
    });
    if let Err(error) = gone {
        ide_core::diag::report("removing a talk of the central agent from OpenCode's database", error);
    }
}

/// Clears what a server left that ended early: talks in OpenCode's database, and the sign-ins of their own the agents
/// had here before they used the normal ones.
pub(crate) fn sweep(hub: &Hub, connectors: &Path) {
    let before = connectors.with_file_name("limited-logins");
    if before.is_dir()
        && let Err(error) = std::fs::remove_dir_all(&before)
    {
        ide_core::diag::report("removing the sign-ins no agent uses any more", error);
    }
    let notes = ide_core::atomic_write::entries(&connectors.with_file_name(TALKS)).unwrap_or_else(|error| {
        ide_core::diag::report("reading the talks a server left", error);
        Vec::new()
    });
    for note in notes {
        let name = note.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let Some((server, id)) = name.split_once('-') else {
            continue;
        };
        let runs = server.parse().is_ok_and(ide_core::system::exists);
        if runs || !id.starts_with("ses_") {
            continue;
        }
        if let Some(program) = hub.connectors().agents.kept(Agent::OpenCode) {
            forget(&program, &environment(hub, Agent::OpenCode), id, &note);
        }
    }
}

/// Why the central agent signs nobody in, for an app that still offers it.
pub(crate) fn moved(agent: Agent) -> String {
    let hint = Status::Out.hint(agent).unwrap_or_default();
    format!("{} {hint}", t("Die Zentrale nutzt die normale Anmeldung des Agenten."))
}

#[cfg(test)]
mod tests;
