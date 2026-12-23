//! The requests of the agent: the rule decides each once, and what it leaves to the user, the user answers through
//! the driver, also without an AI tab (F72).

use std::collections::HashSet;

use ide_agent_core::{AgentError, ErrorKind, PermissionAnswer, PlanAnswer};
use ide_core::json::named_field;
use ide_core::unknown::reads_unknown_as;
use ide_thread::{Answer, EntryKind, Thread};
use serde::{Deserialize, Serialize};

use super::Driver;
use crate::backend::Backend;
use crate::feed::Signal;
use crate::rule::{Request, RequestRule, Verdict};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum AnswerError {
    /// No request with this id waits for this kind of answer.
    NoRequest(String),
    /// The path refused it or cannot take it, in its own words.
    Path(AgentError),
}

reads_unknown_as!(AnswerError, |unknown| {
    AnswerError::Path(AgentError::new(
        ErrorKind::Failed,
        splat_i18n::tf("Unerwartete Antwort: {}", &[unknown.kind()]),
    ))
});

impl std::fmt::Display for AnswerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AnswerError::NoRequest(id) => write!(f, "no request {id} waits for this answer"),
            AnswerError::Path(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for AnswerError {}

impl ide_core::explain::Explain for AnswerError {
    fn explain(&self) -> String {
        match self {
            AnswerError::NoRequest(_) => splat_i18n::t("Diese Anfrage wartet nicht mehr auf eine Antwort.").to_owned(),
            AnswerError::Path(why) => why.explain(),
        }
    }
}

named_field!(of_index, index);

/// How the user answers a permission request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionReply {
    /// With the option at this place in the request's list, as every agent takes it.
    Option(#[serde(with = "of_index")] usize),
    /// Allowing it once.
    Allow {
        /// The input it runs with where the user changed it, which only Claude takes.
        #[serde(default)]
        input: Option<serde_json::Value>,
        /// The rules the request suggests to keep, by their `suggestion` in its options, which only Claude takes.
        #[serde(default)]
        always: Vec<usize>,
    },
    /// Refusing it this once.
    Deny {
        /// What the agent reads of it, where its path carries that.
        #[serde(default)]
        reason: Option<String>,
        /// Whether the turn stops as well.
        #[serde(default)]
        stop: bool,
    },
    /// With none of its options, which ends the turn of most agents.
    Dismiss,
}

impl PermissionReply {
    /// Allowing once, without changes.
    pub fn allow() -> PermissionReply {
        PermissionReply::Allow {
            input: None,
            always: Vec::new(),
        }
    }

    /// Refusing this once, telling the agent `reason`.
    pub fn deny(reason: Option<String>) -> PermissionReply {
        PermissionReply::Deny { reason, stop: false }
    }

    /// Answers the permission request `request` of `driver` with it.
    pub(crate) fn give(self, driver: &mut Driver, request: &str) -> Result<(), AnswerError> {
        let answer = match self {
            PermissionReply::Option(index) => return driver.answer_option(request, Some(index)),
            PermissionReply::Dismiss => return driver.answer_option(request, None),
            PermissionReply::Allow { input, always } => PermissionAnswer::Allow {
                updated_input: input,
                always,
            },
            PermissionReply::Deny { reason, stop } => PermissionAnswer::Deny {
                message: reason.unwrap_or_else(|| crate::backend::DENIED.to_owned()),
                interrupt: stop,
            },
        };
        driver.answer_permission_as(request, answer)
    }
}

impl From<PermissionAnswer> for PermissionReply {
    fn from(answer: PermissionAnswer) -> PermissionReply {
        match answer {
            PermissionAnswer::Allow { updated_input, always } => PermissionReply::Allow {
                input: updated_input,
                always,
            },
            PermissionAnswer::Deny { message, interrupt } => PermissionReply::Deny {
                reason: Some(message),
                stop: interrupt,
            },
        }
    }
}

/// The agent's id of a request that waits, once it has one.
fn request_id(kind: &EntryKind) -> Option<String> {
    match kind {
        EntryKind::PermissionRequest(r) => Some(r.request_id.clone()),
        EntryKind::Question(q) => q.request_id.clone(),
        EntryKind::PlanApproval(p) => p.request_id.clone(),
        _ => None,
    }
}

/// The rule that answers the agent's requests with what it decided already.
pub(super) struct Requests {
    rule: Box<dyn RequestRule>,
    /// The requests the rule saw, and those of them it left to the user.
    handled: HashSet<String>,
    left: HashSet<String>,
}

impl Requests {
    pub(super) fn new(rule: Box<dyn RequestRule>) -> Requests {
        Requests {
            rule,
            handled: HashSet::new(),
            left: HashSet::new(),
        }
    }

    /// Forgets the requests of an agent that is gone.
    pub(super) fn clear(&mut self) {
        self.handled.clear();
        self.left.clear();
    }

    /// Hands each request of `thread` that came since the last flush to the rule, and carries out what it says with
    /// `agent`.
    pub(super) fn decide(&mut self, thread: &Thread, agent: &Backend, signals: &mut Vec<Signal>) {
        let waiting: Vec<(String, EntryKind)> = thread
            .pending_requests()
            .into_iter()
            .filter_map(|entry| request_id(&entry.kind).map(|id| (id, entry.kind.clone())))
            .collect();
        for (id, kind) in waiting {
            if !self.handled.insert(id.clone()) {
                continue;
            }
            let request = match &kind {
                EntryKind::PermissionRequest(r) => Request::Permission(r),
                EntryKind::Question(q) => Request::Question(q),
                EntryKind::PlanApproval(p) => Request::Plan(p),
                _ => continue,
            };
            let verdict = self.rule.decide(&request);
            let answered = match (&request, &verdict) {
                (_, Verdict::User) | (Request::Question(_), Verdict::Allow) => None,
                (Request::Permission(r), Verdict::Allow) => Some(agent.permission(r, true, None)),
                (Request::Permission(r), Verdict::Deny(why)) => Some(agent.permission(r, false, Some(why))),
                (Request::Question(q), Verdict::Deny(why)) => {
                    let answers = q
                        .items
                        .iter()
                        .map(|item| Answer {
                            question: item.question.clone(),
                            answer: why.clone(),
                        })
                        .collect();
                    Some(agent.answer_questions(&id, answers))
                }
                (Request::Plan(_), Verdict::Allow) => Some(agent.answer_plan(&id, PlanAnswer::Approve)),
                (Request::Plan(_), Verdict::Deny(why)) => {
                    Some(agent.answer_plan(&id, PlanAnswer::Revise(Some(why.clone()))))
                }
            };
            let kind = request.kind();
            match answered {
                Some(Ok(())) => signals.push(Signal::Decided { request: id, verdict }),
                Some(Err(error)) => {
                    signals.push(Signal::AnswerFailed {
                        request: id.clone(),
                        message: super::told("answering a request", error),
                    });
                    self.left.insert(id.clone());
                    signals.push(Signal::Waiting { request: id, kind });
                }
                None => {
                    self.left.insert(id.clone());
                    signals.push(Signal::Waiting { request: id, kind });
                }
            }
        }
    }
}

/// The request `request` of `agent`, as it waits now.
pub(super) fn pending(agent: &Backend, request: &str) -> Option<EntryKind> {
    let thread = agent.snapshot();
    (thread.pending_requests().into_iter())
        .find(|e| request_id(&e.kind).as_deref() == Some(request))
        .map(|e| e.kind.clone())
}

impl Driver {
    /// Whether a request the rule left to the user waits for them.
    pub fn waits_for_user(&self) -> bool {
        (self.thread().pending_requests().iter())
            .any(|e| request_id(&e.kind).is_some_and(|id| self.requests.left.contains(&id)))
    }

    /// Allows the permission request `request` once, or refuses it, telling the agent `reason` where the path can.
    pub fn answer_permission(&mut self, request: &str, allow: bool, reason: Option<&str>) -> Result<(), AnswerError> {
        let Some(EntryKind::PermissionRequest(asked)) = pending(&self.agent, request) else {
            return Err(AnswerError::NoRequest(request.into()));
        };
        self.agent.permission(&asked, allow, reason).map_err(AnswerError::Path)
    }

    pub fn answer_questions(&mut self, request: &str, answers: Vec<Answer>) -> Result<(), AnswerError> {
        let Some(EntryKind::Question(_)) = pending(&self.agent, request) else {
            return Err(AnswerError::NoRequest(request.into()));
        };
        self.agent.answer_questions(request, answers).map_err(AnswerError::Path)
    }

    pub fn answer_plan(&mut self, request: &str, reply: PlanAnswer) -> Result<(), AnswerError> {
        let Some(EntryKind::PlanApproval(_)) = pending(&self.agent, request) else {
            return Err(AnswerError::NoRequest(request.into()));
        };
        self.agent.answer_plan(request, reply).map_err(AnswerError::Path)
    }
}
