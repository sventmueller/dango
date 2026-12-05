//! What only one path offers to the user's session: its session by type and its handle, for its overlays, models,
//! modes and management, and permission answers with any option a request offers.

use ide_agent_core::{AgentError, AgentSession, Choice};
use ide_thread::EntryKind;

use super::{AnswerError, Driver};

impl Driver {
    /// The session as its path's own type `S`, such as `ide_claude::Session`, for what only that path offers;
    /// `None` on the other paths.
    pub fn session<S: AgentSession>(&self) -> Option<&S> {
        self.backend.get()
    }

    /// The own agent's session, for its profile, approval mode, sandbox, model and effort; `None` on the other paths.
    #[cfg(feature = "own-agent")]
    pub fn own(&self) -> Option<&ide_agent::Session> {
        self.backend.get::<crate::own::Own>().map(|own| &own.0)
    }

    /// The session's handle for what only some paths offer; `None` for the scripted session and a played recording.
    pub fn handle(&self) -> Option<crate::Handle> {
        crate::Handle::of(&self.backend)
    }

    /// The session's handle while it rests and may be released and resumed later.
    pub fn parkable(&self) -> Option<crate::Handle> {
        if !self.is_ready() || self.is_working() {
            return None;
        }
        self.handle().filter(crate::Handle::can_park)
    }

    /// Answers the permission request `request` with the option at `option` in its list, such as allowing a command
    /// for the whole session, or with none, which dismisses it; on the paths whose answer is one of the request's
    /// options.
    pub fn answer_option(&mut self, request: &str, option: Option<usize>) -> Result<(), AnswerError> {
        let Some(EntryKind::PermissionRequest(_)) = self.pending(request) else {
            return Err(AnswerError::NoRequest(request.into()));
        };
        let choice = option.map_or(Choice::Dismiss, Choice::Option);
        self.backend.answer_option(request, choice).map_err(AnswerError::Path)
    }

    /// The modes and settings the session lets the user choose, as an ACP agent's; `None` where the path has its
    /// own, as Claude has.
    pub fn settings(&self) -> Option<ide_thread::Capabilities> {
        self.backend.settings()
    }

    /// Switches the session to the mode `mode` of its settings; the path's words where it cannot.
    pub fn set_mode(&self, mode: &str) -> Result<(), AgentError> {
        self.backend.set_mode(mode)
    }

    /// Sets the setting `option` of its settings to `value`; the path's words where it cannot.
    pub fn set_option(&self, option: &str, value: &str) -> Result<(), AgentError> {
        self.backend.set_option(option, value)
    }
}
