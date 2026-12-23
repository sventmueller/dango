//! The CLI's requests to the user: permissions, questions and plans to approve.

use std::time::SystemTime;

use ide_thread::{
    Decision, EntryKind, ErrorKind, Lane, Notice, PermissionOption, PermissionRequest, PlanApproval, Question,
    QuestionItem, QuestionOption, RequestState, Status, ToolPatch, ToolStatus, Update,
};
use serde_json::Value;

use splat_i18n::tf;

use ide_agent_core::asks::withdrawn;

use super::{Asked, Mapper, notice, put};
use crate::control::{PermissionAsk, Suggestion};
use crate::tools::{self, Shape};

fn questions(input: &Value) -> Vec<QuestionItem> {
    let text = |v: &Value, f: &str| v.get(f).and_then(Value::as_str).map(str::to_string);
    input
        .get("questions")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|q| {
                    Some(QuestionItem {
                        header: text(q, "header"),
                        question: text(q, "question")?,
                        options: q
                            .get("options")
                            .and_then(Value::as_array)
                            .map(|options| {
                                options
                                    .iter()
                                    .filter_map(|o| {
                                        Some(QuestionOption {
                                            label: text(o, "label")?,
                                            description: text(o, "description"),
                                        })
                                    })
                                    .collect()
                            })
                            .unwrap_or_default(),
                        multi_select: q.get("multiSelect").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

impl Mapper {
    /// The updates for a permission request of the CLI.
    pub(crate) fn permission(&mut self, request_id: &str, ask: Box<PermissionAsk>, now: SystemTime) -> Vec<Update> {
        let lane = ask
            .agent_id
            .as_ref()
            .and_then(|agent| self.tasks.get(agent.as_str()))
            .and_then(|task| task.subagent.clone())
            .map(Lane::Subagent)
            .or_else(|| self.tools.get(ask.tool_use_id.as_str()).map(|t| t.lane.clone()))
            .unwrap_or(Lane::Main);
        let call = ask.tool_use_id.clone();
        let mut out = Vec::new();
        let key = match tools::shape(&ask.tool_name) {
            Shape::Question | Shape::Plan => {
                let key = if call.is_empty() {
                    self.unnamed += 1;
                    format!("ask:{request_id}:{}", self.unnamed)
                } else {
                    self.tool_requests.insert(call.as_str().into(), request_id.into());
                    call.clone()
                };
                let entry = if tools::shape(&ask.tool_name) == Shape::Question {
                    question(&call, &ask.input, Some(request_id))
                } else {
                    plan(&call, &ask.input, Some(request_id))
                };
                out.push(put(&lane, Some(key.clone()), now, entry));
                key
            }
            Shape::Card | Shape::Todos => {
                // A subagent's request goes to the end of the main timeline: in the subagent's lane it would show in
                // the card the subagent started in, which has often scrolled out of sight by then.
                let mut key = format!("perm:{request_id}");
                if request_id.is_empty() || self.asks.contains(request_id) {
                    self.unnamed += 1;
                    key = format!("perm:{request_id}:{}", self.unnamed);
                }
                out.push(put(
                    &Lane::Main,
                    Some(key.clone()),
                    now,
                    permission_request(request_id, &ask),
                ));
                if !call.is_empty() {
                    out.push(Update::Tool {
                        key: call.clone(),
                        patch: ToolPatch {
                            status: Some(ToolStatus::Pending),
                            ..ToolPatch::default()
                        },
                    });
                }
                key
            }
        };
        self.asks.insert(request_id, Asked { key, ask });
        out.push(self.status(Status::RequiresAction));
        out
    }

    /// The updates for the user's decision on the CLI's request `request_id`.
    pub(crate) fn decided(&mut self, request_id: &str, decision: Decision) -> Vec<Update> {
        let Some(Asked { key, ask }) = self.asks.take(request_id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if !ask.tool_use_id.is_empty() {
            self.answered.insert(ask.tool_use_id.as_str().into());
        }
        if !ask.tool_use_id.is_empty()
            && matches!(
                decision,
                Decision::Allowed { .. } | Decision::Answered(_) | Decision::Approved
            )
        {
            out.push(Update::Tool {
                key: ask.tool_use_id,
                patch: ToolPatch {
                    status: Some(ToolStatus::InProgress),
                    ..ToolPatch::default()
                },
            });
        }
        out.push(Update::Resolve {
            key,
            state: RequestState::Decided(decision),
        });
        if self.asks.is_empty() {
            out.push(self.status(Status::Running));
        }
        out
    }

    /// The updates when the CLI withdraws its request `request_id`.
    pub(crate) fn withdrawn(&mut self, request_id: &str) -> Vec<Update> {
        let Some(Asked { key, .. }) = self.asks.take(request_id) else {
            return Vec::new();
        };
        let mut out = vec![withdrawn(key)];
        if self.asks.is_empty() {
            out.push(self.status(Status::Running));
        }
        out
    }

    /// The CLI's request `request_id`, while it waits for the user.
    pub(crate) fn asked(&self, request_id: &str) -> Option<&PermissionAsk> {
        self.asks.get(request_id).map(|asked| &*asked.ask)
    }

    /// Whether a request of the CLI waits for the user.
    pub(crate) fn waits_for_user(&self) -> bool {
        !self.asks.is_empty()
    }

    /// Forgets the request still waiting for tool call `call`, which the call's result shows was settled elsewhere,
    /// such as by a hook or through Remote Control, and returns its key.
    pub(super) fn settled_elsewhere(&mut self, call: &str) -> Option<String> {
        if call.is_empty() {
            return None;
        }
        let request =
            (self.asks.iter()).find_map(|(id, asked)| (asked.ask.tool_use_id == call).then(|| id.to_owned()))?;
        self.asks.take(&request).map(|asked| asked.key)
    }

    /// Whether `key` holds a request the CLI asked with its id and still waits for, or the tool call it is about.
    pub(super) fn holds_ask(&self, key: &str) -> bool {
        self.asks
            .iter()
            .any(|(_, asked)| asked.key == key || asked.ask.tool_use_id == key)
    }

    /// The notice that a permission request of the CLI could not be read, for `error`, and was denied.
    pub(crate) fn unreadable_permission(error: &str, now: SystemTime) -> Update {
        notice(
            now,
            Notice::Error {
                kind: ErrorKind::Other,
                message: tf(
                    "Claude Code hat eine Freigabe angefragt, die sich nicht lesen ließ, und sie wurde abgelehnt: {}",
                    &[error],
                ),
            },
        )
    }
}

pub(super) fn question(call: &str, input: &Value, request: Option<&str>) -> EntryKind {
    EntryKind::Question(Question {
        request_id: request.map(str::to_string),
        tool_call: call.to_string(),
        items: questions(input),
        state: RequestState::Pending,
        answered_by: None,
    })
}

pub(super) fn plan(call: &str, input: &Value, request: Option<&str>) -> EntryKind {
    EntryKind::PlanApproval(PlanApproval {
        request_id: request.map(str::to_string),
        tool_call: call.to_string(),
        plan: input
            .get("plan")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        state: RequestState::Pending,
        answered_by: None,
    })
}

fn permission_request(request_id: &str, ask: &PermissionAsk) -> EntryKind {
    let always_asks = ask.always_asks();
    let reason = match ask.unreadable() {
        Some(what) => Some(what.reason(ask.decision_reason.as_deref())),
        None => ask.decision_reason.clone(),
    };
    let mut options = vec![PermissionOption::AllowOnce];
    if ask.keeps_rules() {
        options.extend(ask.permission_suggestions.iter().enumerate().filter_map(|(n, raw)| {
            let suggestion = Suggestion::read(raw)?;
            Some(PermissionOption::AllowAlways {
                suggestion: n,
                rule: suggestion.rule,
                scope: suggestion.scope,
            })
        }));
    }
    options.push(PermissionOption::Deny);
    EntryKind::PermissionRequest(PermissionRequest {
        request_id: request_id.to_string(),
        tool_call: Some(ask.tool_use_id.clone()).filter(|c| !c.is_empty()),
        tool_name: ask.tool_name.clone(),
        title: ask.title.clone().or_else(|| ask.display_name.clone()),
        description: ask.description.clone(),
        reason,
        blocked_path: ask.blocked_path.clone(),
        input: ask.input.clone(),
        options,
        default_to_no: ask.default_to_no || always_asks,
        state: RequestState::Pending,
        answered_by: None,
    })
}

#[cfg(test)]
mod tests;
