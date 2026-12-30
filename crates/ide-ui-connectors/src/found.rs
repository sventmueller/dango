//! MCP servers set up elsewhere on this Mac (E603): in the app's own list for ACP agents and in the user's
//! configuration of Claude and Codex. A project's own are left out, as nothing a folder holds is taken over unasked.

use std::collections::BTreeMap;
use std::path::Path;

use ide_acp::mcp::{McpServerSpec, McpTransport};
use ide_connectors::wire::{Key, Program, Service};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The app's list for ACP agents, which a connection takes the place of.
    Acp,
    Claude,
    Codex,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Acp => "ACP",
            Source::Claude => "Claude",
            Source::Codex => "Codex",
        }
    }
}

/// A server found, with its secrets.
#[derive(Clone, PartialEq, Eq)]
pub struct Found {
    pub source: Source,
    pub name: String,
    pub service: Service,
    pub key: Option<Key>,
    pub variables: BTreeMap<String, String>,
    /// Whether the user had it switched on.
    pub on: bool,
}

impl std::fmt::Debug for Found {
    /// Without its secrets.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Found")
            .field("source", &self.source)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl Found {
    pub(crate) fn is_program(&self) -> bool {
        matches!(self.service, Service::Program(_))
    }

    /// Whether it is the program named `file`, wherever that lies.
    pub fn runs(&self, file: &str) -> bool {
        matches!(&self.service, Service::Program(program) if Path::new(&program.command).ends_with(file))
    }

    /// The address or command line it has once it is connected.
    pub fn address(&self) -> String {
        match &self.service {
            Service::Recipe(text) | Service::Address(text) | Service::Web(text) | Service::Feed(text) => text.clone(),
            Service::Mail(mailbox) => mailbox.address(),
            Service::Database(database) => database.address(),
            Service::Program(program) => {
                let line = std::iter::once(&program.command).chain(&program.args);
                line.map(String::as_str).collect::<Vec<_>>().join(" ")
            }
        }
    }
}

/// The user's own server `spec` for ACP agents; none for one a connection cannot take over.
pub fn of_acp(spec: &McpServerSpec) -> Option<Found> {
    let program = spec.transport == McpTransport::Stdio;
    let service = if program {
        program_of(&spec.command, spec.args.clone())?
    } else {
        address_of(&spec.url)?
    };
    // A connection sends one header, so one with more keeps its old place.
    let key = match spec.headers.as_slice() {
        [] => None,
        [(header, value)] => Some(Key {
            header: header.clone(),
            value: value.clone(),
        }),
        _ => return None,
    };
    Some(Found {
        source: Source::Acp,
        name: spec.name.clone(),
        service,
        key,
        variables: spec.env.iter().cloned().collect(),
        on: spec.enabled,
    })
}

/// The servers for all folders in Claude's `~/.claude.json`.
pub fn of_claude(text: &str) -> Vec<Found> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    let file: Value = serde_json::from_str(text)
        .inspect_err(|error| ide_core::diag::report("reading Claude's own MCP servers", error))
        .unwrap_or_default();
    let servers = file["mcpServers"].as_object().cloned().unwrap_or_default();
    let read = servers
        .iter()
        .filter_map(|(name, server)| read(Source::Claude, name, server, "headers", "env"));
    read.collect()
}

/// The servers in Codex's `config.toml`.
pub fn of_codex(text: &str) -> Vec<Found> {
    let file = match text.parse::<toml::Table>() {
        Ok(file) => file,
        Err(error) => {
            // Not the error itself, which quotes the line and with it perhaps a key.
            ide_core::diag::report("reading Codex' own MCP servers", format!("{:?}", error.span()));
            return Vec::new();
        }
    };
    let servers = file.get("mcp_servers").and_then(toml::Value::as_table);
    let read = servers.into_iter().flatten().filter_map(|(name, server)| {
        let server = serde_json::to_value(server).ok()?;
        read(Source::Codex, name, &server, "http_headers", "env")
    });
    read.collect()
}

fn read(source: Source, name: &str, server: &Value, headers: &str, env: &str) -> Option<Found> {
    let texts = |field: &str| -> BTreeMap<String, String> {
        let fields = server[field].as_object().into_iter().flatten();
        let texts = fields.filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())));
        texts.collect()
    };
    let args = server["args"].as_array().into_iter().flatten();
    let args = args.filter_map(|arg| arg.as_str().map(str::to_owned)).collect();
    let service = match server["url"].as_str() {
        Some(url) => address_of(url)?,
        None if !keeps_running_at_home(server["cwd"].as_str()) => return None,
        None => program_of(server["command"].as_str()?, args)?,
    };
    let headers = texts(headers);
    if headers.len() > 1 {
        return None;
    }
    let key = headers.into_iter().next();
    Some(Found {
        source,
        name: name.to_owned(),
        service,
        key: key.map(|(header, value)| Key { header, value }),
        variables: texts(env),
        on: server["enabled"].as_bool().unwrap_or(true),
    })
}

/// None for an address with a variable in it, which only the agent's own environment fills in.
fn address_of(url: &str) -> Option<Service> {
    (url.contains("://") && !url.contains("${")).then(|| Service::Address(url.to_owned()))
}

/// Whether a program set up to run in `folder` finds what it needs in the home folder, where a connection runs it.
fn keeps_running_at_home(folder: Option<&str>) -> bool {
    folder.is_none_or(|folder| Path::new(folder) == ide_core::paths::home())
}

/// None for a program given by a path that starts in the folder of the agent's session, which a connection has not.
fn program_of(command: &str, args: Vec<String>) -> Option<Service> {
    let command = command.trim();
    let is_found = !command.contains('/') || Path::new(command).is_absolute();
    (!command.is_empty() && is_found).then(|| {
        Service::Program(Program {
            command: command.to_owned(),
            args,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claudes_and_codexs_own_servers_are_read_with_their_secrets_which_no_log_shows() {
        let claude = r#"{"mcpServers": {
            "docs": {"type": "http", "url": "https://docs.example/mcp", "headers": {"Authorization": "Bearer s"}},
            "files": {"command": "npx", "args": ["-y", "files"], "env": {"TOKEN": "s"}},
            "late": {"url": "https://${HOST}/mcp"}}, "projects": {"/p": {"mcpServers": {"theirs": {"command": "x"}}}}}"#;
        let found = of_claude(claude);
        let names: Vec<_> = found.iter().map(|one| (one.name.as_str(), one.address())).collect();
        let files = ("files", "npx -y files".to_owned());
        assert_eq!(names, [("docs", "https://docs.example/mcp".to_owned()), files]);
        assert_eq!(found[0].key.as_ref().map(|key| key.value.as_str()), Some("Bearer s"));
        assert_eq!(found[1].variables["TOKEN"], "s");
        assert!(!format!("{found:?}").contains("Bearer"));

        let codex = "[mcp_servers.docs]\nurl = \"https://docs.example/mcp\"\nenabled = false\n\
                     [mcp_servers.run]\ncommand = \"run\"\nargs = [\"-v\"]\n";
        let found = of_codex(codex);
        assert_eq!(
            (found.len(), found[0].on, found[1].address()),
            (2, false, "run -v".to_owned())
        );
        assert!(found[1].runs("run") && !found[0].runs("run"));
        assert!(of_claude("{").is_empty() && of_codex("=").is_empty());
    }

    #[test]
    fn a_program_that_needs_the_folder_it_was_set_up_in_is_left_out() {
        let home = ide_core::paths::home();
        let codex = format!(
            "[mcp_servers.beside]\ncommand = \"./Client.app/client\"\ncwd = \".\"\n\
             [mcp_servers.below]\ncommand = \"bin/server\"\n\
             [mcp_servers.elsewhere]\ncommand = \"node\"\nargs = [\"server.mjs\"]\ncwd = \"/opt/server\"\n\
             [mcp_servers.home]\ncommand = \"npx\"\ncwd = {home:?}\n\
             [mcp_servers.whole]\ncommand = \"/opt/server\"\n"
        );
        let found = of_codex(&codex);
        let names: Vec<_> = found.iter().map(|one| one.name.as_str()).collect();
        assert_eq!(names, ["home", "whole"]);
    }

    #[test]
    fn the_apps_own_list_comes_over_but_for_what_a_connection_cannot_hold() {
        let spec = McpServerSpec {
            name: "api".into(),
            transport: McpTransport::Http,
            command: String::new(),
            args: Vec::new(),
            url: "https://api.example".into(),
            env: Vec::new(),
            headers: vec![("X-Key".into(), "s".into())],
            origin: ide_acp::mcp::McpOrigin::User,
            enabled: false,
        };
        let found = of_acp(&spec).unwrap();
        assert!(!found.on && found.key.is_some());
        let two = vec![("A".to_owned(), "s".to_owned()), ("B".to_owned(), "s".to_owned())];
        assert_eq!(of_acp(&McpServerSpec { headers: two, ..spec }), None);
    }
}
