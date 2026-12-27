//! What the agent asks the user: permissions, questions and plans to approve.

use crate::actor::Actor;
use ide_core::unknown::{Unknown, keeps_unknown};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum RequestState {
    /// It waits for the user.
    Pending,
    Decided(Decision),
    /// The agent no longer needs an answer.
    Withdrawn,
    /// A state a newer version added: nobody answers here, so no request is answered twice.
    #[serde(skip)]
    Unknown(Unknown),
}

keeps_unknown!(RequestState);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum Decision {
    /// The tool may run, once or, with a stored rule, from now on.
    Allowed {
        /// Whether a rule was stored.
        always: bool,
        /// Whether the user changed the input before allowing it.
        edited: bool,
    },
    Denied {
        /// What the agent is told.
        message: Option<String>,
    },
    Answered(Vec<Answer>),
    Approved,
    Rejected {
        /// What the user wants changed.
        feedback: Option<String>,
        /// Whether the user rejected the plan outright, which ends the turn, rather than asking for another.
        stop: bool,
    },
    /// A decision a newer version added.
    #[serde(skip)]
    Unknown(Unknown),
}

keeps_unknown!(Decision);

/// The answer to every question of a request the user declined, which the model reads, so not translated.
pub const DECLINED_ANSWER: &str = "The user declined to answer this question.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub question: String,
    /// The chosen labels, or the user's own words.
    pub answer: String,
}

/// The agent asks to use a tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PermissionRequest {
    /// The agent's id for the request, which the answer names.
    #[serde(rename = "request", alias = "request_id")]
    pub request_id: String,
    pub tool_call: Option<String>,
    pub tool_name: String,
    /// The agent's headline for the request.
    pub title: Option<String>,
    /// What the agent says the call does.
    pub description: Option<String>,
    /// Why the agent asks instead of deciding itself.
    pub reason: Option<String>,
    /// The path that made the agent ask, when a path did.
    pub blocked_path: Option<String>,
    /// The input the tool would run with, which the user may change before allowing it.
    pub input: Value,
    pub options: Vec<PermissionOption>,
    /// Whether no option may be preselected as allowing.
    pub default_to_no: bool,
    pub state: RequestState,
    /// Who answered it, as the server tells from the connection; `None` where no server took the answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered_by: Option<Actor>,
}

/// What the ids of requests begin with that the app puts to the user itself, on behalf of the thread's agent.
pub const APP_REQUEST: &str = "app-request-";

impl PermissionRequest {
    /// Whether the app asks rather than the agent: the title is then a whole question, and nothing in it can be edited.
    pub fn is_of_app(&self) -> bool {
        self.request_id.starts_with(APP_REQUEST)
    }
}

/// One answer the user can give to a permission request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum PermissionOption {
    AllowOnce,
    /// Allow this call and store a rule so that similar calls need no question.
    AllowAlways {
        /// The agent's suggestion this option stands for.
        suggestion: usize,
        /// What the rule allows, as the user reads it.
        rule: String,
        scope: RuleScope,
    },
    Deny,
    /// Refuse this call and every similar one from now on.
    DenyAlways,
    /// An answer a newer version added, which keeps its place in the list but cannot be given here.
    #[serde(skip)]
    Unknown(Unknown),
}

keeps_unknown!(PermissionOption);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum RuleScope {
    /// Until the session ends.
    Session,
    /// The project, for this user only.
    ProjectLocal,
    /// The project, for everyone who works on it.
    Project,
    /// Every project of this user.
    User,
    /// A place the agent names in its own words, empty when it names none.
    Other(String),
    /// A reach a newer version added.
    #[serde(skip)]
    Unknown(Unknown),
}

keeps_unknown!(RuleScope);

/// The agent asks the user questions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Question {
    /// The agent's id for the request, once the agent waits for the answer.
    #[serde(rename = "request", alias = "request_id")]
    pub request_id: Option<String>,
    pub tool_call: String,
    pub items: Vec<QuestionItem>,
    pub state: RequestState,
    /// Who answered it, as the server tells from the connection; `None` where no server took the answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered_by: Option<Actor>,
}

/// One question with its options; the user may also answer in their own words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionItem {
    /// A short label for the question.
    pub header: Option<String>,
    pub question: String,
    pub options: Vec<QuestionOption>,
    pub multi_select: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionOption {
    pub label: String,
    /// What choosing it means.
    pub description: Option<String>,
}

/// The agent asks to leave plan mode with this plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanApproval {
    /// The agent's id for the request, once the agent waits for the answer.
    #[serde(rename = "request", alias = "request_id")]
    pub request_id: Option<String>,
    pub tool_call: String,
    /// The plan as markdown.
    pub plan: String,
    pub state: RequestState,
    /// Who answered it, as the server tells from the connection; `None` where no server took the answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered_by: Option<Actor>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// `known` reads back as it is and a variant a newer version added keeps what came, so it is passed on unchanged.
    fn keeps<T>(known: &T)
    where
        T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
    {
        let written = serde_json::to_value(known).unwrap();
        assert_eq!(serde_json::from_value::<T>(written).unwrap(), *known);
        for newer in [json!("holographic"), json!({ "holographic": { "depth": 3 } })] {
            let read: T = serde_json::from_value(newer.clone()).unwrap();
            assert_eq!(serde_json::to_value(&read).unwrap(), newer);
        }
    }

    #[test]
    fn what_a_newer_version_added_to_a_request_is_kept_as_it_came() {
        keeps(&RequestState::Decided(Decision::Allowed {
            always: true,
            edited: false,
        }));
        keeps(&Decision::Denied {
            message: Some("no".into()),
        });
        keeps(&PermissionOption::AllowAlways {
            suggestion: 1,
            rule: "Bash(ls)".into(),
            scope: RuleScope::ProjectLocal,
        });
        keeps(&RuleScope::Other("team".into()));
    }
}
