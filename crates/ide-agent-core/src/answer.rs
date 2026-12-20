//! The user's answers to what an agent asks: a permission, a choice among a request's options, a plan.

use ide_core::json::named_field;
use ide_thread::{PermissionOption, PermissionRequest};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{AgentError, ErrorKind};

named_field!(of_changes, changes);

/// The user's answer to a permission request, as one of its options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// The option at this place in the request's list.
    Option(usize),
    /// No option: the request is refused or cancelled, as the path says it.
    Dismiss,
}

/// The user's answer to a permission request, with what Claude takes beyond allowing or refusing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionAnswer {
    Allow {
        /// The input it runs with, when the user changed it.
        updated_input: Option<Value>,
        /// The suggestions to store, by their position in the request.
        always: Vec<usize>,
    },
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
    /// once, or refusing this once; an answer that changes the input or keeps a rule is not one of them. A refusal
    /// never picks an option that refuses from now on, and without an option to refuse once it dismisses the request,
    /// which stops the turn, only when the answer stops it anyway (E284).
    pub fn choice(&self, request: &PermissionRequest) -> Result<Choice, AgentError> {
        let (allow, interrupt) = match self {
            PermissionAnswer::Allow { updated_input, always } if updated_input.is_none() && always.is_empty() => {
                (true, false)
            }
            PermissionAnswer::Allow { .. } => return Err(AgentError::unsupported("edited input or rule to keep")),
            PermissionAnswer::Deny { interrupt, .. } => (false, *interrupt),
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
            None if interrupt => Ok(Choice::Dismiss),
            None => Err(AgentError::new(
                ErrorKind::Unsupported,
                "the request offers no way to refuse it without stopping the turn",
            )),
        }
    }
}

/// Whether `request` can be refused this once without stopping the turn, which it can only by an option that does
/// so; without one, dismissing it stops the turn, so the UI offers no way to decline it (E284).
pub fn can_decline(request: &PermissionRequest) -> bool {
    request.options.contains(&PermissionOption::Deny)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanAnswer {
    Approve,
    /// Plan again, with what to change.
    Revise(#[serde(with = "of_changes")] Option<String>),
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
            answered_by: None,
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
        assert!(
            deny.choice(&none).is_err(),
            "a refusal that may not stop the turn needs an option"
        );
        let stop = PermissionAnswer::Deny {
            message: "no".into(),
            interrupt: true,
        };
        assert_eq!(stop.choice(&none), Ok(Choice::Dismiss), "one that stops it needs none");
        assert!(PermissionAnswer::allow().choice(&none).is_err());
        let edited = PermissionAnswer::Allow {
            updated_input: Some(json!({})),
            always: Vec::new(),
        };
        assert!(edited.choice(&both).is_err(), "only Claude takes an edited input");
    }

    #[test]
    fn a_refusal_this_once_never_picks_the_option_that_refuses_from_now_on() {
        let deny = PermissionAnswer::Deny {
            message: "no".into(),
            interrupt: false,
        };
        let both = request(vec![
            PermissionOption::AllowOnce,
            PermissionOption::DenyAlways,
            PermissionOption::Deny,
        ]);
        assert_eq!(deny.choice(&both), Ok(Choice::Option(2)));
        assert!(can_decline(&both));
        let always_only = request(vec![PermissionOption::AllowOnce, PermissionOption::DenyAlways]);
        assert!(deny.choice(&always_only).is_err());
        assert!(!can_decline(&always_only), "refusing from now on is no decline");
    }

    #[test]
    fn answers_and_errors_cross_json_unchanged() {
        fn round_trip<T: Serialize + serde::de::DeserializeOwned>(value: &T) -> T {
            serde_json::from_str(&serde_json::to_string(value).unwrap()).unwrap()
        }
        let edited = PermissionAnswer::Allow {
            updated_input: Some(json!({"command": "ls -la"})),
            always: vec![0, 2],
        };
        let deny = PermissionAnswer::Deny {
            message: "not now".into(),
            interrupt: true,
        };
        assert_eq!(round_trip(&edited), edited);
        assert_eq!(round_trip(&deny), deny);
        for plan in [
            PlanAnswer::Approve,
            PlanAnswer::Revise(Some("smaller".into())),
            PlanAnswer::Reject,
        ] {
            assert_eq!(round_trip(&plan), plan);
        }
        let error = AgentError::new(ErrorKind::Busy, "still starting");
        assert_eq!(round_trip(&error), error);
        let failure = crate::FailureKind::SignIn(Some("log in first".into()));
        assert_eq!(round_trip(&failure), failure);
    }
}
