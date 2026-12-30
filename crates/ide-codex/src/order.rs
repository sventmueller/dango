//! The bounds of a work order's Codex session (docs/phase-13.md, E173, E191, E193), which only Dango's work orders
//! use (feature `orders`, phase 15 G5): a server of its own, never the shared one, no approvals, writes only in the
//! project folder and the write roots, no network, and the user's MCP servers each switched off by name.

use std::path::{Path, PathBuf};

use ide_process::Supervisor;
use serde_json::{Value, json};

use crate::error::SessionError;
use crate::policy::{ApprovalPolicy, SandboxMode, toml_string};

/// The most of the output kept, far more than `codex mcp list --json` prints; the rest is read and dropped.
const OUTPUT_LIMIT: u64 = 4 << 20;

/// The features of Codex 0.167 (`codex features list`) that bring tools with sign-ins of their own or reach past the
/// sandbox's network block, or subagents that show only as tool cards; off in an order session.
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

/// The permission profile of an order that keeps folders from being read, which no sandbox mode can.
const PROFILE: &str = "confined-order";

/// The bounds of a work order's session: a server of its own, never the shared one; no approvals, so what the sandbox
/// refuses fails; writes only in the project folder and the write roots; no network; web search, apps, plugins, MCP
/// servers and subagents off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confinement {
    /// Whether commands and edits may write: in the project folder and `write_roots` (`workspace-write`); a reader
    /// gets `read-only`.
    pub writes: bool,
    /// Folders writable besides the project folder, such as the build folder.
    pub write_roots: Vec<PathBuf>,
    /// The project's `AGENTS.md` as frozen from the user's working copy, given as the thread's developer instructions;
    /// the worktree's own copies are not read.
    pub instructions: Option<String>,
    /// Folders marked untrusted for this server, so no `.codex/` configuration or hooks load from them: the worktree,
    /// and the working copy whose trust a linked worktree would share.
    pub untrusted: Vec<PathBuf>,
    /// The MCP servers of the user's configuration, each switched off by name: an empty `mcp_servers` table leaves
    /// them running, since Codex merges overrides into its configuration.
    pub mcp_servers: Vec<String>,
    /// Folders its commands do not read either, which is more than a sandbox mode of Codex's keeps from them.
    pub barred: Vec<PathBuf>,
}

impl Confinement {
    /// Refuses a release that would leave the barred folders open.
    pub(crate) fn holds_in(&self, version: crate::Version) -> Result<(), SessionError> {
        if self.barred.is_empty() || crate::version::offers(crate::version::Feature::PermissionProfiles, version) {
            return Ok(());
        }
        Err(SessionError::Own(crate::CodexError::Unsupported {
            found: Some(version),
            tested: crate::version::PROFILES,
        }))
    }

    /// The profile with the bounds of [`Self::sandbox_policy`] that also shuts the barred folders.
    fn profile(&self) -> String {
        // As Codex itself guards them where a sandbox mode lets it write.
        const WRITES: &str =
            "{ \".\" = \"write\", \".git\" = \"read\", \".codex\" = \"read\", \".agents\" = \"read\" }";
        let named = |path: &PathBuf| toml_string(&path.to_string_lossy());
        let mut files = vec!["\":root\" = \"read\"".to_owned()];
        if self.writes {
            files.push(format!("\":workspace_roots\" = {WRITES}"));
            files.extend(
                self.write_roots
                    .iter()
                    .map(|root| format!("{} = {WRITES}", named(root))),
            );
        }
        files.extend(self.barred.iter().map(|folder| format!("{} = \"none\"", named(folder))));
        format!(
            "{{ filesystem = {{ {} }}, network = {{ enabled = false }} }}",
            files.join(", ")
        )
    }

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
        if self.barred.is_empty() {
            params["sandbox"] = json!(mode.wire());
        } else {
            params["permissions"] = json!(PROFILE);
        }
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
        if !self.barred.is_empty() {
            overrides.push((format!("permissions.{PROFILE}"), self.profile()));
        }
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
        if self.barred.is_empty() {
            params["sandboxPolicy"] = self.sandbox_policy();
        } else {
            params["permissions"] = json!(PROFILE);
        }
    }
}

/// The names of every MCP server Codex's configuration starts, from `codex mcp list --json`, so an order can switch
/// each off by name; this waits for the process, so it runs off the main thread.
pub fn mcp_servers(
    supervisor: &Supervisor,
    program: &Path,
    env: &[(String, String)],
) -> Result<Vec<String>, SessionError> {
    let args = ["mcp", "list", "--json"];
    let output = ide_agent_core::version::run_capped(supervisor, program, env, &args, "codex mcp list", OUTPUT_LIMIT)?;
    let listed: serde_json::Value =
        serde_json::from_str(&output).map_err(|e| SessionError::NotStarted(format!("codex mcp list: {e}").into()))?;
    let servers = listed
        .as_array()
        .ok_or_else(|| SessionError::NotStarted("codex mcp list: no list".into()))?;
    // Only servers of the configuration file take `enabled = false`; for one a plugin brings, Codex then refuses its
    // whole configuration ("invalid transport"). Plugins are off in an order anyway.
    let configured = configured_servers(env)
        .map_err(|error| SessionError::NotStarted(format!("Codex's config.toml: {error}").into()))?;
    Ok(servers
        .iter()
        .filter_map(|server| server["name"].as_str())
        .filter(|name| configured.iter().any(|c| c == name))
        .map(str::to_string)
        .collect())
}

/// The names of the MCP servers Codex's configuration file under `CODEX_HOME` or `~/.codex` defines; none where there
/// is no file.
fn configured_servers(env: &[(String, String)]) -> std::io::Result<Vec<String>> {
    let Some(home) = crate::remote::codex_home(env) else {
        return Ok(Vec::new());
    };
    match std::fs::read_to_string(home.join("config.toml")) {
        Ok(text) => server_names(&text).map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

/// The servers a `config.toml` defines in its `mcp_servers` table, however TOML spells that, sorted.
fn server_names(text: &str) -> Result<Vec<String>, toml::de::Error> {
    let config: toml::Table = toml::from_str(text)?;
    let servers = config.get("mcp_servers").and_then(toml::Value::as_table);
    let mut names: Vec<String> = servers
        .into_iter()
        .flat_map(toml::Table::keys)
        // A name with other characters would not survive the dotted `-c` path that switches it off.
        .filter(|name| !name.is_empty())
        .filter(|name| name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .cloned()
        .collect();
    names.sort();
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launch::Launch;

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
            barred: Vec::new(),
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
        let params = launch.open_params(crate::TESTED, launch.resume.as_deref());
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
    fn an_order_does_not_read_what_is_barred() {
        let mut bounds = Confinement {
            writes: true,
            write_roots: vec!["/builds/o1".into()],
            instructions: None,
            untrusted: Vec::new(),
            mcp_servers: Vec::new(),
            barred: vec!["/data/sign \"ins\"".into()],
        };
        let (mut open, mut turn) = (json!({}), json!({}));
        bounds.bound_open(&mut open);
        bounds.bound_turn(&mut turn);
        for params in [&open, &turn] {
            assert_eq!(params["permissions"], PROFILE);
            assert!(params.get("sandbox").is_none() && params.get("sandboxPolicy").is_none());
        }
        let profile = |bounds: &Confinement| -> toml::Table {
            let overrides = bounds.overrides(Path::new("/work"));
            let (_, value) = overrides
                .iter()
                .find(|(key, _)| key.starts_with("permissions."))
                .unwrap();
            toml::from_str(&format!("profile = {value}")).unwrap()
        };
        let files = profile(&bounds)["profile"]["filesystem"].clone();
        assert_eq!(files["/data/sign \"ins\""].as_str(), Some("none"));
        assert_eq!(files["/builds/o1"]["."].as_str(), Some("write"));
        assert_eq!(files[":workspace_roots"][".git"].as_str(), Some("read"));
        bounds.writes = false;
        assert!(profile(&bounds)["profile"]["filesystem"].get("/builds/o1").is_none());
        assert!(bounds.holds_in(crate::version::PROFILES).is_ok() && bounds.holds_in(crate::TESTED).is_err());
        bounds.barred.clear();
        assert!(bounds.holds_in(crate::TESTED).is_ok());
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
            barred: Vec::new(),
        };
        assert_eq!(
            reader.sandbox_policy(),
            json!({"type": "readOnly", "networkAccess": false})
        );
        launch.confinement = Some(reader);
        assert_eq!(
            launch.open_params(crate::TESTED, launch.resume.as_deref())["sandbox"],
            "read-only"
        );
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
            barred: Vec::new(),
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
            launch.open_params(crate::TESTED, launch.resume.as_deref())["developerInstructions"],
            "Run make check."
        );
        launch.confinement = None;
        assert!(
            launch
                .open_params(crate::TESTED, launch.resume.as_deref())
                .get("developerInstructions")
                .is_none()
        );
        assert!(!launch.args().iter().any(|a| a.starts_with("project_doc")));
    }

    #[test]
    fn an_order_does_not_start_past_a_configuration_that_cannot_be_read() {
        let home = ide_core::testing::scratch("codex-order-config");
        let env = [("CODEX_HOME".to_string(), home.display().to_string())];
        assert_eq!(configured_servers(&env).unwrap(), Vec::<String>::new(), "no file yet");
        std::fs::create_dir(home.join("config.toml")).unwrap();
        assert!(configured_servers(&env).is_err(), "its servers would run in the order");
    }

    #[test]
    fn every_spelling_of_a_server_in_config_toml_is_found() {
        let text = r#"model = "gpt-5.5"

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
            server_names(text).unwrap(),
            ["dotted", "keyed", "plain", "quoted", "spaced"]
        );
        let dotted = "mcp_servers.inline.command = \"a\"\n[mcp_servers.plain]\ncommand = \"b\"\n";
        assert_eq!(server_names(dotted).unwrap(), ["inline", "plain"]);
        assert_eq!(server_names("model = \"o3\"\n").unwrap(), Vec::<String>::new());
    }

    #[test]
    fn servers_in_one_inline_table_are_found() {
        let text = "mcp_servers = { docs = { command = \"x\" }, web = { url = \"https://example.test\" } }\n";
        assert_eq!(server_names(text).unwrap(), ["docs", "web"]);
    }

    #[test]
    fn an_empty_codex_home_counts_as_not_set() {
        let home = ide_core::testing::scratch("codex-order-home");
        std::fs::create_dir(home.join(".codex")).unwrap();
        std::fs::write(home.join(".codex/config.toml"), "[mcp_servers.docs]\ncommand = \"x\"\n").unwrap();
        let env = [
            ("CODEX_HOME".to_string(), String::new()),
            ("HOME".to_string(), home.display().to_string()),
        ];
        assert_eq!(configured_servers(&env).unwrap(), ["docs"]);
        std::fs::write(home.join(".codex/config.toml"), "[mcp_servers.docs").unwrap();
        assert!(
            configured_servers(&env).is_err(),
            "its servers are not known, so the order does not start"
        );
    }
}
