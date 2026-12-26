//! What an OpenCode session offers beside driving it: its own commands and dropping turns of its thread.

use ide_agent_core::{AgentError, Done, SessionExtras};

use super::Session;

impl SessionExtras for Session {
    fn session_id(&self) -> Option<String> {
        Session::session_id(self)
    }

    fn commands(&self) -> Option<Vec<(String, String)>> {
        let commands = self.capabilities().commands;
        Some(
            (commands.into_iter())
                .map(|command| (command.name, command.description.unwrap_or_default()))
                .collect(),
        )
    }

    fn run_command(&self, name: &str, text: &str) -> Option<Result<(), AgentError>> {
        Some(Session::run_command(self, name, text).map_err(|error| AgentError::explained(&error)))
    }

    /// Drops the conversation alone; the files stay as they are.
    fn revert(&self, turn: &str, done: Done) {
        let session = self.clone();
        self.revert_stage(turn, false).then(move |staged| match staged {
            Ok(_) => session
                .revert_commit()
                .then(move |reverted| done(reverted.map_err(|error| AgentError::explained(&error)))),
            Err(error) => done(Err(AgentError::explained(&error))),
        });
    }
}
