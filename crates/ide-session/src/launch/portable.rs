//! What of a [`Launch`] crosses to the server (E291): every path of a user's session in a folder of the machine the
//! server runs on, the own agent's and ACP agents' included. Recordings, scripts and work orders hold objects of the
//! app and stay in its process.

use std::path::PathBuf;

use ide_core::json::{As, List, Maybe, NameValue, named_fields};
use ide_thread::Thread;
use serde::{Deserialize, Serialize};

use super::{AgentPath, Launch, LaunchError, UserChoices};
use crate::path::PathKind;

named_fields! {
    /// A folder of the client and the one it stands for on the server.
    Mapped { client: PathBuf, server: PathBuf }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortableLaunch {
    pub path: PortablePath,
    pub folder: PathBuf,
    #[serde(default, with = "As::<List<NameValue>>")]
    pub env: Vec<(String, String)>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub resume: Option<String>,
    pub session_id: Option<String>,
    pub thread: Option<Thread>,
    #[serde(default)]
    pub trusted: bool,
    #[serde(default)]
    pub choices: UserChoices,
    /// Whether the session takes its checkpoints, with a git the server finds itself.
    #[serde(default)]
    pub checkpoints: bool,
    /// For a remote workspace's session in the server on that machine: the client's folder and the one it stands for
    /// there; the environment then holds only what travels, laid over the server's own login shell's.
    #[serde(default, with = "As::<Maybe<Mapped>>")]
    pub there: Option<(PathBuf, PathBuf)>,
    #[serde(default)]
    pub record_traffic: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<crate::ToolServer>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortablePath {
    Claude {
        program: PathBuf,
        remote_control: Option<bool>,
        rewind: Option<ide_thread::Rewind>,
    },
    Codex {
        program: PathBuf,
        #[serde(default)]
        shared: bool,
    },
    OpenCode {
        program: PathBuf,
    },
    Acp(Box<ide_acp::portable::PortableLaunch>),
    /// The own agent, continuing the conversation `stored` holds where there is one.
    #[cfg(feature = "own-agent")]
    Own {
        config: Box<ide_agent::portable::PortableConfig>,
        stored: Option<Box<ide_agent::store::Stored>>,
    },
}

impl Launch {
    /// The launch as data, unless it holds what only this process has or works in a remote workspace.
    pub fn portable(&self) -> Option<PortableLaunch> {
        if self.there.is_some() || ide_remote::registry::bin_for(&self.folder).is_some() {
            return None;
        }
        self.portable_in(None)
    }

    /// The launch as data for the server on the machine of the remote workspace whose paths `map` gives: it works in
    /// the folder there, starts the programs that machine's `PATH` finds, and takes no MCP servers of this Mac. The own
    /// agent stays with the app.
    pub fn portable_there(&self, map: &ide_remote::path_map::PathMap) -> Option<PortableLaunch> {
        let folder = map.to_there(&self.folder)?;
        let mut portable = self.portable_in(Some(&folder))?;
        portable.env = travelling(&self.env);
        portable.path = match portable.path {
            PortablePath::Claude {
                program,
                remote_control,
                rewind,
            } => PortablePath::Claude {
                program: named(&program)?,
                remote_control,
                rewind,
            },
            PortablePath::Codex { program, shared } => PortablePath::Codex {
                program: named(&program)?,
                shared,
            },
            PortablePath::OpenCode { program } => PortablePath::OpenCode {
                program: named(&program)?,
            },
            PortablePath::Acp(mut acp) => {
                acp.program = named(&acp.program)?;
                acp.env = travelling(&acp.env);
                acp.cwd.clone_from(&folder);
                acp.mcp_servers.clear();
                PortablePath::Acp(acp)
            }
            #[cfg(feature = "own-agent")]
            PortablePath::Own { .. } => return None,
        };
        portable.there = Some((self.folder.clone(), folder));
        Some(portable)
    }

    fn portable_in(&self, there: Option<&std::path::Path>) -> Option<PortableLaunch> {
        let path = match &self.path {
            AgentPath::Claude {
                program,
                remote_control,
                rewind,
            } => PortablePath::Claude {
                program: program.clone(),
                remote_control: *remote_control,
                rewind: rewind.clone(),
            },
            AgentPath::Codex { program, shared, .. } => PortablePath::Codex {
                program: program.clone(),
                shared: *shared,
            },
            AgentPath::OpenCode { program, .. } => PortablePath::OpenCode {
                program: program.clone(),
            },
            AgentPath::Acp(launch) if there.is_some() => {
                let mut here = (**launch).clone();
                here.there = None;
                PortablePath::Acp(Box::new(here.portable()?))
            }
            AgentPath::Acp(launch) => PortablePath::Acp(Box::new(launch.portable()?)),
            #[cfg(feature = "own-agent")]
            AgentPath::Own(config) => PortablePath::Own {
                config: Box::new(config.portable()),
                stored: None,
            },
            #[cfg(feature = "own-agent")]
            AgentPath::OwnStored(config, stored) => PortablePath::Own {
                config: Box::new(config.portable()),
                stored: Some(stored.clone()),
            },
            #[cfg(feature = "orders")]
            AgentPath::Turns(_) => return None,
            #[cfg(any(test, feature = "selftest"))]
            AgentPath::Scripted(_) | AgentPath::Replay(_) => return None,
        };
        #[cfg(feature = "orders")]
        if self.order.is_some() {
            return None;
        }
        #[cfg(feature = "checkpoints")]
        let checkpoints = match &self.git {
            Some(git) if git.is_there() && there.is_none() => return None,
            git => git.is_some(),
        };
        #[cfg(not(feature = "checkpoints"))]
        let checkpoints = false;
        Some(PortableLaunch {
            path,
            folder: there.map_or_else(|| self.folder.clone(), std::path::Path::to_path_buf),
            env: self.env.clone(),
            model: self.model.clone(),
            effort: self.effort.clone(),
            resume: self.resume.clone(),
            session_id: self.session_id.clone(),
            thread: self.thread.clone(),
            trusted: self.trusted,
            choices: self.choices.clone(),
            checkpoints,
            there: None,
            record_traffic: self.record_traffic,
            tools: self.tools.clone(),
        })
    }
}

/// `base` with each variable of `over` in place of its own.
fn overlay(base: &[(String, String)], over: &[(String, String)]) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = base
        .iter()
        .filter(|(name, _)| !over.iter().any(|(other, _)| other == name))
        .cloned()
        .collect();
    env.extend(over.iter().cloned());
    env
}

/// The program by its name, which the other machine's `PATH` finds, in place of this Mac's stand-in.
fn named(program: &std::path::Path) -> Option<PathBuf> {
    program.file_name().map(PathBuf::from)
}

/// The variables of `env` that may travel to the other machine.
fn travelling(env: &[(String, String)]) -> Vec<(String, String)> {
    env.iter()
        .filter(|(name, _)| ide_remote::stand_in::travels(name))
        .cloned()
        .collect()
}

/// The model, effort and mode the agent of `thread` on the path `kind` confirmed, there or in its reported `settings`.
pub(crate) fn confirmed(
    kind: PathKind,
    thread: &Thread,
    settings: Option<&ide_thread::Capabilities>,
) -> (Option<String>, Option<String>, Option<String>) {
    if !kind.traits().reports_settings {
        let owned = |name: Option<&str>| name.map(str::to_string);
        return (owned(thread.model()), owned(thread.effort()), owned(thread.mode()));
    }
    let Some(caps) = settings else {
        return (None, None, None);
    };
    let current = |option: Option<&ide_thread::ConfigOption>| match option.map(|option| &option.value) {
        Some(ide_thread::OptionValue::Select { current, .. }) => Some(current.clone()),
        _ => None,
    };
    (current(caps.model()), current(caps.thought_level()), caps.mode.clone())
}

impl PortablePath {
    pub fn kind(&self) -> PathKind {
        match self {
            PortablePath::Claude { .. } => PathKind::Claude,
            PortablePath::Codex { .. } => PathKind::Codex,
            PortablePath::OpenCode { .. } => PathKind::OpenCode,
            PortablePath::Acp(_) => PathKind::Acp,
            #[cfg(feature = "own-agent")]
            PortablePath::Own { .. } => PathKind::Own,
        }
    }
}

impl PortablePath {
    /// The agent a new thread names.
    fn agent(&self) -> &str {
        match self {
            PortablePath::Claude { .. } => ide_claude::AGENT,
            PortablePath::Codex { .. } => ide_codex::AGENT,
            PortablePath::OpenCode { .. } => ide_opencode::AGENT,
            PortablePath::Acp(launch) => &launch.agent,
            #[cfg(feature = "own-agent")]
            PortablePath::Own { .. } => ide_agent::session::AGENT_ID,
        }
    }
}

impl PortableLaunch {
    /// The id of the thread the session will have, which a launch without a thread gets now.
    pub fn thread_id(&mut self) -> ide_thread::ThreadId {
        let new = || Thread::new(ide_thread::ThreadId::new(), self.path.agent(), &self.folder);
        self.thread.get_or_insert_with(new).id().clone()
    }

    /// Lays the travelling variables of a remote workspace's launch over `login`, the environment of this machine's
    /// login shell, and finds its programs on that `PATH`; a launch of the client's own machine stays as it is.
    pub fn settle(&mut self, login: &[(String, String)]) {
        if self.there.is_none() {
            return;
        }
        let env = overlay(login, &self.env);
        let path = ide_process::tool::var(&env, "PATH").map(str::to_string);
        let find = |program: &mut PathBuf| {
            if program.is_relative()
                && let Some(found) = ide_process::tool::which(&program.to_string_lossy(), path.as_deref())
            {
                *program = found;
            }
        };
        match &mut self.path {
            PortablePath::Claude { program, .. }
            | PortablePath::Codex { program, .. }
            | PortablePath::OpenCode { program } => {
                find(program);
            }
            PortablePath::Acp(acp) => {
                find(&mut acp.program);
                acp.env = overlay(login, &acp.env);
            }
            #[cfg(feature = "own-agent")]
            PortablePath::Own { .. } => {}
        }
        self.env = env;
    }

    /// Takes in the model, effort and mode the session runs with as its agent confirmed them, in `thread`'s head or,
    /// for an ACP agent, in its reported `settings`, so a session that starts again runs with them; what the agent does
    /// not say stays as it was.
    pub fn confirm(&mut self, thread: &Thread, settings: Option<&ide_thread::Capabilities>) {
        let (model, effort, mode) = confirmed(self.path.kind(), thread, settings);
        if model.is_some() {
            self.model = model;
        }
        if effort.is_some() {
            self.effort = effort;
        }
        if mode.is_some() {
            self.choices.mode = mode;
        }
    }

    /// The launch again, in the process that runs the session, whose processes start through `supervisor`; the own
    /// agent's tools read no diagnostics and know no editor.
    pub fn into_launch(self, supervisor: &ide_process::Supervisor) -> Result<Launch, LaunchError> {
        self.rebuild(
            supervisor,
            #[cfg(feature = "own-agent")]
            None,
            #[cfg(feature = "own-agent")]
            None,
        )
    }

    /// The same, with the own agent's tools reading the language servers' diagnostics from `diagnostics` and asking
    /// `buffers` for an editor's unsaved changes before they write a file.
    #[cfg(feature = "own-agent")]
    pub fn into_launch_with(
        self,
        supervisor: &ide_process::Supervisor,
        diagnostics: std::sync::Arc<dyn ide_agent::Diagnostics>,
        buffers: std::sync::Arc<dyn ide_agent::Buffers>,
    ) -> Result<Launch, LaunchError> {
        self.rebuild(supervisor, Some(diagnostics), Some(buffers))
    }

    fn rebuild(
        self,
        supervisor: &ide_process::Supervisor,
        #[cfg(feature = "own-agent")] diagnostics: Option<std::sync::Arc<dyn ide_agent::Diagnostics>>,
        #[cfg(feature = "own-agent")] buffers: Option<std::sync::Arc<dyn ide_agent::Buffers>>,
    ) -> Result<Launch, LaunchError> {
        let path = match self.path {
            PortablePath::Claude {
                program,
                remote_control,
                rewind,
            } => AgentPath::Claude {
                program,
                remote_control,
                rewind,
            },
            PortablePath::Codex { program, shared } => AgentPath::Codex {
                program,
                version: None,
                shared,
            },
            PortablePath::OpenCode { program } => AgentPath::OpenCode { program, version: None },
            PortablePath::Acp(launch) => AgentPath::Acp(Box::new(launch.into_launch())),
            #[cfg(feature = "own-agent")]
            PortablePath::Own { config, stored } => {
                let wording = std::sync::Arc::new(ide_agent::words::Words);
                let config = config
                    .into_config(supervisor.clone(), wording, diagnostics, buffers)
                    .map_err(|error| LaunchError::Start(error.to_string()))?;
                match stored {
                    Some(stored) => AgentPath::OwnStored(Box::new(config), stored),
                    None => AgentPath::Own(Box::new(config)),
                }
            }
        };
        #[cfg(feature = "checkpoints")]
        let git = self
            .checkpoints
            .then(|| ide_git::Git::new(supervisor, self.env.clone()));
        #[cfg(not(feature = "checkpoints"))]
        let _ = supervisor;
        let mut launch = Launch::new(path, self.folder, self.env, self.choices);
        launch.model = self.model;
        launch.effort = self.effort;
        launch.resume = self.resume;
        launch.session_id = self.session_id;
        launch.thread = self.thread;
        launch.trusted = self.trusted;
        launch.record_traffic = self.record_traffic;
        launch.tools = self.tools;
        launch.there = self
            .there
            .map(|(here, there)| ide_remote::path_map::PathMap::new(here, there));
        #[cfg(feature = "checkpoints")]
        {
            launch.git = git;
        }
        Ok(launch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_claude_launch_crosses_and_a_scripted_one_stays() {
        let mut launch = Launch::new(
            AgentPath::claude("/bin/claude"),
            "/tmp/work",
            vec![("A".into(), "1".into())],
            UserChoices::default(),
        );
        launch.model = Some("opus".into());
        launch.trusted = true;
        let text = serde_json::to_string(&launch.portable().expect("Claude crosses")).expect("serializes");
        let mut kept: serde_json::Value = serde_json::from_str(&text).expect("JSON");
        assert_eq!(kept["env"], serde_json::json!([{"name": "A", "value": "1"}]));
        kept["env"] = serde_json::json!([["A", "1"]]);
        kept["there"] = serde_json::json!(["/mac", "/server"]);
        let older: PortableLaunch = serde_json::from_value(kept).expect("a launch kept by an older version");
        assert_eq!(
            (older.env, older.there),
            (vec![("A".into(), "1".into())], Some(("/mac".into(), "/server".into())))
        );
        let back: PortableLaunch = serde_json::from_str(&text).expect("reads back");
        let again = back.into_launch(&ide_process::Supervisor::new()).expect("rebuilds");
        assert!(
            matches!(again.path, AgentPath::Claude { ref program, .. } if program == std::path::Path::new("/bin/claude"))
        );
        assert_eq!(again.model.as_deref(), Some("opus"));
        assert!(again.trusted);
        assert_eq!(again.env, [("A".to_string(), "1".to_string())]);
        let scripted = Launch::new(
            AgentPath::Scripted(crate::Script::new(Vec::new())),
            "/tmp",
            Vec::new(),
            UserChoices::default(),
        );
        assert!(scripted.portable().is_none());
    }

    #[test]
    fn a_confirmed_change_of_model_effort_and_mode_is_kept_for_the_next_start() {
        let mut launch = Launch::new(
            AgentPath::claude("/bin/claude"),
            "/tmp/work",
            Vec::new(),
            UserChoices::default(),
        );
        launch.model = Some("sonnet".into());
        let mut portable = launch.portable().expect("Claude crosses");
        let mut thread = Thread::new(ide_thread::ThreadId::from("t"), "claude", "/tmp/work");
        portable.confirm(&thread, None);
        assert_eq!(
            portable.model.as_deref(),
            Some("sonnet"),
            "nothing confirmed, nothing changes"
        );
        thread.apply(ide_thread::Update::Model("opus".into()));
        thread.apply(ide_thread::Update::Effort(Some("high".into())));
        thread.apply(ide_thread::Update::Mode("acceptEdits".into()));
        portable.confirm(&thread, None);
        assert_eq!(portable.model.as_deref(), Some("opus"));
        assert_eq!(portable.effort.as_deref(), Some("high"));
        assert_eq!(portable.choices.mode.as_deref(), Some("acceptEdits"));
        let again = portable.into_launch(&ide_process::Supervisor::new()).expect("rebuilds");
        assert_eq!(again.model.as_deref(), Some("opus"));
        assert_eq!(again.choices.mode.as_deref(), Some("acceptEdits"));
    }

    #[test]
    fn an_acp_launch_crosses_with_the_servers_the_app_resolved() {
        let mut acp = ide_acp::Launch::new(
            "someone",
            "Someone",
            "/bin/agent",
            vec!["--acp".into()],
            Vec::new(),
            "/w",
        );
        acp.trusted = true;
        acp.resume = Some("s1".into());
        acp.mcp_servers = vec![ide_acp::mcp::McpServerSpec {
            name: "docs".into(),
            transport: ide_acp::mcp::McpTransport::Http,
            command: String::new(),
            args: Vec::new(),
            url: "http://127.0.0.1:9/mcp".into(),
            env: Vec::new(),
            headers: vec![("Authorization".into(), "Bearer x".into())],
            origin: ide_acp::mcp::McpOrigin::User,
            enabled: true,
        }];
        let expected = acp.clone();
        let mut launch = Launch::new(AgentPath::Acp(Box::new(acp)), "/w", Vec::new(), UserChoices::default());
        launch.trusted = true;
        let text = serde_json::to_string(&launch.portable().expect("an ACP agent crosses")).expect("serializes");
        let back: PortableLaunch = serde_json::from_str(&text).expect("reads back");
        let again = back.into_launch(&ide_process::Supervisor::new()).expect("rebuilds");
        let AgentPath::Acp(acp) = again.path else {
            panic!("an ACP agent stays one");
        };
        assert_eq!(*acp, expected);
    }

    #[test]
    fn an_acp_launch_on_another_machine_stays() {
        let mut acp = ide_acp::Launch::new("someone", "Someone", "/bin/agent", Vec::new(), Vec::new(), "/w");
        acp.there = Some(ide_remote::path_map::PathMap::new("/w", "/srv/w"));
        let launch = Launch::new(AgentPath::Acp(Box::new(acp)), "/w", Vec::new(), UserChoices::default());
        assert!(launch.portable().is_none());
    }

    #[cfg(feature = "own-agent")]
    #[test]
    fn the_own_agent_crosses_with_its_stored_conversation_and_fails_without_its_folder() {
        let root = ide_core::testing::scratch("portable-own");
        let http = ide_agent::Http::new();
        let endpoint =
            ide_agent::Endpoint::new("local", ide_agent::ProviderKind::Ollama, "Local", "http://127.0.0.1:1");
        let workspace = ide_agent::Workspace::new(&root, Vec::new(), ide_process::Supervisor::new(), http.clone())
            .expect("the folder");
        let config = ide_agent::Config {
            thread: ide_thread::ThreadId::from("t1"),
            provider: ide_agent::Provider::new(endpoint, None, http),
            model: "llama".into(),
            effort: None,
            workspace,
            policy: ide_agent::Policy::order(true),
            prices: ide_agent::PriceTable::default(),
            listed_price: None,
            context_size: None,
            max_tokens: None,
            store: None,
            wording: std::sync::Arc::new(ide_agent::Plain),
        };
        let path = AgentPath::OwnStored(Box::new(config), Box::default());
        let launch = Launch::new(path, &root, Vec::new(), UserChoices::default());
        let text = serde_json::to_string(&launch.portable().expect("the own agent crosses")).expect("serializes");
        let back: PortableLaunch = serde_json::from_str(&text).expect("reads back");
        let again = back
            .clone()
            .into_launch(&ide_process::Supervisor::new())
            .expect("rebuilds");
        assert!(matches!(again.path, AgentPath::OwnStored(ref config, _) if config.model == "llama"));
        std::fs::remove_dir_all(&root).expect("the folder goes");
        assert!(matches!(
            back.into_launch(&ide_process::Supervisor::new()),
            Err(LaunchError::Start(_))
        ));
    }

    #[test]
    fn a_remote_workspaces_launch_works_in_the_folder_there_with_the_programs_found_there() {
        let map = ide_remote::path_map::PathMap::new("/copies/app", "/srv/app");
        let mut launch = Launch::new(
            AgentPath::claude("/copies/.bin/claude"),
            "/copies/app",
            vec![
                ("PATH".into(), "/copies/.bin:/usr/bin".into()),
                ("CLAUDE_CODE_USE_BEDROCK".into(), "1".into()),
                ("ANTHROPIC_API_KEY".into(), "secret".into()),
            ],
            UserChoices::default(),
        );
        launch.resume = Some("s1".into());
        let mut portable = launch
            .portable_there(&map)
            .expect("Claude crosses to the machine there");
        assert_eq!(portable.folder, std::path::Path::new("/srv/app"));
        assert_eq!(portable.env, [("CLAUDE_CODE_USE_BEDROCK".to_string(), "1".to_string())]);
        assert!(
            matches!(&portable.path, PortablePath::Claude { program, .. } if program == std::path::Path::new("claude"))
        );
        let bin = ide_core::testing::scratch("portable-there-bin");
        let claude = bin.join("claude");
        std::fs::write(&claude, "#!/bin/sh\n").expect("writes");
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).expect("executable");
        let login = vec![
            ("PATH".to_string(), bin.display().to_string()),
            ("HOME".to_string(), "/home/dev".to_string()),
        ];
        let text = serde_json::to_string(&portable).expect("serializes");
        portable = serde_json::from_str(&text).expect("reads back");
        portable.settle(&login);
        assert!(matches!(&portable.path, PortablePath::Claude { program, .. } if *program == claude));
        assert!(portable.env.contains(&("HOME".to_string(), "/home/dev".to_string())));
        assert!(
            portable
                .env
                .contains(&("CLAUDE_CODE_USE_BEDROCK".to_string(), "1".to_string()))
        );
        let again = portable.into_launch(&ide_process::Supervisor::new()).expect("rebuilds");
        let there = again.there.expect("the client's paths");
        assert_eq!(
            there.to_there(std::path::Path::new("/copies/app/src/a.rs")).as_deref(),
            Some(std::path::Path::new("/srv/app/src/a.rs"))
        );
        assert_eq!(again.resume.as_deref(), Some("s1"));
    }

    #[test]
    fn a_launch_outside_the_remote_folder_does_not_cross_there_and_a_local_one_settles_unchanged() {
        let map = ide_remote::path_map::PathMap::new("/copies/app", "/srv/app");
        let elsewhere = Launch::new(
            AgentPath::claude("/bin/claude"),
            "/other",
            Vec::new(),
            UserChoices::default(),
        );
        assert!(elsewhere.portable_there(&map).is_none());
        let mut local = elsewhere.portable().expect("crosses to this Mac's server");
        local.settle(&[("PATH".to_string(), "/nowhere".to_string())]);
        assert!(local.env.is_empty());
        assert!(
            matches!(&local.path, PortablePath::Claude { program, .. } if program == std::path::Path::new("/bin/claude"))
        );
    }
}
