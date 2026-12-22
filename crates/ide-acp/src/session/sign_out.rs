//! Signing out of the agent from the overlays (E146, `docs/acp.md`).

use agent_client_protocol::v1::schema as acp;

use super::{AcpError, SETTING, Session, SessionError, ask};

impl Session {
    /// Signs out of the agent, where its capabilities announce it; `done` gets the outcome on a worker thread.
    pub fn logout(&self, done: impl FnOnce(Result<(), SessionError>) + Send + 'static) -> Result<(), SessionError> {
        if !self.capabilities().logout {
            return Err(SessionError::Own(AcpError::Agent("logout is not offered".to_string())));
        }
        let connection = self.shared.connection().ok_or(SessionError::Closed)?;
        ask(&connection, acp::LogoutRequest::new(), Some(SETTING), move |result| {
            done(
                result
                    .map(|_| ())
                    .map_err(|e| SessionError::Own(AcpError::Agent(e.message))),
            );
        });
        Ok(())
    }
}
