//! The agents a tab can run (E5): Claude through its own CLI, Codex and OpenCode over their own protocols where the
//! installed release speaks them, else their ACP adapter, and the agents over ACP the register knows or the app
//! installed; whether each one's program is on the login shell's PATH outside the workspace (E22), and which of them
//! new tabs offer.

use std::path::{Path, PathBuf};

use ide_acp::register::{self, PRESETS, Preset};
use ide_acp::{Effect, Sandbox};
use ide_core::LockIgnoringPoison;

/// The id Claude's threads name as their agent.
pub const CLAUDE: &str = ide_claude::AGENT;

/// The id the threads of Codex's own app-server name as their agent.
pub const CODEX: &str = ide_codex::AGENT;

/// The id of the preset whose agent Codex is.
pub const CODEX_PRESET: &str = "codex-acp";

/// The id of the preset whose agent OpenCode is.
pub const OPENCODE_PRESET: &str = "opencode";

/// The preset of Claude over ACP, which stands in where Claude's own CLI is missing or does not start; the menus do
/// not list it beside Claude.
pub const CLAUDE_ACP: &str = "claude-acp";

/// The `claude` executable on the login shell's PATH, else in the places its installers use.
pub fn find_claude(env: &[(String, String)]) -> Option<PathBuf> {
    #[cfg(feature = "selftest")]
    if crate::stand_in::in_selftest() {
        // A remote workspace's stand-in starts the stand-in the self-test puts on the machine there.
        let remote = ide_process::tool::which("claude", ide_process::tool::var(env, "PATH"))
            .filter(|found| ide_remote::registry::is_stand_in(found));
        return remote
            .or_else(crate::stand_in::test_program)
            .filter(|program| ide_process::tool::is_executable(program));
    }
    ide_process::tool::which("claude", ide_process::tool::var(env, "PATH")).or_else(|| {
        let home = ide_core::home();
        [
            home.join(".local/bin"),
            home.join(".claude/local"),
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
        ]
        .into_iter()
        .map(|dir| dir.join("claude"))
        .find(|candidate| ide_process::tool::is_executable(candidate))
    })
}

/// What switching an agent's sandbox on limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxEffect {
    None,
    /// Shell commands are sandboxed; the agent's own file tools are not.
    ShellCommands,
    /// Commands and edits may write only inside the project; the network is off.
    WorkspaceWrite,
    /// Writes are limited to the project; reading anywhere and the network stay open.
    ProjectWritesOnly,
}

/// An agent spoken to over ACP, as `ide_acp`'s register describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcpAgent {
    /// The register's id, which threads name as their agent.
    id: String,
    name: String,
    /// Its colour as `#RRGGBB`, where it has one.
    colour: Option<String>,
    sandbox: Sandbox,
    /// What its sandbox limits.
    effect: Effect,
}

impl AcpAgent {
    pub fn of_preset(preset: &Preset) -> AcpAgent {
        AcpAgent {
            id: preset.id.to_string(),
            name: preset.name.to_string(),
            colour: preset.colour.map(str::to_string),
            sandbox: preset.sandbox.clone(),
            effect: preset.effect,
        }
    }

    /// The agent with the register id `id`: one this build knows, else an entry of the registry last fetched.
    pub fn find(id: &str) -> Option<AcpAgent> {
        if let Some(preset) = register::preset(id) {
            return Some(AcpAgent::of_preset(preset));
        }
        let (register, _) = crate::installs::cached_register()?;
        let entry = register.entry(id)?;
        Some(AcpAgent::of_entry(entry))
    }

    /// The agent a registry entry describes, without a sandbox the app knows how to switch on.
    pub(crate) fn of_entry(entry: &ide_acp::Entry) -> AcpAgent {
        AcpAgent {
            id: entry.id.clone(),
            name: entry.name.clone(),
            colour: None,
            sandbox: Sandbox::Unavailable,
            effect: Effect::None,
        }
    }

    /// The agents of the registry last fetched that the app installed, beside the presets.
    pub fn installed_entries() -> Vec<AcpAgent> {
        let Some((register, _)) = crate::installs::cached_register() else {
            return Vec::new();
        };
        let installs = crate::installs::installs();
        register
            .entries
            .iter()
            .filter(|e| register::preset(&e.id).is_none() && installs.current(&e.id).is_some())
            .map(AcpAgent::of_entry)
            .collect()
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The agents of the menu that run only over ACP, in its order, those offered for new sessions: not Claude,
    /// Codex and OpenCode, which are agents of their own.
    pub fn presets() -> Vec<AcpAgent> {
        AcpAgent::known()
            .into_iter()
            .filter(|agent| Agent::Acp(agent.clone()).offered())
            .collect()
    }

    /// The agents of the "+" menu's presets in the register's order, offered for new sessions or not, each with the
    /// ACP agent that tells whether it can be installed: Codex and OpenCode run over their own protocols but stand
    /// among the presets, as their ACP adapters are their fallback.
    pub fn menu() -> Vec<(Agent, AcpAgent)> {
        PRESETS
            .iter()
            .filter(|p| p.id != CLAUDE_ACP)
            .map(|preset| {
                let acp = AcpAgent::of_preset(preset);
                let agent = match preset.id {
                    CODEX_PRESET => Agent::Codex,
                    OPENCODE_PRESET => Agent::OpenCode,
                    _ => Agent::Acp(acp.clone()),
                };
                (agent, acp)
            })
            .collect()
    }

    /// Every agent that runs only over ACP, offered for new sessions or not, in the menu's order.
    pub fn known() -> Vec<AcpAgent> {
        PRESETS
            .iter()
            .filter(|p| ![CLAUDE_ACP, CODEX_PRESET, OPENCODE_PRESET].contains(&p.id))
            .map(AcpAgent::of_preset)
            .collect()
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// Its colour as `#RRGGBB`, where it has one.
    pub fn colour(&self) -> Option<&str> {
        self.colour.as_deref()
    }

    /// Whether it has a sandbox the app can switch on.
    pub fn sandbox_available(&self) -> bool {
        self.sandbox.is_available()
    }

    pub fn effect(&self) -> SandboxEffect {
        match self.effect {
            Effect::None => SandboxEffect::None,
            Effect::ShellCommands => SandboxEffect::ShellCommands,
            Effect::WorkspaceWrite => SandboxEffect::WorkspaceWrite,
            Effect::ProjectWritesOnly => SandboxEffect::ProjectWritesOnly,
        }
    }

    pub(crate) fn sandbox(&self) -> &Sandbox {
        &self.sandbox
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Agent {
    /// Claude through its own CLI.
    Claude,
    /// Codex over its app server, else its ACP adapter `codex-acp`.
    Codex,
    /// OpenCode over its HTTP API, else `opencode acp`.
    OpenCode,
    /// Another agent over ACP, such as Antigravity.
    Acp(AcpAgent),
    #[cfg(feature = "own-agent")]
    Own,
}

impl Agent {
    /// The agent a thread names: Claude, Codex, OpenCode, an agent the register knows, else Claude.
    pub fn of_thread(agent: &str) -> Agent {
        #[cfg(feature = "own-agent")]
        if agent == ide_agent::session::AGENT_ID {
            return Agent::Own;
        }
        match agent {
            CLAUDE => Agent::Claude,
            CODEX_PRESET | CODEX => Agent::Codex,
            OPENCODE_PRESET => Agent::OpenCode,
            other => AcpAgent::find(other).map_or(Agent::Claude, Agent::Acp),
        }
    }

    pub fn id(&self) -> &str {
        match self {
            Agent::Claude => CLAUDE,
            Agent::Codex => CODEX_PRESET,
            Agent::OpenCode => OPENCODE_PRESET,
            Agent::Acp(agent) => &agent.id,
            #[cfg(feature = "own-agent")]
            Agent::Own => ide_agent::session::AGENT_ID,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Agent::Claude => "Claude",
            Agent::Codex => "Codex",
            Agent::OpenCode => "OpenCode",
            Agent::Acp(agent) => &agent.name,
            #[cfg(feature = "own-agent")]
            Agent::Own => splat_i18n::t("Eigener Agent"),
        }
    }

    /// Whether the composer shows what the agent offers, as for an ACP agent, instead of Claude's fixed lists.
    pub fn is_acp(&self) -> bool {
        match self {
            Agent::Claude => false,
            #[cfg(feature = "own-agent")]
            Agent::Own => false,
            _ => true,
        }
    }

    pub fn is_own(&self) -> bool {
        #[cfg(feature = "own-agent")]
        return matches!(self, Agent::Own);
        #[cfg(not(feature = "own-agent"))]
        false
    }

    /// The register's entry of the agent, for Codex and OpenCode their ACP adapter; none for Claude.
    pub(crate) fn preset(&self) -> Option<&'static Preset> {
        match self {
            Agent::Claude => None,
            #[cfg(feature = "own-agent")]
            Agent::Own => None,
            other => register::preset(other.id()),
        }
    }

    /// The command the agent's register entry looks for on the PATH; none for Claude and for an agent the register
    /// does not know.
    pub fn command_name(&self) -> Option<&'static str> {
        self.preset().map(|preset| preset.on_path.0)
    }

    /// The agent as an ACP agent, for its sandbox and the words of its modes; none for Claude.
    pub fn acp_agent(&self) -> Option<AcpAgent> {
        match self {
            Agent::Acp(agent) => Some(agent.clone()),
            Agent::Claude => None,
            #[cfg(feature = "own-agent")]
            Agent::Own => None,
            other => other.preset().map(AcpAgent::of_preset),
        }
    }

    /// Whether the agent's program is on the login shell's PATH in `env` outside the workspace at `base`: Claude's
    /// own CLI or its adapter, `codex` or its adapter, `opencode`, an ACP agent's command.
    pub fn installed(&self, env: &[(String, String)], base: &Path) -> bool {
        self.program(env, base).is_some()
    }

    /// Where the agent's program is, as `installed` finds it: on the PATH, else the version the app installed.
    pub fn program(&self, env: &[(String, String)], base: &Path) -> Option<PathBuf> {
        #[cfg(feature = "own-agent")]
        if matches!(self, Agent::Own) {
            return None;
        }
        let path = ide_process::tool::var(env, "PATH");
        // A remote workspace runs only the programs there, which its stand-ins on the PATH stand for.
        if let Some(bin) = ide_remote::registry::bin_for(base) {
            let name = match self {
                Agent::Claude => "claude",
                Agent::Codex => "codex",
                Agent::OpenCode => "opencode",
                Agent::Acp(_) => self.preset()?.on_path.0,
                #[cfg(feature = "own-agent")]
                Agent::Own => return None,
            };
            let there = |name: &str| Some(bin.join(name)).filter(|program| ide_process::tool::is_executable(program));
            let adapter = matches!(self, Agent::Claude)
                .then(|| register::preset(CLAUDE_ACP))
                .flatten();
            return there(name).or_else(|| there(adapter?.on_path.0));
        }
        let installs = crate::installs::installs();
        match self {
            Agent::Claude => find_claude(env)
                .filter(|program| !ide_process::tool::lies_in(program, base) || is_test_program(program))
                .or_else(|| register::preset(CLAUDE_ACP)?.program(env, base, &installs)),
            Agent::Codex => test_codex(base)
                .or_else(|| ide_process::tool::which_outside("codex", path, base))
                .or_else(|| self.preset().and_then(|p| p.program(env, base, &installs))),
            Agent::OpenCode => self.preset().and_then(|p| p.program(env, base, &installs)),
            Agent::Acp(agent) => match self.preset() {
                Some(preset) => preset.program(env, base, &installs),
                None => installs
                    .current(&agent.id)
                    .map(|(_, program)| program)
                    .filter(|p| !ide_process::tool::lies_in(p, base)),
            },
            #[cfg(feature = "own-agent")]
            Agent::Own => None,
        }
    }

    /// Whether new tabs offer the agent unless the settings say otherwise; an agent from the registry always.
    pub fn offered_by_default(&self) -> bool {
        match self {
            Agent::Acp(agent) => register::preset(&agent.id).is_none_or(|p| p.offered),
            Agent::Claude | Agent::Codex | Agent::OpenCode => true,
            #[cfg(feature = "own-agent")]
            Agent::Own => true,
        }
    }

    /// Whether new tabs offer the agent, as the settings have it (`set_offer`).
    pub fn offered(&self) -> bool {
        OFFER
            .lock_ignoring_poison()
            .get(self.id())
            .copied()
            .unwrap_or_else(|| self.offered_by_default())
    }
}

/// Which agents new tabs offer, by id, where the settings depart from what the app gives them.
static OFFER: std::sync::Mutex<std::collections::BTreeMap<String, bool>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// Has new tabs offer the agents as `offer` says, by id; an agent it leaves out keeps what the app gives it.
pub fn set_offer(offer: std::collections::BTreeMap<String, bool>) {
    *OFFER.lock_ignoring_poison() = offer;
}

/// The name shown for the agent a thread names, as the session list reads it.
pub fn agent_name(agent: &str) -> String {
    Agent::of_thread(agent).name().to_string()
}

/// The self-test's stand-in for Codex's app-server, which counts as Codex being there.
#[cfg(feature = "selftest")]
fn test_codex(base: &Path) -> Option<PathBuf> {
    crate::stand_in::test_codex(base).map(|launch| launch.program)
}

#[cfg(not(feature = "selftest"))]
fn test_codex(_: &Path) -> Option<PathBuf> {
    None
}

/// Whether `program` is the self-test's stand-in for `claude`.
#[cfg(feature = "selftest")]
fn is_test_program(program: &Path) -> bool {
    crate::stand_in::is_test_program(program)
}

#[cfg(not(feature = "selftest"))]
fn is_test_program(_: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_names_its_agent_by_the_registers_id() {
        assert_eq!(Agent::of_thread(CLAUDE), Agent::Claude);
        let codex = Agent::of_thread("codex-acp");
        assert_eq!(codex, Agent::Codex);
        assert_eq!(Agent::of_thread(CODEX), Agent::Codex, "a thread of Codex's own server");
        assert_eq!(Agent::of_thread("opencode"), Agent::OpenCode);
        assert!(codex.is_acp() && !Agent::Claude.is_acp());
        assert_eq!((codex.id(), codex.name()), ("codex-acp", "Codex"));
        assert_eq!(agent_name("gemini"), "Gemini");
        assert_eq!(Agent::of_thread("antigravity-acp").command_name(), Some("agy"));
        assert!(
            AcpAgent::presets()
                .iter()
                .all(|a| !["claude-acp", "codex-acp", "opencode", "gemini"].contains(&a.id())),
            "Claude, Codex and OpenCode are agents of their own, and Gemini is not offered"
        );
    }

    #[test]
    fn an_agent_of_the_registry_has_no_sandbox_the_app_switches_on() {
        let entry = AcpAgent::of_entry(&ide_acp::Entry {
            id: "someone".into(),
            name: "Someone".into(),
            ..ide_acp::Entry::default()
        });
        assert!(!entry.sandbox_available());
        assert_eq!((entry.effect(), entry.colour()), (SandboxEffect::None, None));
    }
}
