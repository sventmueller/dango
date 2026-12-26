//! What a Codex session offers beside driving it: the Mac's shared server, which Remote Control reaches, and dropping
//! turns of its thread.

use ide_agent_core::{AgentError, Done, Pairing, RemoteControl, SessionExtras};
use ide_process::Supervisor;

use super::Session;
use crate::remote;

impl SessionExtras for Session {
    fn session_id(&self) -> Option<String> {
        Session::session_id(self)
    }

    fn remote_control(&self) -> RemoteControl {
        Session::remote_control(self).into()
    }

    fn shares_remote(&self) -> bool {
        self.launch().shared
    }

    fn start_remote(&self) -> Result<(), AgentError> {
        let launch = self.launch();
        remote::start(Supervisor::global(), &launch.program, &launch.env)
            .map(drop)
            .map_err(|error| AgentError::explained(&error))
    }

    fn disable_remote(&self, done: Done) {
        match self.disable_remote_control() {
            Ok(reply) => reply.then(move |off| done(off.map(drop).map_err(|error| AgentError::explained(&error)))),
            Err(error) => done(Err(AgentError::explained(&error))),
        }
    }

    fn pair_phone(&self) -> Result<Pairing, AgentError> {
        let launch = self.launch();
        remote::pair(Supervisor::global(), &launch.program, &launch.env).map_err(|error| AgentError::explained(&error))
    }

    fn revert(&self, turn: &str, done: Done) {
        match Session::revert(self, turn) {
            Ok(reply) => reply.then(move |reverted| done(reverted.map_err(|error| AgentError::explained(&error)))),
            Err(error) => done(Err(AgentError::explained(&error))),
        }
    }
}
