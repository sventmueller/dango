//! The MCP servers handed over when a session opens (E146, `docs/acp.md`).

use std::path::{Path, PathBuf};

use agent_client_protocol::v1::schema as acp;

use crate::capabilities::Capabilities;
use crate::mcp::{McpServerSpec, McpTransport};

/// `servers` as `session/new` and `session/load` take them: the enabled ones in a transport the agent announced, a
/// program found on `env`'s PATH as the protocol wants it absolute.
pub(super) fn handover(
    servers: &[McpServerSpec],
    caps: &Capabilities,
    env: &[(String, String)],
    cwd: &Path,
) -> Vec<acp::McpServer> {
    servers
        .iter()
        .filter(|server| server.enabled)
        .filter_map(|server| match server.transport {
            McpTransport::Stdio => {
                let command = program(&server.command, env, cwd)?;
                let env = server
                    .env
                    .iter()
                    .map(|(name, value)| acp::EnvVariable::new(name.clone(), value.clone()))
                    .collect();
                Some(acp::McpServer::Stdio(
                    acp::McpServerStdio::new(server.name.clone(), command)
                        .args(server.args.clone())
                        .env(env),
                ))
            }
            McpTransport::Http if caps.mcp_http => Some(acp::McpServer::Http(
                acp::McpServerHttp::new(server.name.clone(), server.url.clone()).headers(headers(server)),
            )),
            McpTransport::Sse if caps.mcp_sse => Some(acp::McpServer::Sse(
                acp::McpServerSse::new(server.name.clone(), server.url.clone()).headers(headers(server)),
            )),
            McpTransport::Http | McpTransport::Sse => None,
        })
        .collect()
}

fn headers(server: &McpServerSpec) -> Vec<acp::HttpHeader> {
    server
        .headers
        .iter()
        .map(|(name, value)| acp::HttpHeader::new(name.clone(), value.clone()))
        .collect()
}

/// `command` as an absolute path: itself when it is one, against the project folder `cwd` when it names a folder
/// (`./bin/mcp`), as Claude Code reads `.mcp.json`, else the first match on `env`'s PATH.
fn program(command: &str, env: &[(String, String)], cwd: &Path) -> Option<PathBuf> {
    if command.is_empty() {
        return None;
    }
    if Path::new(command).is_absolute() {
        return Some(PathBuf::from(command));
    }
    if command.contains('/') {
        return Some(cwd.join(command)).filter(|path| path.is_file());
    }
    let path = env
        .iter()
        .find(|(k, _)| k == "PATH")
        .map(|(_, v)| v.as_str())
        .unwrap_or_default();
    std::env::split_paths(path)
        .map(|dir| dir.join(command))
        .find(|candidate| candidate.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::McpOrigin;

    fn server(name: &str, transport: McpTransport) -> McpServerSpec {
        McpServerSpec {
            name: name.into(),
            transport,
            command: "sh".into(),
            args: vec!["-c".into(), "true".into()],
            url: "https://x.example".into(),
            env: vec![("K".into(), "v".into())],
            headers: vec![("A".into(), "b".into())],
            origin: McpOrigin::User,
            enabled: true,
        }
    }

    #[test]
    fn only_enabled_servers_in_announced_transports_go_over() {
        let mut off = server("off", McpTransport::Stdio);
        off.enabled = false;
        let servers = [
            server("prog", McpTransport::Stdio),
            server("web", McpTransport::Http),
            server("events", McpTransport::Sse),
            off,
        ];
        let env = ide_agent_core::testing::env(&[]);
        let caps = Capabilities {
            mcp_http: true,
            ..Capabilities::default()
        };
        let sent = handover(&servers, &caps, &env, Path::new("/"));
        assert_eq!(sent.len(), 2);
        let json = serde_json::to_value(&sent).unwrap();
        assert!(json[0]["command"].as_str().unwrap().ends_with("/sh"));
        assert_eq!(json[0]["env"][0]["name"], "K");
        assert_eq!(json[1]["type"], "http");
        assert_eq!(json[1]["headers"][0]["value"], "b");
    }

    #[test]
    fn a_program_named_by_a_folder_is_found_in_the_project() {
        let project = ide_core::testing::scratch("acp-mcp-relative");
        std::fs::create_dir_all(project.join("scripts")).unwrap();
        std::fs::write(project.join("scripts/mcp"), "#!/bin/sh\n").unwrap();
        let env = ide_agent_core::testing::env(&[]);
        assert_eq!(
            program("./scripts/mcp", &env, &project),
            Some(project.join("./scripts/mcp"))
        );
        assert_eq!(program("./scripts/missing", &env, &project), None);
        assert!(program("sh", &env, &project).is_some_and(|found| found.ends_with("bin/sh")));
    }
}
