//! The user's answers to what an agent asks: a permission, a choice among a request's options, a plan.

use ide_thread::{PermissionOption, PermissionRequest};
use serde_json::Value;

use crate::error::{AgentError, ErrorKind};

/// The user's answer to a permission request, as one of its options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// The option at this place in the request's list.
    Option(usize),
    /// No option: the request is refused or cancelled, as the path says it.
    Dismiss,
}

/// The user's answer to a permission request, with what Claude takes beyond allowing or refusing.
#[derive(Debug, Clone, PartialEq)]
pub enum PermissionAnswer {
    /// The tool may run.
    Allow {
        /// The input it runs with, when the user changed it.
        updated_input: Option<Value>,
        /// The suggestions to store, by their position in the request.
        always: Vec<usize>,
    },
    /// The tool may not run.
    Deny {
        /// What the model is told.
        message: String,
        /// Whether the turn stops as well.
        interrupt: bool,
    },
}

impl PermissionAnswer {
    /// Allowing once, without changes.
    pub fn allow() -> PermissionAnswer {
        PermissionAnswer::Allow {
            updated_input: None,
            always: Vec::new(),
        }
    }

    /// The option of `request` this answer picks on a path that only takes one of the request's options: allowing
    /// once, or refusing; an answer that changes the input or keeps a rule is not one of them.
    pub fn choice(&self, request: &PermissionRequest) -> Result<Choice, AgentError> {
        let allow = match self {
            PermissionAnswer::Allow { updated_input, always } if updated_input.is_none() && always.is_empty() => true,
            PermissionAnswer::Allow { .. } => return Err(AgentError::unsupported("edited input or rule to keep")),
            PermissionAnswer::Deny { .. } => false,
        };
        let wanted = if allow {
            PermissionOption::AllowOnce
        } else {
            PermissionOption::Deny
        };
        match request.options.iter().position(|o| *o == wanted) {
            Some(n) => Ok(Choice::Option(n)),
            None if allow => Err(AgentError::new(
                ErrorKind::Unsupported,
                "the request offers no way to allow it once",
            )),
            None => Ok(Choice::Dismiss),
        }
    }
}

/// The answer to a plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanAnswer {
    /// Carry it out.
    Approve,
    /// Plan again, with what to change.
    Revise(Option<String>),
    /// Do not carry it out, and end the turn.
    Reject,
}

#[cfg(test)]
mod tests {
    use ide_thread::RequestState;
    use serde_json::json;

    use super::*;

    fn request(options: Vec<PermissionOption>) -> PermissionRequest {
        PermissionRequest {
            request_id: "r1".into(),
            tool_call: None,
            tool_name: "Bash".into(),
            title: None,
            description: None,
            reason: None,
            blocked_path: None,
            input: json!({}),
            options,
            default_to_no: false,
            state: RequestState::Pending,
        }
    }

    #[test]
    fn an_answer_picks_the_option_that_allows_once_or_refuses() {
        let both = request(vec![PermissionOption::Deny, PermissionOption::AllowOnce]);
        let deny = PermissionAnswer::Deny {
            message: "no".into(),
            interrupt: false,
        };
        assert_eq!(PermissionAnswer::allow().choice(&both), Ok(Choice::Option(1)));
        assert_eq!(deny.choice(&both), Ok(Choice::Option(0)));
        let none = request(Vec::new());
        assert_eq!(deny.choice(&none), Ok(Choice::Dismiss), "a refusal needs no option");
        assert!(PermissionAnswer::allow().choice(&none).is_err());
        let edited = PermissionAnswer::Allow {
            updated_input: Some(json!({})),
            always: Vec::new(),
        };
        assert!(edited.choice(&both).is_err(), "only Claude takes an edited input");
    }
}
