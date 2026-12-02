//! OpenCode through its own v2 HTTP API (E147, "SDK first, ACP as fallback"): the OpenCode choice starts
//! `opencode serve` when the installed OpenCode is a release this build speaks (`ide_opencode::TESTED` or newer), and
//! `opencode acp` otherwise. Its agents show as modes and its models and their variants as the composer's choices,
//! as an ACP agent's do.

use std::path::Path;

#[cfg(not(feature = "selftest"))]
use ide_process::Supervisor;
use ide_session::{AgentPath, Launch, LaunchError, UserChoices};
use ide_thread::Thread;
use splat_i18n::{t, tf};

use crate::driven::Driven;
use crate::source::Problem;
use crate::tab::AgentTab;

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::set_test_opencode;

/// The id of the preset whose agent OpenCode is.
pub(crate) const PRESET: &str = "opencode";

/// How the OpenCode choice starts: its server when the program the preset finds speaks the v2 API; none to take
/// `opencode acp`. This runs `opencode --version`, so it runs off the main thread.
pub(crate) fn launch_for(
    agent: &crate::acp::AcpAgent,
    env: &[(String, String)],
    cwd: &Path,
) -> Option<ide_opencode::Launch> {
    if agent.id != PRESET {
        return None;
    }
    #[cfg(feature = "selftest")]
    {
        let _ = env;
        selftest_probe::test_launch(cwd)
    }
    #[cfg(not(feature = "selftest"))]
    {
        let program = crate::acp::launch_of(agent, env, cwd)?.program;
        let version = ide_opencode::version::probe(Supervisor::global(), &program, env).ok()?;
        let mut launch = ide_opencode::Launch::new(program, env.to_vec(), cwd);
        launch.version = Some(version);
        Some(launch)
    }
}

/// `error` in the user's words.
pub(crate) fn explained(error: &ide_opencode::SessionError) -> String {
    match error {
        ide_opencode::SessionError::SignIn => {
            t("OpenCode hat noch kein Modell. Verbinde einen Anbieter mit „opencode auth login“ im Terminal.")
                .to_string()
        }
        ide_opencode::SessionError::Unsupported { tested, .. } => {
            tf("Diese Version von OpenCode ist älter als {}.", &[&tested.to_string()])
        }
        other => tf("OpenCode: {}", &[&other.to_string()]),
    }
}

/// Why the OpenCode session did not start, as `explained` words OpenCode's own error.
fn start_problem(error: LaunchError) -> String {
    match error {
        LaunchError::NotFound(program) => explained(&ide_opencode::SessionError::NotFound(program)),
        LaunchError::Start(why) => tf("OpenCode: {}", &[&why]),
        other => tf("OpenCode: {}", &[&other.to_string()]),
    }
}

impl AgentTab {
    /// Starts OpenCode's server as `launch` says for `thread` in the app's registry, continuing the thread's OpenCode
    /// session where it has one; the registry takes the checkpoint before each message with `git` (I6).
    pub(crate) fn launch_opencode(&self, launch: ide_opencode::Launch, thread: Thread, git: Option<ide_git::Git>) {
        let resume = self.sdk_resume(&thread);
        let Some(sessions) = self.sessions.clone() else {
            return self.start_failed(Problem::Start(start_problem(LaunchError::Start(String::new()))));
        };
        let path = AgentPath::OpenCode {
            program: launch.program,
            version: launch.version,
        };
        let mut start = Launch::new(path, launch.cwd, launch.env, UserChoices::default());
        start.trusted = self
            .controller()
            .is_some_and(|controller| ide_ui_common::workspace_host::Trust::is_trusted(&controller));
        start.resume = resume;
        start.thread = Some(thread);
        start.git = git;
        match Driven::start(&sessions, start) {
            Ok((driven, first)) => {
                self.run_session(driven);
                if let Some(first) = first {
                    self.absorb(first.thread, &[ide_thread::Change::Cleared]);
                }
            }
            Err(error) => self.start_failed(Problem::Start(start_problem(error))),
        }
    }
}
