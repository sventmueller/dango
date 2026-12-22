//! What only one path offers to the user's session: its session by type and its handle, for its overlays, models,
//! modes and management, and permission answers with any option a request offers.

use ide_agent_core::{AgentError, AgentSession, Choice, PermissionAnswer};
use ide_thread::{EntryKind, PermissionOption, PermissionRequest};

use super::requests::pending;
use super::{AnswerError, Driver};
use crate::PathKind;

impl Driver {
    /// The session as its path's own type `S`, such as `ide_claude::Session`, for what only that path offers;
    /// `None` on the other paths.
    pub fn session<S: AgentSession>(&self) -> Option<&S> {
        self.backend.get()
    }

    /// The own agent's session, for its profile, approval mode, sandbox, model and effort; `None` on the other paths.
    #[cfg(feature = "own-agent")]
    pub fn own(&self) -> Option<&ide_agent::Session> {
        self.backend.get::<crate::own_agent::Own>().map(|own| &own.0)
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
    /// options, and on Claude's, whose answer allows or refuses, as the option says.
    pub fn answer_option(&mut self, request: &str, option: Option<usize>) -> Result<(), AnswerError> {
        let Some(EntryKind::PermissionRequest(asked)) = pending(&self.backend, request) else {
            return Err(AnswerError::NoRequest(request.into()));
        };
        let choice = option.map_or(Choice::Dismiss, Choice::Option);
        if matches!(self.kind, PathKind::Claude | PathKind::Scripted)
            && let Some(answer) = claude_answer(&asked, choice)
        {
            return self.answer_permission_as(request, answer);
        }
        self.backend.answer_option(request, choice).map_err(AnswerError::Path)
    }

    /// The modes and settings the session lets the user choose, as an ACP agent's; `None` where the path has its
    /// own, as Claude has.
    pub fn settings(&self) -> Option<ide_thread::Capabilities> {
        match self.halt.held_settings() {
            Some(held) => Some(held.clone()),
            None => self.backend.settings(),
        }
    }

    /// Switches the session to the mode `mode` of its settings; the path's words where it cannot.
    pub fn set_mode(&mut self, mode: &str) -> Result<(), AgentError> {
        let held = self.halt.hold_mode(mode);
        if let Some(held) = self.kept(held) {
            return held;
        }
        self.backend.set_mode(mode)
    }

    /// Sets the setting `option` of its settings to `value`; the path's words where it cannot.
    pub fn set_option(&mut self, option: &str, value: &str) -> Result<(), AgentError> {
        let held = self.halt.hold_option(option, value);
        if let Some(held) = self.kept(held) {
            return held;
        }
        self.backend.set_option(option, value)
    }
}

/// The answer Claude takes for `choice` among the options of `asked`; dismissing refuses this once, as declining the
/// card does, and an option Claude never offers has none.
fn claude_answer(asked: &PermissionRequest, choice: Choice) -> Option<PermissionAnswer> {
    let deny = || PermissionAnswer::Deny {
        message: crate::backend::DENIED.to_owned(),
        interrupt: false,
    };
    let Choice::Option(index) = choice else {
        return Some(deny());
    };
    match asked.options.get(index)? {
        PermissionOption::AllowOnce => Some(PermissionAnswer::allow()),
        PermissionOption::AllowAlways { suggestion, .. } => Some(PermissionAnswer::Allow {
            updated_input: None,
            always: vec![*suggestion],
        }),
        PermissionOption::Deny => Some(deny()),
        PermissionOption::DenyAlways | PermissionOption::Unknown(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use ide_thread::{RequestState, RuleScope};

    use super::*;

    fn asked(options: Vec<PermissionOption>) -> PermissionRequest {
        PermissionRequest {
            request_id: "r1".into(),
            tool_call: None,
            tool_name: "Bash".into(),
            title: None,
            description: None,
            reason: None,
            blocked_path: None,
            input: serde_json::json!({ "command": "cargo test" }),
            options,
            default_to_no: false,
            state: RequestState::Pending,
            answered_by: None,
        }
    }

    #[test]
    fn claude_takes_an_option_as_allowing_or_refusing() {
        let asked = asked(vec![
            PermissionOption::AllowOnce,
            PermissionOption::AllowAlways {
                suggestion: 2,
                rule: "Bash(cargo test:*)".into(),
                scope: RuleScope::Project,
            },
            PermissionOption::Deny,
            PermissionOption::DenyAlways,
        ]);
        let deny = PermissionAnswer::Deny {
            message: crate::backend::DENIED.to_owned(),
            interrupt: false,
        };
        assert_eq!(
            claude_answer(&asked, Choice::Option(0)),
            Some(PermissionAnswer::allow())
        );
        assert_eq!(
            claude_answer(&asked, Choice::Option(1)),
            Some(PermissionAnswer::Allow {
                updated_input: None,
                always: vec![2],
            })
        );
        assert_eq!(claude_answer(&asked, Choice::Option(2)), Some(deny.clone()));
        assert_eq!(
            claude_answer(&asked, Choice::Dismiss),
            Some(deny),
            "declined without stopping the turn"
        );
        assert_eq!(
            claude_answer(&asked, Choice::Option(3)),
            None,
            "Claude offers no lasting refusal"
        );
        assert_eq!(claude_answer(&asked, Choice::Option(9)), None);
    }
}
