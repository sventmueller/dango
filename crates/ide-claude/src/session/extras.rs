//! What a Claude session offers beside driving it.

use ide_agent_core::{AgentError, AgentSession, Done, DoneWith, RemoteControl, SessionExtras, UsageWindow};
use ide_process::ProcessId;

use super::{ClaudeError, Reply, Session, SessionError};
use crate::control::{Answer, ContextCount, ControlError};
use crate::modes::{Effort, PermissionMode};

/// Why a control request got no usable answer, as the driver takes it.
fn refused(error: ControlError) -> AgentError {
    AgentError::explained(&SessionError::Own(ClaudeError::Control(error)))
}

impl Session {
    /// Sends the control request of `ask`, whose refusal the session tells as its failure; an error once the session
    /// has ended.
    fn asked<T: Answer + 'static>(&self, ask: impl FnOnce(&Session) -> Reply<T>) -> Result<(), AgentError> {
        if self.is_ended() {
            return Err(AgentError::explained(&SessionError::Closed));
        }
        self.report(ask(self));
        Ok(())
    }
}

impl SessionExtras for Session {
    fn remote_control(&self) -> RemoteControl {
        Session::remote_control(self)
    }

    fn set_remote_control(&self, on: bool) -> Result<(), AgentError> {
        Session::set_remote_control(self, on);
        Ok(())
    }

    fn usage(&self, done: DoneWith<Vec<UsageWindow>>) {
        Session::usage(self).then(move |report| done(report.map(|report| report.windows).map_err(refused)));
    }

    /// A count that fails leaves the thread's estimate, which the view marks as one.
    fn refresh_context(&self) -> Result<(), AgentError> {
        if self.is_ended() {
            return Err(AgentError::explained(&SessionError::Closed));
        }
        self.context_usage(ContextCount::Exact).then(|count| {
            if let Err(error) = count
                && error != ControlError::Closed
            {
                ide_core::diag::report("claude: counting the context window", error);
            }
        });
        Ok(())
    }

    fn task_output(&self, task: &str, done: DoneWith<String>) {
        Session::task_output(self, task).then(move |read| done(read.map(|read| read.output).map_err(refused)));
    }

    fn background(&self, call: &str) -> Result<(), AgentError> {
        self.asked(|session| Session::background(session, Some(call)))
    }

    fn set_permission_mode(&self, mode: &str, done: Done) {
        Session::set_permission_mode(self, PermissionMode::from(mode)).then(move |set| done(set.map_err(refused)));
    }

    fn set_effort(&self, level: &str) -> Result<(), AgentError> {
        self.asked(|session| Session::set_effort(session, Effort::from(level)))
    }

    fn can_park(&self) -> bool {
        Session::can_park(self)
    }

    fn process_id(&self) -> Option<ProcessId> {
        Some(Session::process_id(self))
    }

    fn has_process_work(&self) -> bool {
        Session::has_process_work(self)
    }

    /// From Claude Code's own file history, which it marks experimental.
    fn rewind_files(&self, message: &str, done: DoneWith<Vec<String>>) {
        Session::rewind_files(self, message).then(move |rewound| {
            done(rewound.map_err(refused).and_then(|rewound| {
                if rewound.can_rewind {
                    return Ok(rewound.files_changed);
                }
                let why = (rewound.error)
                    .unwrap_or_else(|| splat_i18n::t("Claude Code hat keinen Grund genannt.").to_string());
                Err(AgentError::new(ide_agent_core::ErrorKind::Refused, why))
            }));
        });
    }
}
