//! Finding how a tab's agent starts, off the main thread, before the registry starts it: Claude's own CLI, Codex
//! and OpenCode over their own protocols when the installed release is one this build speaks ("SDK first, ACP as
//! fallback"), else an agent over ACP, its program on the PATH outside the workspace (E22) or the version the app
//! installed; what a start that failed says.

use std::path::{Path, PathBuf};

#[cfg(not(feature = "selftest"))]
use ide_acp::register;
use ide_core::explain::Explain;
#[cfg(not(feature = "selftest"))]
use ide_process::Supervisor;
use ide_process::tool;
use ide_thread::Thread;
use splat_i18n::tf;

pub use crate::agents::find_claude;
use crate::agents::{AcpAgent, Agent};
use crate::install::Availability;
pub use crate::install::launch_of;
use crate::launch::{AgentPath, Launch, LaunchError, UserChoices};
use crate::path::PathKind;

/// The names of the MCP servers the configuration of the Codex at `program` starts, which a work order switches off
/// by name, or why they could not be listed; this waits for Codex, so it runs off the main thread.
#[cfg(feature = "orders")]
pub fn codex_mcp_servers(program: &Path, env: &[(String, String)]) -> Result<Vec<String>, ide_codex::SessionError> {
    ide_codex::order::mcp_servers(ide_process::Supervisor::global(), program, env)
}

/// How the Codex choice starts in `cwd` with the login shell's `env`: the app-server when an installed Codex outside
/// `cwd` speaks its protocol; none to take the ACP adapter. This runs Codex, so it runs off the main thread.
pub(crate) fn codex_launch(env: &[(String, String)], cwd: &Path) -> Option<ide_codex::Launch> {
    #[cfg(feature = "selftest")]
    {
        let _ = env;
        crate::stand_in::test_codex(cwd)
    }
    #[cfg(not(feature = "selftest"))]
    {
        let program = tool::which_outside("codex", tool::var(env, "PATH"), cwd)?;
        let version = ide_codex::version::probe(Supervisor::global(), &program, env)
            .inspect_err(|error| {
                ide_core::diag::report("asking Codex for its version; its ACP adapter runs instead", error)
            })
            .ok()?;
        let mut launch = ide_codex::Launch::new(program, env.to_vec(), cwd);
        launch.version = Some(version);
        Some(launch)
    }
}

/// How the OpenCode choice starts: its server when the program the preset finds on the PATH outside `cwd` speaks the
/// v2 API; none to take `opencode acp`. This runs `opencode --version`, so it runs off the main thread.
fn opencode_launch(env: &[(String, String)], cwd: &Path) -> Option<ide_opencode::Launch> {
    // On another machine OpenCode's server would need a port forwarded and its password there; ACP needs neither.
    if ide_remote::registry::bin_for(cwd).is_some() {
        return None;
    }
    #[cfg(feature = "selftest")]
    {
        let _ = env;
        crate::stand_in::test_opencode(cwd)
    }
    #[cfg(not(feature = "selftest"))]
    {
        let installs = crate::install::installs();
        let program = register::preset(crate::agents::OPENCODE_PRESET)?.program(env, cwd, &installs)?;
        let version = ide_opencode::version::probe(Supervisor::global(), &program, env)
            .inspect_err(|error| {
                ide_core::diag::report("asking OpenCode for its version; it runs over ACP instead", error)
            })
            .ok()?;
        let mut launch = ide_opencode::Launch::new(program, env.to_vec(), cwd);
        launch.version = Some(version);
        Some(launch)
    }
}

/// How the installed program of Codex or OpenCode stands with the protocol of its own this build speaks, which
/// decides whether a session needs ACP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnProtocol {
    /// The program is not there.
    Missing,
    Spoken,
    /// The program is there, but older than the release `needed` or without a readable version.
    Refused {
        needed: String,
    },
}

impl OwnProtocol {
    /// How Codex stands on this Mac with the login shell's `env`; this runs Codex, so it runs off the main thread.
    pub fn of_codex(env: &[(String, String)]) -> OwnProtocol {
        let home = ide_core::home();
        let there = there(|| tool::which_outside("codex", tool::var(env, "PATH"), &home));
        OwnProtocol::of(there, codex_launch(env, &home).is_some(), ide_codex::TESTED)
    }

    /// How OpenCode stands on this Mac with the login shell's `env`; this runs OpenCode, so it runs off the main
    /// thread.
    pub fn of_opencode(env: &[(String, String)]) -> OwnProtocol {
        let home = ide_core::home();
        let there = there(|| {
            ide_acp::register::preset(crate::agents::OPENCODE_PRESET)?.program(env, &home, &crate::install::installs())
        });
        OwnProtocol::of(there, opencode_launch(env, &home).is_some(), ide_opencode::TESTED)
    }

    fn of(there: bool, spoken: bool, needed: ide_agent_core::Version) -> OwnProtocol {
        match (spoken, there) {
            (true, _) => OwnProtocol::Spoken,
            (false, true) => OwnProtocol::Refused {
                needed: needed.to_string(),
            },
            (false, false) => OwnProtocol::Missing,
        }
    }
}

/// Whether `find` finds a program; never in the self-test, where only the stand-ins count.
fn there(find: impl FnOnce() -> Option<PathBuf>) -> bool {
    !cfg!(feature = "selftest") && find().is_some()
}

/// The program `agent` starts with in `cwd`, as its session would find it; none when it is missing.
pub fn acp_program(agent: &AcpAgent, env: &[(String, String)], cwd: &Path, trusted: bool) -> Option<PathBuf> {
    launch_of(agent, env, cwd, trusted).map(|launch| launch.program)
}

/// How Claude starts over ACP in `cwd`, where its own CLI is missing from the login shell's `env`; none while the CLI
/// is there or the adapter is not.
pub fn claude_over_acp(env: &[(String, String)], cwd: &Path, trusted: bool) -> Option<ide_acp::Launch> {
    if find_claude(env).is_some_and(|program| !tool::lies_in(&program, cwd)) {
        return None;
    }
    launch_of(&AcpAgent::find(crate::agents::CLAUDE_ACP)?, env, cwd, trusted)
}

/// Prepares a trusted local launch to join the daemon when Codex's saved setting enables Remote Control.
fn share(launch: &mut ide_codex::Launch) {
    if ide_codex::remote::wanted(&launch.env) {
        match ide_codex::remote::ensure_daemon(ide_process::Supervisor::global(), &launch.program, &launch.env) {
            Ok(()) => launch.shared = true,
            Err(error) => ide_core::diag::report("starting Codex's shared server", error),
        }
    }
}

/// How an agent beside Claude starts, as `prepare` found it.
pub struct Prepared {
    way: Way,
    /// Whether the workspace was trusted when the launch was found.
    trusted: bool,
}

enum Way {
    Codex(ide_codex::Launch),
    OpenCode(ide_opencode::Launch),
    Acp(Box<ide_acp::Launch>),
}

/// Finds how `agent`, one beside Claude, starts with the login shell's environment `env` in the workspace `cwd`,
/// which the user trusts or not: Codex and OpenCode over their own protocols where the installed release speaks them,
/// else over ACP, with the project's MCP servers in a trusted workspace. Codex joins Remote Control unless the user's
/// last choice `remote` was off. Where it cannot start, what it would take, if anything is known. This runs the agents'
/// programs, so it runs off the main thread.
pub fn prepare(
    agent: &Agent,
    env: &[(String, String)],
    cwd: &Path,
    trusted: bool,
    remote: Option<bool>,
    mcp: &dyn crate::manage::McpStore,
) -> Result<Prepared, Option<Availability>> {
    let found = |way| Ok(Prepared { way, trusted });
    if matches!(agent, Agent::Codex)
        && let Some(mut launch) = codex_launch(env, cwd)
    {
        if trusted && remote != Some(false) && ide_remote::registry::bin_for(cwd).is_none() {
            share(&mut launch);
        }
        return found(Way::Codex(launch));
    }
    if matches!(agent, Agent::OpenCode)
        && let Some(launch) = opencode_launch(env, cwd)
    {
        return found(Way::OpenCode(launch));
    }
    let acp = agent.acp_agent();
    match acp.as_ref().and_then(|acp| launch_of(acp, env, cwd, trusted)) {
        Some(mut launch) => {
            if trusted {
                launch.mcp_servers = crate::manage::acp_mcp::at_start(mcp, cwd, env);
            }
            found(Way::Acp(Box::new(launch)))
        }
        None => Err(acp.map(|acp| crate::install::availability(&acp, env, cwd))),
    }
}

impl Prepared {
    pub fn kind(&self) -> PathKind {
        match self.way {
            Way::Codex(_) => PathKind::Codex,
            Way::OpenCode(_) => PathKind::OpenCode,
            Way::Acp(_) => PathKind::Acp,
        }
    }

    /// The same launch with `agent`'s sandbox switched on where `on`, for an agent over ACP.
    pub fn sandboxed(self, agent: &AcpAgent, on: bool) -> Prepared {
        let way = match self.way {
            Way::Acp(launch) if on => Way::Acp(Box::new((*launch).sandboxed(agent.sandbox()))),
            way @ (Way::Codex(_) | Way::OpenCode(_) | Way::Acp(_)) => way,
        };
        Prepared {
            way,
            trusted: self.trusted,
        }
    }

    /// The launch of the session for `thread`, continuing the agent's session `resume` where there is one; Codex and
    /// OpenCode with the workspace's trust as it is now, `trusted`, an agent over ACP as it was when it was found.
    pub fn launch(self, resume: Option<String>, thread: Thread, trusted: bool) -> Launch {
        let (path, cwd, env, trusted) = match self.way {
            Way::Codex(launch) => {
                let path = AgentPath::Codex {
                    program: launch.program,
                    version: launch.version,
                    shared: launch.shared,
                };
                (path, launch.cwd, launch.env, trusted)
            }
            Way::OpenCode(launch) => {
                let path = AgentPath::OpenCode {
                    program: launch.program,
                    version: launch.version,
                };
                (path, launch.cwd, launch.env, trusted)
            }
            Way::Acp(mut launch) => {
                launch.resume.clone_from(&resume);
                let (cwd, env) = (launch.cwd.clone(), launch.env.clone());
                (AgentPath::Acp(launch), cwd, env, self.trusted)
            }
        };
        let mut start = Launch::new(path, cwd, env, UserChoices::default());
        start.resume = resume;
        start.thread = Some(thread);
        start.trusted = trusted;
        start
    }
}

/// Why the session of the path `kind` did not start, in the words of the path's own error.
pub fn start_problem(kind: PathKind, error: LaunchError) -> String {
    match kind {
        PathKind::Codex => match error {
            LaunchError::NotFound(program) => ide_codex::SessionError::NotFound(program).explain(),
            LaunchError::Start(why) => tf("Codex: {}", &[&why]),
            other => tf("Codex: {}", &[&other.to_string()]),
        },
        PathKind::OpenCode => match error {
            LaunchError::NotFound(program) => ide_opencode::SessionError::NotFound(program).explain(),
            LaunchError::Start(why) => tf("OpenCode: {}", &[&why]),
            other => tf("OpenCode: {}", &[&other.to_string()]),
        },
        PathKind::Acp | PathKind::Claude | PathKind::Own | PathKind::Scripted | PathKind::Replay => match error {
            LaunchError::NotFound(program) => ide_acp::SessionError::NotFound(program).explain(),
            LaunchError::Start(why) => ide_acp::SessionError::NotStarted(why.into()).explain(),
            other => other.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_is_found_on_the_path_the_login_shell_gives() {
        let dir = ide_core::testing::scratch("find-claude");
        let exe = dir.join("claude");
        std::fs::write(&exe, "#!/bin/sh\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let env = vec![("PATH".to_string(), format!("/nonexistent:{}", dir.display()))];
        assert_eq!(find_claude(&env), Some(exe.clone()));
        let overridden = vec![
            ("PATH".to_string(), "/nonexistent".to_string()),
            ("PATH".to_string(), dir.display().to_string()),
        ];
        assert_eq!(
            find_claude(&overridden),
            Some(exe),
            "the last PATH of the list is the one a child sees"
        );
    }

    #[test]
    fn a_program_that_does_not_speak_its_protocol_names_the_release_it_takes() {
        let of = |there, spoken| OwnProtocol::of(there, spoken, ide_codex::TESTED);
        assert_eq!(of(true, true), OwnProtocol::Spoken);
        assert_eq!(of(false, false), OwnProtocol::Missing);
        let needed = ide_codex::TESTED.to_string();
        assert_eq!(of(true, false), OwnProtocol::Refused { needed });
    }

    #[test]
    fn a_start_that_failed_says_so_in_the_words_of_its_path() {
        let codex = start_problem(PathKind::Codex, LaunchError::Start("no socket".into()));
        assert_eq!(codex, "Codex: no socket");
        let opencode = start_problem(PathKind::OpenCode, LaunchError::Start("no port".into()));
        assert_eq!(opencode, "OpenCode: no port");
        let acp = start_problem(PathKind::Acp, LaunchError::Untrusted("not here".into()));
        assert_eq!(acp, "not here");
    }

    #[test]
    fn an_agent_over_acp_continues_the_session_it_is_given() {
        let launch = ide_acp::Launch::new("someone", "Someone", "/bin/agent", Vec::new(), Vec::new(), "/work");
        let prepared = Prepared {
            way: Way::Acp(Box::new(launch)),
            trusted: true,
        };
        assert_eq!(prepared.kind(), PathKind::Acp);
        let thread = Thread::new(ide_thread::ThreadId::from("t"), "someone", "/work");
        let start = prepared.launch(Some("s1".into()), thread, false);
        assert!(start.trusted, "an agent over ACP keeps the trust it was found with");
        assert_eq!(start.resume.as_deref(), Some("s1"));
        let AgentPath::Acp(acp) = start.path else {
            panic!("an agent over ACP")
        };
        assert_eq!(acp.resume.as_deref(), Some("s1"));
    }
}
