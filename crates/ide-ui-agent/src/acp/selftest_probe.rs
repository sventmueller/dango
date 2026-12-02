//! What the self-test reads from and does with the parts of `acp.rs`, kept out of its production code.

use super::*;
#[allow(
    unused_imports,
    reason = "the parts moved here use only some of their module's names"
)]
use crate::tab_probe::Probe;

impl Probe<'_> {
    /// What the ACP agent offers, as the tab last learned it.
    pub fn acp_capabilities(&self) -> Option<ide_thread::Capabilities> {
        self.tab().state.borrow().acp_caps().cloned()
    }

    /// The titles of the model and mode pills and the sandbox switch's explanation.
    pub fn pills(&self) -> (String, String, String) {
        (
            self.tab().composer.model.title().to_string(),
            self.tab().composer.mode.title().to_string(),
            self.tab()
                .composer
                .sandbox
                .toolTip()
                .map(|t| t.to_string())
                .unwrap_or_default(),
        )
    }

    /// What keeps the session from running, by name.
    pub fn problem_name(&self) -> Option<&'static str> {
        self.tab().state.borrow().problem().map(|p| match p {
            Problem::Untrusted(_) | Problem::NotTrusted | Problem::TooBroad => "untrusted",
            #[cfg(feature = "own-agent")]
            Problem::NoModel => "no model",
            Problem::NotFound => "not found",
            Problem::SignIn(_) | Problem::AcpSignIn => "sign in",
            Problem::Start(_) => "start",
            Problem::Missing(_) => "missing",
            Problem::Installing(_) => "installing",
            Problem::Exited(_) => "exited",
        })
    }

    /// Sets the agent's option `option` to `value`, as picking it in the model menu does.
    pub fn choose_option(&self, option: &str, value: &str) {
        crate::acp::acp_set_option(self.tab(), option, value);
    }

    /// Switches the agent to mode `id`, as picking it in the mode menu does.
    pub fn choose_mode(&self, id: &str) {
        crate::acp::acp_set_mode(self.tab(), id.to_string());
    }

    /// The agent's name, as the tab shows it.
    pub fn agent_name(&self) -> String {
        self.tab().agent.name().to_string()
    }
}
