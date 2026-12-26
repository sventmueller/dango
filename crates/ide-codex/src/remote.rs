//! Codex's Remote Control: the phone reaches only Codex's shared app-server, the daemon that
//! `codex app-server daemon` manages, through OpenAI. A session that joins it through `codex app-server proxy`
//! (`Launch::shared`) runs on the Mac and in Codex on the phone at once. Remote Control belongs to that daemon, so it
//! is on or off for every Codex session of the Mac, not for one thread.

use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

pub use ide_agent_core::Pairing;
use ide_agent_core::json::{lenient, read};
use ide_core::explain::Explain;
use ide_process::Supervisor;
use ide_process::tool::Helper;
use serde::Deserialize;
use serde_json::Value;
use splat_i18n::t;

use crate::CodexError;
use crate::error::SessionError;
use crate::protocol::{PairingAnswer, text};

mod daemon_log;

pub(crate) use daemon_log::failure;

/// How long starting the daemon may take; a first start copies the Codex release it runs.
const START_TIMEOUT: Duration = Duration::from_secs(90);

/// How long pairing may take; the daemon waits up to 30 seconds for OpenAI.
const PAIR_TIMEOUT: Duration = Duration::from_secs(45);

/// Where the shared server stands with Remote Control.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum RemoteControl {
    /// The session runs in a server of its own, which no phone reaches, or the shared one has Remote Control off.
    #[default]
    Off,
    /// The shared server connects to OpenAI.
    Connecting,
    /// The phone reaches the shared server, under the name it shows for the Mac.
    Connected(String),
    /// The shared server has no connection to OpenAI, for this reason.
    Failed(Failure),
}

/// Why the shared server has no connection to OpenAI. Its status names no reason; the session reads one from the log
/// the daemon writes into Codex's folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The log names no reason told apart here, or none yet.
    Unknown,
    /// OpenAI turns the shared server away because another app-server of the Mac, such as the ChatGPT app's, holds
    /// its Remote Control.
    Taken,
}

impl Explain for Failure {
    fn explain(&self) -> String {
        match self {
            Failure::Taken => {
                t("Die ChatGPT-App oder ein anderer Codex-Client nutzt Remote Control auf diesem Mac schon")
            }
            Failure::Unknown => t("Codex hat keine Verbindung zu OpenAI"),
        }
        .to_string()
    }
}

impl From<RemoteControl> for ide_agent_core::RemoteControl {
    fn from(remote: RemoteControl) -> ide_agent_core::RemoteControl {
        use ide_agent_core::RemoteControl as Neutral;
        match remote {
            RemoteControl::Off => Neutral::Off,
            RemoteControl::Connecting => Neutral::Connecting,
            RemoteControl::Connected(name) => Neutral::Connected(name),
            RemoteControl::Failed(failure @ Failure::Taken) => Neutral::Taken(failure.explain()),
            RemoteControl::Failed(failure @ Failure::Unknown) => Neutral::Failed(failure.explain()),
        }
    }
}

impl RemoteControl {
    /// The state a `remoteControl/status/changed` notification or a `remoteControl/*` answer names.
    pub(crate) fn read(status: &Value) -> RemoteControl {
        match text(status, "status") {
            Some("connecting") => RemoteControl::Connecting,
            Some("connected") => RemoteControl::Connected(text(status, "serverName").unwrap_or_default().to_string()),
            Some("errored") => RemoteControl::Failed(Failure::Unknown),
            _ => RemoteControl::Off,
        }
    }
}

/// The folder of Codex's own files: `CODEX_HOME` of `env`, else `.codex` in the home folder.
pub fn codex_home(env: &[(String, String)]) -> Option<PathBuf> {
    let var = |name: &str| env.iter().rev().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
    match var("CODEX_HOME").filter(|v| !v.is_empty()) {
        Some(home) => Some(PathBuf::from(home)),
        None => var("HOME")
            .filter(|v| !v.is_empty())
            .map(|home| Path::new(home).join(".codex")),
    }
}

/// Whether the user turned Remote Control on: the daemon's saved choice, which `codex remote-control start` and the
/// Codex app write to `app-server-daemon/settings.json` and the daemon reads at each start.
pub fn wanted(env: &[(String, String)]) -> bool {
    let what = "reading whether Codex's Remote Control is on";
    let Some(home) = codex_home(env) else { return false };
    let path = home.join("app-server-daemon/settings.json");
    let Some(bytes) = ide_core::diag::unless_missing(what, &path, std::fs::read(&path)) else {
        return false;
    };
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(settings) => read::<DaemonSettings>(&settings).remote_control_enabled,
        Err(error) => {
            ide_core::diag::report(what, error);
            false
        }
    }
}

/// Starts the shared server unless it runs, with its saved choice: `codex app-server daemon start`. This waits for
/// the process, so it runs off the main thread.
pub fn ensure_daemon(supervisor: &Supervisor, program: &Path, env: &[(String, String)]) -> Result<(), SessionError> {
    run(
        supervisor,
        program,
        env,
        &["app-server", "daemon", "start"],
        START_TIMEOUT,
    )
    .map(drop)
}

/// Starts the shared server with Remote Control on and keeps that choice, as `codex remote-control start` does; the
/// answer is where Remote Control stands once it connected or gave up waiting. This waits for the process.
pub fn start(supervisor: &Supervisor, program: &Path, env: &[(String, String)]) -> Result<RemoteControl, SessionError> {
    let out = run(
        supervisor,
        program,
        env,
        &["remote-control", "start", "--json"],
        START_TIMEOUT,
    )?;
    Ok(RemoteControl::read(&last_json(&out)?))
}

/// A manual pairing code for the phone, from the running shared server: `codex remote-control pair`. This waits for
/// the process.
pub fn pair(supervisor: &Supervisor, program: &Path, env: &[(String, String)]) -> Result<Pairing, SessionError> {
    let out = run(
        supervisor,
        program,
        env,
        &["remote-control", "pair", "--json"],
        PAIR_TIMEOUT,
    )?;
    read_pairing(&last_json(&out)?)
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DaemonSettings {
    #[serde(default, deserialize_with = "lenient")]
    remote_control_enabled: bool,
}

fn read_pairing(answer: &Value) -> Result<Pairing, SessionError> {
    let answer: PairingAnswer = read(answer);
    let malformed = |what: &str| SessionError::Own(CodexError::Malformed(what.into()));
    let code = (answer.manual_pairing_code)
        .or(answer.pairing_code)
        .ok_or_else(|| malformed("the pairing named no code"))?;
    let expires = (answer.expires_at)
        .and_then(|at| UNIX_EPOCH.checked_add(Duration::from_secs(at)))
        .ok_or_else(|| malformed("the pairing named no end"))?;
    Ok(Pairing { code, expires })
}

/// Runs `program` with `args` through `supervisor`; its standard output when it succeeded, else what it said.
fn run(
    supervisor: &Supervisor,
    program: &Path,
    env: &[(String, String)],
    args: &[&str],
    timeout: Duration,
) -> Result<String, SessionError> {
    if !program.is_file() {
        return Err(SessionError::NotFound(program.to_path_buf()));
    }
    let helper = Helper {
        supervisor,
        env,
        timeout,
        cancel: None,
    };
    let output = helper
        .run(program, args, Path::new("/"), &mut |_| {})
        .map_err(|e| SessionError::NotStarted(ide_agent_core::Cause::new(e)))?;
    if output.succeeded() {
        return Ok(output.stdout);
    }
    let said = [output.stderr.trim(), output.stdout.trim()]
        .into_iter()
        .find(|s| !s.is_empty())
        .map_or_else(|| format!("{:?}", output.ending), str::to_string);
    Err(SessionError::NotStarted(said.into()))
}

/// The last line of `out` that is a JSON object, as the CLI prints its answer after any progress.
fn last_json(out: &str) -> Result<Value, SessionError> {
    // The other lines are progress, which is no JSON.
    out.lines()
        .rev()
        .find_map(|line| serde_json::from_str::<Value>(line.trim()).ok().filter(Value::is_object))
        .ok_or_else(|| SessionError::Own(CodexError::Malformed("the CLI returned no JSON answer".into())))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_saved_choice_is_read_from_codex_home_or_the_home_folder() {
        let dir = std::env::temp_dir().join(format!("ide-codex-remote-{}", std::process::id()));
        let home = dir.join("codex");
        std::fs::create_dir_all(home.join("app-server-daemon")).unwrap();
        let env = vec![("CODEX_HOME".to_string(), home.to_string_lossy().into_owned())];
        assert!(!wanted(&env), "no settings, no Remote Control");
        std::fs::write(
            home.join("app-server-daemon/settings.json"),
            r#"{"remoteControlEnabled": true}"#,
        )
        .unwrap();
        assert!(wanted(&env));
        std::fs::write(
            home.join("app-server-daemon/settings.json"),
            r#"{"remoteControlEnabled": false}"#,
        )
        .unwrap();
        assert!(!wanted(&env));
        for odd in [r#"{"remoteControlEnabled": "true"}"#, "[true]", "not json"] {
            std::fs::write(home.join("app-server-daemon/settings.json"), odd).unwrap();
            assert!(!wanted(&env), "{odd}");
        }
        let env = vec![("HOME".to_string(), "/Users/me".to_string())];
        assert_eq!(codex_home(&env), Some(PathBuf::from("/Users/me/.codex")));
        assert_eq!(codex_home(&[]), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_remote_control_another_app_holds_names_that_app() {
        use ide_agent_core::RemoteControl as Neutral;
        let taken = Neutral::from(RemoteControl::Failed(Failure::Taken));
        assert!(
            matches!(&taken, Neutral::Taken(why) if why.contains("ChatGPT-App")),
            "{taken:?}"
        );
        assert_eq!(
            Neutral::from(RemoteControl::Failed(Failure::Unknown)),
            Neutral::Failed("Codex hat keine Verbindung zu OpenAI".into())
        );
        assert_eq!(Neutral::from(RemoteControl::default()), Neutral::Off);
    }

    #[test]
    fn the_answers_of_the_cli_and_the_server_read() {
        let started = "Starting app-server daemon with remote control enabled...\n\
            {\"mode\":\"daemon\",\"status\":\"connected\",\"serverName\":\"studio\",\"environmentId\":\"env_1\",\
            \"timedOut\":false}\n";
        assert_eq!(
            RemoteControl::read(&last_json(started).unwrap()),
            RemoteControl::Connected("studio".into())
        );
        assert_eq!(
            RemoteControl::read(&json!({"status": "errored", "serverName": "studio"})),
            RemoteControl::Failed(Failure::Unknown)
        );
        assert_eq!(RemoteControl::read(&json!({"status": "disabled"})), RemoteControl::Off);
        assert_eq!(
            RemoteControl::read(&json!({"status": "connecting"})),
            RemoteControl::Connecting
        );
        assert!(last_json("Pairing code: 1234").is_err());
        let pairing = read_pairing(&json!({"pairingCode": "long", "manualPairingCode": "ABCD-1234",
                                           "environmentId": "env_1", "expiresAt": 2_000_000_000}))
        .unwrap();
        assert_eq!(pairing.code, "ABCD-1234");
        assert_eq!(pairing.expires, UNIX_EPOCH + Duration::from_secs(2_000_000_000));
        assert!(read_pairing(&json!({"environmentId": "env_1"})).is_err());
        assert!(
            read_pairing(&json!({"pairingCode": "long"})).is_err(),
            "a code without an end would show as expired"
        );
    }
}
