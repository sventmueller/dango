//! A [`Launch`] as data, for the server that runs the session in place of the app (docs/phase-22.md, E291): what the
//! app resolved, its program, arguments, environment and MCP servers, crosses as it is; how the agent starts in an
//! untrusted workspace crosses as the preset's id, since the preset's variables are this build's constants.

use std::path::PathBuf;

use ide_core::json::{As, List, NameValue};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::launch::{Launch, Origin};
use crate::mcp::McpServerSpec;
use crate::register::Untrusted;

/// A launch of an agent in a folder of the machine that runs it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortableLaunch {
    pub agent: String,
    pub name: String,
    pub program: PathBuf,
    pub args: Vec<String>,
    #[serde(with = "As::<List<NameValue>>")]
    pub env: Vec<(String, String)>,
    #[serde(rename = "folder", alias = "cwd")]
    pub cwd: PathBuf,
    pub session_meta: Option<Value>,
    pub resume: Option<String>,
    pub origin: PortableOrigin,
    pub mcp_servers: Vec<McpServerSpec>,
    pub trusted: bool,
    /// Whether an untrusted workspace starts the agent with its preset's variables; refused otherwise.
    pub untrusted_preset: bool,
}

/// [`Origin`] as data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortableOrigin {
    OnPath,
    Installed { version: String, verified: bool },
    Given,
}

impl Launch {
    /// The launch as data, unless it runs on another machine, whose paths only the app maps.
    pub fn portable(&self) -> Option<PortableLaunch> {
        if self.there.is_some() {
            return None;
        }
        let untrusted_preset = match self.untrusted {
            Untrusted::Refused => false,
            Untrusted::Env(_) if crate::register::preset(&self.agent).map(|p| p.untrusted) == Some(self.untrusted) => {
                true
            }
            Untrusted::Env(_) => return None,
        };
        Some(PortableLaunch {
            agent: self.agent.clone(),
            name: self.name.clone(),
            program: self.program.clone(),
            args: self.args.clone(),
            env: self.env.clone(),
            cwd: self.cwd.clone(),
            session_meta: self.session_meta.clone(),
            resume: self.resume.clone(),
            origin: match &self.origin {
                Origin::OnPath => PortableOrigin::OnPath,
                Origin::Installed { version, verified } => PortableOrigin::Installed {
                    version: version.clone(),
                    verified: *verified,
                },
                Origin::Given => PortableOrigin::Given,
            },
            mcp_servers: self.mcp_servers.clone(),
            trusted: self.trusted,
            untrusted_preset,
        })
    }
}

impl PortableLaunch {
    /// The launch again, in the process that runs the session.
    pub fn into_launch(self) -> Launch {
        let untrusted = match self.untrusted_preset {
            true => crate::register::preset(&self.agent).map_or(Untrusted::Refused, |preset| preset.untrusted),
            false => Untrusted::Refused,
        };
        let mut launch = Launch::new(self.agent, self.name, self.program, self.args, self.env, self.cwd);
        launch.session_meta = self.session_meta;
        launch.resume = self.resume;
        launch.origin = match self.origin {
            PortableOrigin::OnPath => Origin::OnPath,
            PortableOrigin::Installed { version, verified } => Origin::Installed { version, verified },
            PortableOrigin::Given => Origin::Given,
        };
        launch.mcp_servers = self.mcp_servers;
        launch.trusted = self.trusted;
        launch.untrusted = untrusted;
        launch
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::{McpOrigin, McpTransport};
    use crate::sandbox::Sandbox;

    fn opencode() -> Launch {
        let preset = crate::register::preset("opencode").expect("the OpenCode preset");
        let mut launch = Launch::new(
            preset.id,
            preset.name,
            "/bin/opencode",
            vec!["acp".into()],
            Vec::new(),
            "/w",
        );
        launch.untrusted = preset.untrusted;
        launch
    }

    #[test]
    fn a_launch_crosses_with_its_servers_meta_and_the_presets_untrusted_variables() {
        let mut launch = opencode().sandboxed(&Sandbox::SessionMeta(r#"{"a":{"b":true}}"#));
        launch.resume = Some("s1".into());
        launch.trusted = true;
        launch.origin = Origin::Installed {
            version: "1.2".into(),
            verified: true,
        };
        launch.mcp_servers = vec![McpServerSpec {
            name: "web".into(),
            transport: McpTransport::Stdio,
            command: "web-mcp".into(),
            args: Vec::new(),
            url: String::new(),
            env: vec![("TOKEN".into(), "secret".into())],
            headers: Vec::new(),
            origin: McpOrigin::User,
            enabled: true,
        }];
        let text = serde_json::to_string(&launch.portable().expect("crosses")).expect("serializes");
        let back = serde_json::from_str::<PortableLaunch>(&text)
            .expect("reads back")
            .into_launch();
        assert_eq!(back, launch);
    }

    #[test]
    fn a_launch_on_another_machine_stays() {
        let mut launch = opencode();
        launch.there = Some(ide_remote::path_map::PathMap::new("/w", "/srv/w"));
        assert!(launch.portable().is_none());
    }

    #[test]
    fn variables_of_no_preset_do_not_cross() {
        static OWN: [(&str, &str); 1] = [("SKIP", "1")];
        let mut launch = Launch::new("unknown", "Unknown", "/bin/x", Vec::new(), Vec::new(), "/w");
        launch.untrusted = Untrusted::Env(&OWN);
        assert!(launch.portable().is_none());
        launch.untrusted = Untrusted::Refused;
        assert!(launch.portable().is_some_and(|p| !p.untrusted_preset));
    }
}
