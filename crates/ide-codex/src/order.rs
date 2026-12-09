//! The bounds of a work order's Codex session (docs/phase-13.md, E173, E191, E193), which only Dango's work orders
//! use (feature `orders`, phase 15 G5): a server of its own, never the shared one, no approvals, writes only in the
//! project folder and the write roots, no network, and the user's MCP servers each switched off by name.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use ide_process::{Kind, Supervisor};
use serde_json::{Value, json};

use crate::launch::{ApprovalPolicy, SandboxMode, toml_string};
use crate::session::SessionError;

/// How long `codex mcp list` may take.
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// The most of the output kept, far more than `codex mcp list --json` prints; the rest is read and dropped.
const OUTPUT_LIMIT: u64 = 4 << 20;

/// The first `limit` bytes of `stream` as text, empty when they are not UTF-8; the rest is read to its end, so the
/// writer never blocks on a full pipe.
fn read_capped(stream: &mut impl Read, limit: u64) -> String {
    let mut bytes = Vec::new();
    let _ = stream.by_ref().take(limit).read_to_end(&mut bytes);
    let _ = std::io::copy(stream, &mut std::io::sink());
    String::from_utf8(bytes).unwrap_or_default()
}

/// The features of Codex 0.167 (`codex features list`) that bring tools with sign-ins of their own or reach past the
/// sandbox's network block, or subagents that show only as tool cards (E189, E191); off in an order session.
const ORDER_FEATURES_OFF: [&str; 9] = [
    "apps",
    "plugins",
    "remote_plugin",
    "browser_use",
    "browser_use_external",
    "computer_use",
    "in_app_browser",
    "image_generation",
    "multi_agent",
];

/// The bounds of a work order's session (docs/phase-13.md, E173, E193): a server of its own, never the shared one;
/// no approvals, so what the sandbox refuses fails; writes only in the project folder and the write roots; no
/// network; web search, apps, plugins, MCP servers and subagents off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confinement {
    /// Whether commands and edits may write: in the project folder and `write_roots` (`workspace-write`); a reader
    /// gets `read-only`.
    pub writes: bool,
    /// Folders writable besides the project folder, such as the build folder.
    pub write_roots: Vec<PathBuf>,
    /// The project's `AGENTS.md` as frozen from the user's working copy (E172), given as the thread's developer
    /// instructions; the worktree's own copies are not read.
    pub instructions: Option<String>,
    /// Folders marked untrusted for this server, so no `.codex/` configuration or hooks load from them: the worktree,
    /// and the working copy whose trust a linked worktree would share (C57).
    pub untrusted: Vec<PathBuf>,
    /// The MCP servers of the user's configuration, each switched off by name: an empty `mcp_servers` table leaves
    /// them running, since Codex merges overrides into its configuration.
    pub mcp_servers: Vec<String>,
}

impl Confinement {
    /// The `sandboxPolicy` every `turn/start` of the session carries, which unlike `thread/start` names write roots
    /// and the network.
    pub fn sandbox_policy(&self) -> Value {
        if self.writes {
            let roots: Vec<String> = self
                .write_roots
                .iter()
                .map(|root| root.to_string_lossy().into_owned())
                .collect();
            json!({
                "type": "workspaceWrite",
                "writableRoots": roots,
                "networkAccess": false,
                "excludeTmpdirEnvVar": true,
                "excludeSlashTmp": true
            })
        } else {
            json!({"type": "readOnly", "networkAccess": false})
        }
    }

    /// Puts the bounds into the parameters of `thread/start` or `thread/resume`, over the launch's own approval
    /// policy and sandbox.
    pub(crate) fn bound_open(&self, params: &mut Value) {
        let mode = if self.writes {
            SandboxMode::WorkspaceWrite
        } else {
            SandboxMode::ReadOnly
        };
        params["approvalPolicy"] = json!(ApprovalPolicy::Never.wire());
        params["sandbox"] = json!(mode.wire());
        if let Some(instructions) = &self.instructions {
            params["developerInstructions"] = json!(instructions);
        }
    }

    /// The `-c` overrides: the features off, web search off, no MCP server, no `AGENTS.md` read from the project, and
    /// the untrusted folders with the project folder `cwd`, each a key of an inline table since a dotted `-c` path is
    /// split at every dot; they take the place of the launch's trust override.
    pub(crate) fn overrides(&self, cwd: &Path) -> Vec<(String, String)> {
        let mut overrides: Vec<(String, String)> = ORDER_FEATURES_OFF
            .iter()
            .map(|feature| (format!("features.{feature}"), "false".to_string()))
            .collect();
        overrides.push(("web_search".into(), "\"disabled\"".into()));
        overrides.push(("mcp_servers".into(), "{}".into()));
        for name in &self.mcp_servers {
            overrides.push((format!("mcp_servers.{name}.enabled"), "false".into()));
        }
        overrides.push(("project_doc_max_bytes".into(), "0".into()));
        let mut untrusted: Vec<&Path> = self.untrusted.iter().map(PathBuf::as_path).collect();
        if !untrusted.contains(&cwd) {
            untrusted.push(cwd);
        }
        let projects: Vec<String> = untrusted
            .iter()
            .map(|folder| {
                format!(
                    "{} = {{ trust_level = \"untrusted\" }}",
                    toml_string(&folder.to_string_lossy())
                )
            })
            .collect();
        overrides.push(("projects".into(), format!("{{ {} }}", projects.join(", "))));
        overrides
    }

    /// Puts the bounds into the parameters of a `turn/start`, over any mode the session switched to.
    pub(crate) fn bound_turn(&self, params: &mut Value) {
        params["approvalPolicy"] = json!(ApprovalPolicy::Never.wire());
        params["sandboxPolicy"] = self.sandbox_policy();
    }
}

/// The names of every MCP server Codex's configuration starts, from `codex mcp list --json`, so an order can switch
/// each off by name (E191); this waits for the process, so it runs off the main thread.
pub fn mcp_servers(
    supervisor: &Supervisor,
    program: &Path,
    env: &[(String, String)],
) -> Result<Vec<String>, SessionError> {
    let output = run(supervisor, program, env, &["mcp", "list", "--json"], "codex mcp list")?;
    let listed: serde_json::Value =
        serde_json::from_str(&output).map_err(|e| SessionError::Start(format!("codex mcp list: {e}")))?;
    let servers = listed
        .as_array()
        .ok_or_else(|| SessionError::Start("codex mcp list: no list".into()))?;
    // Only servers of the configuration file take `enabled = false`; for one a plugin brings, Codex then refuses its
    // whole configuration ("invalid transport"). Plugins are off in an order anyway.
    let configured = configured_servers(env);
    Ok(servers
        .iter()
        .filter_map(|server| server["name"].as_str())
        .filter(|name| configured.iter().any(|c| c == name))
        .map(str::to_string)
        .collect())
}

/// The names of the MCP servers Codex's configuration file under `CODEX_HOME` or `~/.codex` defines.
fn configured_servers(env: &[(String, String)]) -> Vec<String> {
    let var = |name: &str| env.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
    let home = var("CODEX_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| var("HOME").map(|home| Path::new(&home).join(".codex")));
    let Some(text) = home.and_then(|home| std::fs::read_to_string(home.join("config.toml")).ok()) else {
        return Vec::new();
    };
    server_names(&text)
}

/// The servers a `config.toml` defines in its `mcp_servers` table, however TOML spells that: `[mcp_servers.<name>]`
/// headers with or without quotes, spaces and comments, keys of an `[mcp_servers]` table, or dotted keys.
fn server_names(text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut table: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = without_comment(line).trim();
        let path = if let Some(header) = line.strip_prefix('[') {
            table = key_path(header.trim_start_matches('[').split(']').next().unwrap_or_default());
            table.clone()
        } else if let Some((key, _)) = line.split_once('=') {
            table.iter().cloned().chain(key_path(key)).collect()
        } else {
            continue;
        };
        // A name with other characters would not survive the dotted `-c` path that switches it off.
        if let [first, name, ..] = path.as_slice()
            && first == "mcp_servers"
            && !name.is_empty()
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            && !names.contains(name)
        {
            names.push(name.clone());
        }
    }
    names
}

/// `line` up to a `#` outside quotes.
fn without_comment(line: &str) -> &str {
    let mut quote = None;
    for (at, c) in line.char_indices() {
        match (quote, c) {
            (None, '#') => return &line[..at],
            (None, '"' | '\'') => quote = Some(c),
            (Some(open), c) if c == open => quote = None,
            _ => {}
        }
    }
    line
}

/// The parts of a dotted TOML key, without their quotes.
fn key_path(key: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut part = String::new();
    let mut quote = None;
    for c in key.chars() {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (Some(_), c) => part.push(c),
            (None, '"' | '\'') => quote = Some(c),
            (None, '.') => parts.push(std::mem::take(&mut part).trim().to_string()),
            (None, c) => part.push(c),
        }
    }
    parts.push(part.trim().to_string());
    parts
}

/// The standard output of `program args` with the environment `env`, ended after the probe's time limit.
fn run(
    supervisor: &Supervisor,
    program: &Path,
    env: &[(String, String)],
    args: &[&str],
    label: &str,
) -> Result<String, SessionError> {
    if !program.is_file() {
        return Err(SessionError::NotFound(program.to_path_buf()));
    }
    let mut command = Command::new(program);
    command
        .args(args)
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let spawned = supervisor
        .spawn(command, Kind::Agent, label)
        .map_err(|e| SessionError::Start(e.to_string()))?;
    let Some(mut stdout) = spawned.stdout else {
        supervisor.stop(spawned.id, Duration::ZERO);
        return Err(SessionError::Start("the pipes are missing".into()));
    };
    let output = std::thread::scope(|scope| {
        let reader = scope.spawn(move || read_capped(&mut stdout, OUTPUT_LIMIT));
        if supervisor.wait(spawned.id, PROBE_TIMEOUT).is_none() {
            supervisor.stop(spawned.id, Duration::ZERO);
        }
        reader.join().unwrap_or_default()
    });
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launch::Launch;

    #[test]
    fn a_probe_keeps_only_the_start_of_its_output() {
        let mut long = std::io::Cursor::new(format!("codex-cli 0.167.0\n{}", "x".repeat(100)).into_bytes());
        assert_eq!(read_capped(&mut long, 18), "codex-cli 0.167.0\n");
        assert_eq!(long.position(), 118, "the rest is drained");
        assert_eq!(read_capped(&mut std::io::Cursor::new(vec![0xff, b'1']), 16), "");
    }

    #[test]
    fn an_order_session_has_a_server_of_its_own_with_no_approvals_tools_or_network() {
        let mut launch = Launch::new("/bin/codex", vec![("PATH".into(), "/bin".into())], "/work");
        launch.shared = true;
        launch.approval = Some(ApprovalPolicy::OnRequest);
        launch.sandbox = Some(SandboxMode::DangerFullAccess);
        launch.confinement = Some(Confinement {
            writes: true,
            write_roots: vec!["/builds/o1".into()],
            instructions: None,
            untrusted: Vec::new(),
            mcp_servers: Vec::new(),
        });
        assert!(!launch.joins_shared());
        let args = launch.args();
        assert_eq!(args[0], "app-server");
        assert!(!args.contains(&"proxy".to_string()));
        for wanted in [
            "features.apps=false",
            "features.plugins=false",
            "features.multi_agent=false",
            "features.browser_use=false",
            "web_search=\"disabled\"",
            "mcp_servers={}",
        ] {
            assert!(args.iter().any(|a| a == wanted), "{wanted} is missing from {args:?}");
        }
        let params = launch.open_params(crate::TESTED);
        assert_eq!(params["approvalPolicy"], "never");
        assert_eq!(params["sandbox"], "workspace-write");
        let mut turn = json!({"threadId": "thr_1"});
        launch.confinement.as_ref().unwrap().bound_turn(&mut turn);
        assert_eq!(
            turn,
            json!({"threadId": "thr_1", "approvalPolicy": "never", "sandboxPolicy": {"type": "workspaceWrite",
                   "writableRoots": ["/builds/o1"], "networkAccess": false, "excludeTmpdirEnvVar": true,
                   "excludeSlashTmp": true}})
        );
    }

    #[test]
    fn a_reader_of_an_order_reads_only() {
        let mut launch = Launch::new("/bin/codex", Vec::new(), "/work");
        let reader = Confinement {
            writes: false,
            write_roots: vec!["/builds/o1".into()],
            instructions: None,
            untrusted: Vec::new(),
            mcp_servers: Vec::new(),
        };
        assert_eq!(
            reader.sandbox_policy(),
            json!({"type": "readOnly", "networkAccess": false})
        );
        launch.confinement = Some(reader);
        assert_eq!(launch.open_params(crate::TESTED)["sandbox"], "read-only");
    }

    #[test]
    fn an_order_reads_its_frozen_agents_md_and_no_project_configuration() {
        let mut launch = Launch::new("/bin/codex", Vec::new(), "/data/worktrees/o1");
        launch.confinement = Some(Confinement {
            writes: true,
            write_roots: Vec::new(),
            instructions: Some("Run make check.".into()),
            untrusted: vec!["/data/worktrees/o1".into(), "/work/sh\"op.v2".into()],
            mcp_servers: Vec::new(),
        });
        let args = launch.args();
        assert!(args.iter().any(|a| a == "project_doc_max_bytes=0"), "{args:?}");
        let projects = args
            .iter()
            .find(|a| a.starts_with("projects="))
            .expect("the untrusted folders");
        assert_eq!(
            projects,
            r#"projects={ "/data/worktrees/o1" = { trust_level = "untrusted" }, "/work/sh\"op.v2" = { trust_level = "untrusted" } }"#
        );
        assert_eq!(
            launch.open_params(crate::TESTED)["developerInstructions"],
            "Run make check."
        );
        launch.confinement = None;
        assert!(launch.open_params(crate::TESTED).get("developerInstructions").is_none());
        assert!(!launch.args().iter().any(|a| a.starts_with("project_doc")));
    }

    #[test]
    fn every_spelling_of_a_server_in_config_toml_is_found() {
        let text = r#"model = "gpt-5.5"
mcp_servers.inline.command = "a"

[mcp_servers.plain]
command = "npx"
args = [
  "--port=1",
]

[mcp_servers."quoted"] # the docs server
url = "https://example.test/#top"

[ mcp_servers.spaced ]
command = "b"

[mcp_servers.plain.env]
TOKEN = "x"

[mcp_servers]
keyed = { command = "c" }
dotted.command = "d"

[mcp_servers."dot.ted"]
command = "e"

[profiles.work]
model = "o3"
"#;
        assert_eq!(
            server_names(text),
            ["inline", "plain", "quoted", "spaced", "keyed", "dotted"]
        );
    }
}
