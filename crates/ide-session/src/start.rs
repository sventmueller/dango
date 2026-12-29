//! Starting a session on each path with the user's choices, as the agent tab makes them, and the workspace's trust
//! (E22): an untrusted workspace starts every path without the project's configuration, hooks and MCP servers. With
//! the feature `orders`, a work order's bounds replace the user's choices in the path's own terms (E173), and a path
//! that cannot hold them is refused before anything starts (C48, C59, C72).

#[cfg(feature = "orders")]
pub(crate) mod order;

use std::sync::Arc;

use ide_core::explain::Explain;
use ide_process::Supervisor;
use ide_thread::{Thread, ThreadId};

use crate::backend::Backend;
use crate::inbox::Inbox;
use crate::launch::{AgentPath, Common, Launch, LaunchError};

/// The program of `path` where `folder` is a remote workspace's and the program is not one of its stand-ins: it would
/// run on this Mac instead of the other machine.
fn remote_program_elsewhere(path: &AgentPath, folder: &std::path::Path) -> Option<std::path::PathBuf> {
    let bin = ide_remote::registry::bin_for(folder)?;
    let program = match path {
        AgentPath::Claude { program, .. } | AgentPath::Codex { program, .. } | AgentPath::OpenCode { program, .. } => {
            program.clone()
        }
        AgentPath::Acp(launch) => launch.program.clone(),
        #[cfg(feature = "own-agent")]
        AgentPath::Own(_) | AgentPath::OwnStored(..) => return None,
        #[cfg(feature = "orders")]
        AgentPath::Turns(_) => return None,
        #[cfg(any(test, feature = "selftest"))]
        AgentPath::Scripted(_) | AgentPath::Replay(_) => return None,
    };
    (!program.starts_with(&bin)).then_some(program)
}

pub(crate) fn start(launch: Launch, supervisor: &Supervisor, inbox: &Arc<Inbox>) -> Result<Backend, LaunchError> {
    let Launch {
        path,
        folder,
        env,
        model,
        effort,
        resume,
        session_id,
        thread,
        trusted,
        choices,
        there,
        record_traffic,
        tools,
        #[cfg(feature = "checkpoints")]
            git: _,
        #[cfg(feature = "orders")]
        order,
    } = launch;
    #[cfg(feature = "orders")]
    order::in_worktree(order.as_ref(), &folder)?;
    if let Some(program) = remote_program_elsewhere(&path, &folder) {
        return Err(LaunchError::NotFound(program));
    }
    let thread = thread.map_or_else(|| Thread::new(ThreadId::new(), agent_id(&path), &folder), taken_over);
    let ordered = {
        #[cfg(feature = "orders")]
        let ordered = order.is_some();
        #[cfg(not(feature = "orders"))]
        let ordered = false;
        ordered
    };
    // The agent runs on another machine then, where the program is not.
    let remote = ide_remote::registry::bin_for(&folder).is_some();
    let common = Common {
        tools: tools.filter(|_| trusted && !ordered && !remote),
        there: there.or_else(|| ide_remote::registry::path_map(&folder)),
        folder,
        env,
        model,
        effort,
        resume,
        session_id,
        thread,
        trusted,
        choices,
        record_traffic,
        #[cfg(feature = "orders")]
        order,
    };
    match path {
        AgentPath::Claude {
            program,
            remote_control,
            rewind,
        } => claude(program, (remote_control, rewind), common, supervisor, inbox),
        AgentPath::Codex {
            program,
            version,
            shared,
        } => codex(program, version, shared, common, supervisor, inbox),
        AgentPath::OpenCode { program, version } => opencode(program, version, common, supervisor, inbox),
        AgentPath::Acp(launch) => acp(*launch, common, supervisor, inbox),
        #[cfg(feature = "own-agent")]
        AgentPath::Own(config) => own(*config, None, common, inbox),
        #[cfg(feature = "own-agent")]
        AgentPath::OwnStored(config, stored) => own(*config, Some(*stored), common, inbox),
        #[cfg(feature = "orders")]
        AgentPath::Turns(turns) => Ok(Backend::new(crate::turns::Session::start(
            turns,
            common.thread,
            inbox.sink(),
        ))),
        #[cfg(any(test, feature = "selftest"))]
        AgentPath::Scripted(script) => Ok(Backend::new(crate::script::Session::start(
            script,
            common.folder,
            common.thread,
            inbox.sink(),
        ))),
        #[cfg(any(test, feature = "selftest"))]
        AgentPath::Replay(replay) => Ok(Backend::new(crate::backend::Replaying(std::cell::RefCell::new(
            *replay,
        )))),
    }
}

/// `thread` for a new agent, which answers for nothing an earlier one left running or waiting: a request of that one
/// could never be answered.
fn taken_over(mut thread: Thread) -> Thread {
    let ended = thread.unfinished(std::time::SystemTime::now());
    thread.apply_all(ended);
    thread
}

/// Starts the own agent, going on with `stored` where there is one, within an order's bounds where it works on one.
#[cfg(feature = "own-agent")]
fn own(
    config: ide_agent::Config,
    stored: Option<ide_agent::store::Stored>,
    common: Common,
    inbox: &Arc<Inbox>,
) -> Result<Backend, LaunchError> {
    #[cfg(feature = "orders")]
    let config = {
        let mut config = config;
        order::own(&mut config, &common)?;
        config
    };
    crate::own_agent::start(config, stored, common, inbox)
}

/// The agent a new thread names, as the agent tab names it for the same path.
fn agent_id(path: &AgentPath) -> String {
    match path {
        AgentPath::Claude { .. } => ide_claude::AGENT.into(),
        AgentPath::Codex { .. } => ide_codex::AGENT.into(),
        AgentPath::OpenCode { .. } => ide_opencode::AGENT.into(),
        AgentPath::Acp(launch) => launch.agent.clone(),
        #[cfg(feature = "own-agent")]
        AgentPath::Own(_) | AgentPath::OwnStored(..) => ide_agent::session::AGENT_ID.into(),
        #[cfg(feature = "orders")]
        AgentPath::Turns(turns) => turns.agent().to_owned(),
        #[cfg(any(test, feature = "selftest"))]
        AgentPath::Scripted(_) => "script".into(),
        #[cfg(any(test, feature = "selftest"))]
        AgentPath::Replay(_) => ide_claude::AGENT.into(),
    }
}

/// How long a shell command of a user's Claude session runs in the foreground before it moves to the background.
const BACKGROUND_AFTER: std::time::Duration = std::time::Duration::from_secs(10);

fn claude_launch(
    program: std::path::PathBuf,
    (remote_control, rewind): (Option<bool>, Option<ide_thread::Rewind>),
    common: &mut Common,
) -> ide_claude::Launch {
    let mut launch = ide_claude::Launch::new(program, std::mem::take(&mut common.env), &common.folder);
    launch.model = common.model.take();
    launch.effort = common.effort.take();
    launch.resume = common.resume.take();
    launch.session_id = common.session_id.take();
    launch.remote_control = remote_control;
    if let (Some(rewind), Some(session)) = (rewind, launch.resume.clone()) {
        launch.rewind(&session, &rewind);
    }
    launch.permission_mode = Some(common.choices.mode.clone().unwrap_or_else(|| "default".into()));
    launch.sandbox = common.choices.sandbox;
    launch.allow_bypass = true;
    launch.file_checkpoints = true;
    launch.background_after = Some(BACKGROUND_AFTER);
    launch.trusted = common.trusted;
    launch.there = common.there.clone();
    launch.record_traffic = common
        .record_traffic
        .then(|| ide_core::logs_dir().join(ide_claude::record::FOLDER));
    if let Some(tools) = &common.tools {
        tools.hand_to_claude(&mut launch);
    }
    launch
}

fn claude(
    program: std::path::PathBuf,
    claude: (Option<bool>, Option<ide_thread::Rewind>),
    mut common: Common,
    supervisor: &Supervisor,
    inbox: &Arc<Inbox>,
) -> Result<Backend, LaunchError> {
    #[cfg_attr(
        not(feature = "orders"),
        expect(unused_mut, reason = "only an order bounds the launch")
    )]
    let mut launch = claude_launch(program, claude, &mut common);
    #[cfg(feature = "orders")]
    order::claude(&mut launch, &common)?;
    ide_claude::Session::start(supervisor, &launch, common.thread, inbox.sink())
        .map(Backend::new)
        .map_err(|error| match error {
            ide_claude::SessionError::NotFound(program) => LaunchError::NotFound(program),
            other => LaunchError::Start(other.to_string()),
        })
}

fn codex(
    program: std::path::PathBuf,
    version: Option<ide_codex::Version>,
    shared: bool,
    common: Common,
    supervisor: &Supervisor,
    inbox: &Arc<Inbox>,
) -> Result<Backend, LaunchError> {
    let mut launch = ide_codex::Launch::new(program, common.env, &common.folder);
    launch.version = version;
    launch.model = common.model;
    launch.effort = common.effort;
    launch.resume = common.resume;
    launch.trusted = common.trusted;
    launch.shared = shared;
    launch.there = common.there.clone();
    if let Some(mode) = ide_codex::MODES
        .iter()
        .find(|m| Some(m.id) == common.choices.mode.as_deref())
    {
        launch.approval = Some(mode.approval);
        launch.sandbox = Some(mode.sandbox);
    }
    if let Some(tools) = &common.tools {
        tools.hand_to_codex(&mut launch);
    }
    #[cfg(feature = "orders")]
    order::codex(&mut launch, common.order.as_ref())?;
    ide_codex::Session::start(supervisor, launch, common.thread, inbox.sink())
        .map(Backend::new)
        .map_err(|error| match error {
            ide_codex::SessionError::NotFound(program) => LaunchError::NotFound(program),
            other => LaunchError::Start(other.to_string()),
        })
}

fn opencode(
    program: std::path::PathBuf,
    version: Option<ide_opencode::Version>,
    common: Common,
    supervisor: &Supervisor,
    inbox: &Arc<Inbox>,
) -> Result<Backend, LaunchError> {
    #[cfg(feature = "orders")]
    order::refuse(crate::PathKind::OpenCode, &common)?;
    let mut launch = ide_opencode::Launch::new(program, common.env, &common.folder);
    launch.version = version;
    launch.model = common.model;
    launch.resume = common.resume;
    launch.agent = common.choices.mode;
    if let Some(freedom) = common.choices.freedom {
        launch.asks = freedom.opencode_asks();
        if freedom == crate::Freedom::Plan {
            launch.agent = Some("plan".into());
        }
    }
    launch.trusted = common.trusted;
    if let Some(tools) = common.tools {
        let mut command = vec![tools.program.to_string_lossy().into_owned()];
        command.extend(tools.args);
        launch.tools = Some(ide_opencode::Tools {
            name: tools.name,
            command,
            asked: tools.asked,
        });
    }
    ide_opencode::Session::start(supervisor, launch, common.thread, inbox.sink())
        .map(Backend::new)
        .map_err(|error| match error {
            ide_opencode::SessionError::NotFound(program) => LaunchError::NotFound(program),
            other => LaunchError::Start(other.to_string()),
        })
}

fn acp(
    mut launch: ide_acp::Launch,
    common: Common,
    supervisor: &Supervisor,
    inbox: &Arc<Inbox>,
) -> Result<Backend, LaunchError> {
    #[cfg(feature = "orders")]
    order::refuse(crate::PathKind::Acp, &common)?;
    launch.there = common.there.clone();
    if ide_remote::registry::bin_for(&common.folder).is_some() {
        launch.mcp_servers.clear();
    }
    if let Some(tools) = &common.tools {
        launch.mcp_servers.retain(|server| server.name != tools.name);
        launch.mcp_servers.push(tools.for_acp());
        if let Some(known) = &tools.known {
            launch = launch.told(known);
        }
    }
    if let Some(freedom) = common.choices.freedom {
        let modes = freedom.modes_of(&launch.agent).into_iter();
        launch.modes = modes.map(str::to_owned).collect();
    } else if launch.agent == crate::agents::CLAUDE_ACP {
        launch.modes = crate::choices::claude_mode_over_acp(common.choices.mode.as_deref());
    }
    launch.cwd = common.folder;
    launch.trusted = common.trusted;
    if common.resume.is_some() {
        launch.resume = common.resume;
    }
    ide_acp::Session::start(supervisor, launch, common.thread, inbox.sink())
        .map(Backend::new)
        .map_err(|error| match error {
            ide_acp::SessionError::NotFound(program) => LaunchError::NotFound(program),
            ide_acp::SessionError::NotStarted(why) => LaunchError::Start(why.to_string()),
            error @ ide_acp::SessionError::Own(ide_acp::AcpError::Untrusted(_)) => {
                LaunchError::Untrusted(error.explain())
            }
            other => LaunchError::Start(other.to_string()),
        })
}

#[cfg(test)]
mod tests {
    use ide_thread::{EntryKind, Lane, PlanApproval, RequestState, Status, Update};

    use super::*;
    use crate::launch::UserChoices;

    fn common(trusted: bool) -> Common {
        Common {
            folder: "/work".into(),
            env: Vec::new(),
            model: None,
            effort: None,
            resume: None,
            session_id: None,
            thread: Thread::new(ThreadId::from("t"), "claude", "/work"),
            trusted,
            choices: UserChoices {
                mode: Some("acceptEdits".into()),
                sandbox: false,
                freedom: None,
            },
            there: None,
            record_traffic: false,
            tools: None,
            #[cfg(feature = "orders")]
            order: None,
        }
    }

    #[test]
    fn a_request_an_earlier_agent_left_waits_no_more_for_the_next_one() {
        let mut thread = Thread::new(ThreadId::from("t"), "claude", "/work");
        thread.apply_all([
            Update::Put {
                lane: Lane::Main,
                key: Some("perm:r1".into()),
                at: std::time::SystemTime::UNIX_EPOCH,
                entry: EntryKind::PlanApproval(PlanApproval {
                    request_id: Some("r1".into()),
                    tool_call: String::new(),
                    plan: "Plan".into(),
                    state: RequestState::Pending,
                    answered_by: None,
                }),
            },
            Update::Status(Status::RequiresAction),
        ]);
        assert_eq!(thread.pending_requests().len(), 1);
        let thread = taken_over(thread);
        assert!(thread.pending_requests().is_empty());
        assert_eq!(thread.status(), Status::Idle);
    }

    #[test]
    fn claude_takes_the_users_mode_and_the_workspaces_trust() {
        let launch = claude_launch("/bin/claude".into(), (None, None), &mut common(false));
        assert_eq!(launch.permission_mode.as_deref(), Some("acceptEdits"));
        assert!(!launch.trusted);
        assert!(claude_launch("/bin/claude".into(), (None, None), &mut common(true)).trusted);
    }
}
