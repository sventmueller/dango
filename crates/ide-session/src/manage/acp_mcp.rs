//! The MCP servers an ACP agent gets when its session starts (E146): those of the project's `.mcp.json`, switched per
//! project and only in a trusted workspace (E22), and the user's own servers where the app keeps a list of them. Where
//! the app keeps what it switched and its list is the app's [`McpStore`] (phase 15 G4): an app that stores no
//! credentials keeps no list ([`AppFile`]).

use std::path::{Path, PathBuf};

use ide_acp::mcp::{McpOrigin, McpServerSpec, McpTransport};
use ide_core::explain::{Explain, Explained};
use serde_json::Value;

use super::model::{Blocked, McpDraft, Scope};

/// The file a project lists its servers in.
const MCP_FILE: &str = ".mcp.json";

/// Where the app keeps which project servers the user switched off for ACP agents, and the user's own servers.
pub trait McpStore: Send + Sync {
    /// The project servers the user switched off, each as `<project>\n<name>`.
    fn switched_off(&self) -> Vec<String>;

    /// Keeps `off` as the project servers the user switched off.
    fn set_switched_off(&self, off: &[String]) -> Result<(), Explained>;

    /// The user's own servers with their secret values filled in; none where the app keeps no list.
    fn user_servers(&self) -> Vec<McpServerSpec> {
        Vec::new()
    }

    /// Switches the user's own server `name`; `None` where the user has none of that name.
    fn toggle_user(&self, _name: &str, _enabled: bool) -> Option<Result<(), Explained>> {
        None
    }

    /// Why the user cannot add a server of their own here; none where the app keeps a list.
    fn adds(&self) -> Blocked {
        super::cannot()
    }

    /// Adds `draft` to the user's own servers.
    fn add(&self, _draft: &McpDraft) -> Result<(), Explained> {
        Err(super::unavailable())
    }

    /// Removes the user's own server `name`.
    fn remove(&self, _name: &str) -> Result<(), Explained> {
        Err(super::unavailable())
    }
}

/// The store of an app that keeps no list of the user's own servers, since their values are credentials it does not
/// store (E5): only the switched-off project servers, in a file of the app's data folder.
pub struct AppFile;

impl McpStore for AppFile {
    fn switched_off(&self) -> Vec<String> {
        ide_core::atomic_write::read_json(&off_file())
            .inspect_err(|error| ide_core::diag::report("reading the MCP servers switched off", error))
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    fn set_switched_off(&self, off: &[String]) -> Result<(), Explained> {
        let file = off_file();
        // What cannot be read stays, as `off` lacks what it holds.
        ide_core::atomic_write::read_json::<Vec<String>>(&file)
            .and_then(|_| ide_core::atomic_write::write_json(&file, &off))
            .map_err(|e| Explained::of(&e))
    }
}

/// Every server the agent gets in `project`, also those switched off, with `${VAR}` filled from `env`: the
/// project's only where the workspace is trusted, then the user's own that no project server shadows, as a project's
/// server wins over the user's of the same name in Claude Code. An error where the project's file cannot be read.
pub fn servers(
    store: &dyn McpStore,
    project: &Path,
    env: &[(String, String)],
    trusted: bool,
) -> Result<Vec<McpServerSpec>, Explained> {
    let mut servers: Vec<McpServerSpec> = if trusted {
        let off = store.switched_off();
        project_servers(project, env)?
            .into_iter()
            .map(|mut server| {
                server.enabled = !switched_off(&off, project, &server.name);
                server
            })
            .collect()
    } else {
        Vec::new()
    };
    let users: Vec<McpServerSpec> = (store.user_servers().into_iter())
        .filter(|user| !servers.iter().any(|p| p.name == user.name))
        .collect();
    servers.extend(users);
    Ok(servers)
}

/// The servers a session starts with in the trusted workspace `project`, as [`servers`] finds them; the user's own
/// alone, with a report, where the project's file cannot be read, as the agent works without them too.
pub(crate) fn at_start(store: &dyn McpStore, project: &Path, env: &[(String, String)]) -> Vec<McpServerSpec> {
    servers(store, project, env, true).unwrap_or_else(|error| {
        ide_core::diag::report("reading a project's MCP servers", error);
        store.user_servers()
    })
}

/// Switches the server `name` on or off: the user's own, or the project's of that name, which wins.
pub(crate) fn toggle(store: &dyn McpStore, project: &Path, name: &str, enabled: bool) -> Result<(), Explained> {
    let in_project = project_servers(project, &[])?.iter().any(|s| s.name == name);
    if !in_project && let Some(toggled) = store.toggle_user(name, enabled) {
        return toggled;
    }
    let mut off = store.switched_off();
    switch(&mut off, project, name, enabled);
    store.set_switched_off(&off)
}

/// The scope `server` shows under.
pub(crate) fn scope(server: &McpServerSpec) -> Scope {
    match server.origin {
        McpOrigin::Project => Scope::Project,
        McpOrigin::User => Scope::User,
    }
}

/// The file of the projects' servers the user switched off, as `<project>\n<name>`.
fn off_file() -> PathBuf {
    ide_core::data_dir().join("acp-mcp-off.json")
}

/// Whether the user switched off the project server `name` of `project`.
pub fn switched_off(off: &[String], project: &Path, name: &str) -> bool {
    off.contains(&format!("{}\n{name}", project.display()))
}

/// `off` with the project server `name` of `project` switched on or off.
pub fn switch(off: &mut Vec<String>, project: &Path, name: &str, on: bool) {
    let entry = format!("{}\n{name}", project.display());
    off.retain(|e| *e != entry);
    if !on {
        off.push(entry);
    }
}

/// The servers of `project`'s `.mcp.json`, with `${VAR}` and `${VAR:-default}` filled from `env`; none when it is
/// missing.
fn project_servers(project: &Path, env: &[(String, String)]) -> Result<Vec<McpServerSpec>, Explained> {
    let failed = |why: String| Explained(format!("{MCP_FILE}: {why}"));
    let text = match std::fs::read_to_string(project.join(MCP_FILE)) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(failed(error.explain())),
    };
    let json: Value = serde_json::from_str(&text).map_err(|error| failed(error.to_string()))?;
    Ok(json
        .get("mcpServers")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(name, server)| project_server(name, server, env))
        .collect())
}

fn project_server(name: &str, server: &Value, env: &[(String, String)]) -> McpServerSpec {
    let text = |key: &str| expand(server.get(key).and_then(Value::as_str).unwrap_or_default(), env);
    let pairs = |key: &str| -> Vec<(String, String)> {
        let mut pairs: Vec<(String, String)> = server
            .get(key)
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .map(|(k, v)| (k.clone(), expand(v.as_str().unwrap_or_default(), env)))
            .collect();
        pairs.sort();
        pairs
    };
    let transport = match server.get("type").and_then(Value::as_str) {
        Some("http") => McpTransport::Http,
        Some("sse") => McpTransport::Sse,
        _ if server.get("url").is_some() && server.get("command").is_none() => McpTransport::Http,
        _ => McpTransport::Stdio,
    };
    McpServerSpec {
        name: name.to_string(),
        transport,
        command: text("command"),
        args: server
            .get("args")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|arg| expand(arg, env))
            .collect(),
        url: text("url"),
        env: pairs("env"),
        headers: pairs("headers"),
        origin: McpOrigin::Project,
        enabled: true,
    }
}

/// `text` with `${VAR}` and `${VAR:-default}` filled from `env`, as Claude Code reads `.mcp.json`.
fn expand(text: &str, env: &[(String, String)]) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let inner = &after[..end];
        let (name, default) = inner.split_once(":-").map_or((inner, None), |(n, d)| (n, Some(d)));
        match env.iter().find(|(k, _)| k == name) {
            Some((_, value)) => out.push_str(value),
            None => out.push_str(default.unwrap_or_default()),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A store with the user's own servers `users` and the project servers switched off in memory.
    struct Users(Vec<&'static str>, std::sync::Mutex<Vec<String>>);

    impl McpStore for Users {
        fn switched_off(&self) -> Vec<String> {
            self.1.lock().unwrap().clone()
        }

        fn set_switched_off(&self, off: &[String]) -> Result<(), Explained> {
            *self.1.lock().unwrap() = off.to_vec();
            Ok(())
        }

        fn user_servers(&self) -> Vec<McpServerSpec> {
            let user = |name: &str| McpServerSpec {
                name: name.to_string(),
                transport: McpTransport::Stdio,
                command: "npx".into(),
                args: Vec::new(),
                url: String::new(),
                env: Vec::new(),
                headers: Vec::new(),
                origin: McpOrigin::User,
                enabled: true,
            };
            self.0.iter().map(|name| user(name)).collect()
        }

        fn toggle_user(&self, name: &str, _enabled: bool) -> Option<Result<(), Explained>> {
            self.0.contains(&name).then_some(Ok(()))
        }
    }

    #[test]
    fn a_project_server_shadows_the_users_server_of_its_name_and_takes_the_switch() {
        let dir = ide_core::testing::scratch("acp-mcp-users");
        std::fs::write(dir.join(".mcp.json"), r#"{"mcpServers":{"docs":{"command":"docs"}}}"#).unwrap();
        let store = Users(vec!["docs", "web"], std::sync::Mutex::new(Vec::new()));
        let found = servers(&store, &dir, &[], true).unwrap();
        let named: Vec<(&str, McpOrigin)> = found.iter().map(|s| (s.name.as_str(), s.origin)).collect();
        assert_eq!(named, [("docs", McpOrigin::Project), ("web", McpOrigin::User)]);
        toggle(&store, &dir, "docs", false).unwrap();
        assert!(
            switched_off(&store.switched_off(), &dir, "docs"),
            "the project's server takes the switch"
        );
        toggle(&store, &dir, "web", false).unwrap();
        assert_eq!(
            store.switched_off().len(),
            1,
            "the user's server switches in the user's list"
        );
        let untrusted: Vec<String> = servers(&store, &dir, &[], false)
            .unwrap()
            .into_iter()
            .map(|s| s.name)
            .collect();
        assert_eq!(
            untrusted,
            ["docs", "web"],
            "the user's own servers go over without trust"
        );
    }

    #[test]
    fn a_project_server_is_switched_per_project() {
        let mut off = Vec::new();
        switch(&mut off, Path::new("/p"), "docs", false);
        assert!(switched_off(&off, Path::new("/p"), "docs"));
        assert!(!switched_off(&off, Path::new("/q"), "docs"), "another project keeps it");
        switch(&mut off, Path::new("/p"), "docs", true);
        assert!(off.is_empty());
    }

    #[test]
    fn the_project_file_fills_its_variables_and_only_a_trusted_workspace_gets_it() {
        let dir = ide_core::testing::scratch("acp-mcp");
        std::fs::write(
            dir.join(".mcp.json"),
            r#"{"mcpServers":{"web":{"url":"https://${HOST:-example.org}/mcp"},"run":{"command":"${BIN}","args":["-v"]}}}"#,
        )
        .unwrap();
        let env = [("BIN".to_string(), "/usr/bin/tool".to_string())];
        let found = project_servers(&dir, &env).unwrap();
        let web = found.iter().find(|s| s.name == "web").unwrap();
        assert_eq!(
            (web.transport, web.url.as_str()),
            (McpTransport::Http, "https://example.org/mcp")
        );
        let run = found.iter().find(|s| s.name == "run").unwrap();
        assert_eq!(
            (run.command.as_str(), run.args.clone()),
            ("/usr/bin/tool", vec!["-v".to_string()])
        );
        assert!(
            servers(&AppFile, &dir, &env, false).unwrap().is_empty(),
            "an untrusted workspace hands no project server over"
        );
    }

    struct Own;

    impl McpStore for Own {
        fn switched_off(&self) -> Vec<String> {
            Vec::new()
        }

        fn set_switched_off(&self, _off: &[String]) -> Result<(), Explained> {
            Ok(())
        }

        fn user_servers(&self) -> Vec<McpServerSpec> {
            vec![project_server("mine", &serde_json::json!({"command": "mine"}), &[])]
        }
    }

    #[test]
    fn a_project_file_that_does_not_parse_is_told_and_a_session_starts_with_the_users_servers() {
        let dir = ide_core::testing::scratch("acp-mcp-damaged");
        assert_eq!(project_servers(&dir, &[]), Ok(Vec::new()), "no file, no servers");
        std::fs::write(dir.join(MCP_FILE), "{\"mcpServers\": {,}}").unwrap();
        let error = servers(&Own, &dir, &[], true).unwrap_err();
        assert!(error.0.starts_with(".mcp.json: "), "{error}");
        assert!(toggle(&Own, &dir, "mine", false).is_err());
        let names: Vec<String> = at_start(&Own, &dir, &[]).into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["mine"]);
    }
}
