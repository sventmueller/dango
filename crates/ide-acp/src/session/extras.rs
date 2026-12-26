//! What a session over ACP offers beside driving it: a sign-in by the agent's own methods.

use ide_agent_core::{AgentError, SessionExtras};

use super::Session;

impl SessionExtras for Session {
    fn session_id(&self) -> Option<String> {
        Session::session_id(self)
    }

    fn authenticate(&self, method: &str) -> Result<(), AgentError> {
        Session::authenticate(self, method).map_err(|error| AgentError::explained(&error))
    }
}
