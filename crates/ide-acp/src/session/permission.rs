//! The agent's permission requests (`session/request_permission`): each waits for the user as an entry of the thread
//! until it is answered with one of its options, which the entry records only once the answer went out (E283), or
//! withdrawn when the turn or the session ends.

use std::sync::atomic::Ordering;
use std::time::SystemTime;

use agent_client_protocol::Responder;
use agent_client_protocol::v1::schema as acp;
use ide_thread::{Decision, ErrorKind, RequestState, Status, Update};

use super::{AcpError, Choice, Session, SessionError, Shared};

/// A permission request that waits for the user.
pub(super) struct Ask {
    responder: Responder<acp::RequestPermissionResponse>,
    options: Vec<acp::PermissionOption>,
    /// Whether it is about a git command that destroys work, for which no rule may be stored (E27).
    destructive: bool,
}

/// What the agent is told for `choice` among `options`, and what the thread records. Declining picks the option that
/// refuses this once, never one that refuses from now on; only without one it cancels the request, which agents take
/// as stopping the turn (E284). A destructive git command takes no option that stores a rule.
pub(super) fn outcome(
    options: &[acp::PermissionOption],
    choice: Choice,
    destructive: bool,
) -> Result<(acp::RequestPermissionOutcome, Decision), SessionError> {
    let option = match choice {
        Choice::Option(n) => {
            let option = (options.get(n))
                .ok_or_else(|| SessionError::Own(AcpError::Agent(format!("the request has no option {n}"))))?;
            if destructive && option.kind == acp::PermissionOptionKind::AllowAlways {
                return Err(SessionError::Own(AcpError::Agent(
                    "a git command that destroys work is allowed only once".into(),
                )));
            }
            option
        }
        Choice::Dismiss => match options.iter().find(|o| o.kind == acp::PermissionOptionKind::RejectOnce) {
            Some(option) => option,
            None => {
                return Ok((
                    acp::RequestPermissionOutcome::Cancelled,
                    Decision::Denied { message: None },
                ));
            }
        },
    };
    let decision = match option.kind {
        acp::PermissionOptionKind::AllowOnce => Decision::Allowed {
            always: false,
            edited: false,
        },
        acp::PermissionOptionKind::AllowAlways => Decision::Allowed {
            always: true,
            edited: false,
        },
        _ => Decision::Denied { message: None },
    };
    let selected = acp::SelectedPermissionOutcome::new(option.option_id.clone());
    Ok((acp::RequestPermissionOutcome::Selected(selected), decision))
}

impl Shared {
    pub(super) fn on_permission(
        &self,
        request: acp::RequestPermissionRequest,
        responder: Responder<acp::RequestPermissionResponse>,
    ) {
        let aside = self
            .core
            .state()
            .side
            .as_ref()
            .is_some_and(|side| side.is(&request.session_id));
        if request.options.is_empty() || aside {
            // Nothing to choose from means nothing the user could allow, and a question beside the conversation runs
            // no tools; either request is refused (E146).
            let _ = responder.respond(acp::RequestPermissionResponse::new(
                acp::RequestPermissionOutcome::Cancelled,
            ));
            return;
        }
        let n = self.next_ask.fetch_add(1, Ordering::SeqCst) + 1;
        let updates = {
            let mut state = self.core.state();
            state.works_on_prompt();
            let id = state.mapper.request_id(n);
            let updates = state
                .mapper
                .permission(&id, &request.tool_call, &request.options, SystemTime::now());
            let destructive = state.mapper.is_destructive(&request.tool_call);
            state.asks.insert(
                id,
                Ask {
                    responder,
                    options: request.options,
                    destructive,
                },
            );
            updates
        };
        self.core.apply(updates);
    }

    /// Answers every open permission request as cancelled, as the protocol asks when a turn is cancelled, and
    /// withdraws them and the requests the thread only shows.
    pub(super) fn withdraw_asks(&self) {
        let asks: Vec<(String, Ask)> = self.core.state().asks.drain().collect();
        let mut updates = Vec::new();
        for (id, ask) in asks {
            let _ = ask.responder.respond(acp::RequestPermissionResponse::new(
                acp::RequestPermissionOutcome::Cancelled,
            ));
            updates.push(Update::Resolve {
                key: format!("permission-{id}"),
                state: RequestState::Withdrawn,
            });
        }
        updates.push(Update::WithdrawPreviews { lane: None });
        self.core.apply(updates);
    }
}

impl Session {
    /// Answers the permission request `request` with `choice`; `Dismiss` declines it. The entry is decided once the
    /// answer went out; an answer the request does not take leaves it waiting, and one that could not be sent
    /// withdraws it with a notice, as the agent can no longer be told.
    pub fn answer(&self, request: &str, choice: Choice) -> Result<(), SessionError> {
        let (ask, (outcome, decision)) = {
            let mut state = self.shared.core.state();
            let ask = state
                .asks
                .get(request)
                .ok_or_else(|| SessionError::UnknownRequest(request.to_string()))?;
            let planned = outcome(&ask.options, choice, ask.destructive)?;
            let Some(ask) = state.asks.remove(request) else {
                return Err(SessionError::UnknownRequest(request.to_string()));
            };
            (ask, planned)
        };
        let key = format!("permission-{request}");
        let sent = ask.responder.respond(acp::RequestPermissionResponse::new(outcome));
        let updates = {
            let mut state = self.shared.core.state();
            match &sent {
                Ok(()) => {
                    let mut updates = vec![Update::Resolve {
                        key,
                        state: RequestState::Decided(decision),
                    }];
                    if state.asks.is_empty() && state.thread.status() == Status::RequiresAction {
                        updates.push(Update::Status(Status::Running));
                    }
                    updates
                }
                Err(error) => {
                    let mut updates = vec![Update::Resolve {
                        key,
                        state: RequestState::Withdrawn,
                    }];
                    updates.extend(
                        state
                            .mapper
                            .error(ErrorKind::Other, error.message.clone(), SystemTime::now()),
                    );
                    updates
                }
            }
        };
        self.shared.core.apply(updates);
        sent.map_err(|e| SessionError::Own(AcpError::Agent(e.message)))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn options(kinds: &[&str]) -> Vec<acp::PermissionOption> {
        let listed: Vec<serde_json::Value> = (kinds.iter())
            .map(|kind| json!({"optionId": kind, "name": kind, "kind": kind}))
            .collect();
        serde_json::from_value(json!(listed)).unwrap()
    }

    fn picked(outcome: &acp::RequestPermissionOutcome) -> Option<String> {
        match outcome {
            acp::RequestPermissionOutcome::Selected(selected) => Some(selected.option_id.0.to_string()),
            _ => None,
        }
    }

    #[test]
    fn declining_refuses_once_and_cancels_only_without_such_an_option() {
        let all = options(&["allow_once", "allow_always", "reject_always", "reject_once"]);
        let (sent, decision) = outcome(&all, Choice::Dismiss, false).unwrap();
        assert_eq!(
            picked(&sent).as_deref(),
            Some("reject_once"),
            "never the lasting refusal"
        );
        assert_eq!(decision, Decision::Denied { message: None });
        let lasting = options(&["allow_once", "reject_always"]);
        let (sent, _) = outcome(&lasting, Choice::Dismiss, false).unwrap();
        assert_eq!(sent, acp::RequestPermissionOutcome::Cancelled);
        let (sent, decision) = outcome(&all, Choice::Option(2), false).unwrap();
        assert_eq!(picked(&sent).as_deref(), Some("reject_always"), "picked on purpose");
        assert_eq!(decision, Decision::Denied { message: None });
    }

    #[test]
    fn a_destructive_git_command_is_allowed_once_and_never_always() {
        let all = options(&["allow_once", "allow_always", "reject_once"]);
        let (sent, decision) = outcome(&all, Choice::Option(0), true).unwrap();
        assert_eq!(picked(&sent).as_deref(), Some("allow_once"));
        assert_eq!(
            decision,
            Decision::Allowed {
                always: false,
                edited: false
            }
        );
        assert!(
            outcome(&all, Choice::Option(1), true).is_err(),
            "no other option instead"
        );
        let (sent, _) = outcome(&all, Choice::Option(1), false).unwrap();
        assert_eq!(picked(&sent).as_deref(), Some("allow_always"));
        assert!(
            outcome(&all, Choice::Option(3), false).is_err(),
            "an option the request lacks"
        );
    }

    #[test]
    fn refusing_once_and_from_now_on_are_told_apart() {
        use ide_thread::PermissionOption;
        let mapped = crate::mapping::permission_options(&options(&["reject_once", "reject_always", "allow_once"]));
        assert_eq!(mapped[0], PermissionOption::Deny);
        assert_eq!(mapped[1], PermissionOption::DenyAlways);
        assert_eq!(mapped[2], PermissionOption::AllowOnce);
    }

    #[test]
    fn a_session_started_again_never_reuses_a_request_s_id() {
        let (first, again) = (crate::mapping::Mapper::new(), crate::mapping::Mapper::new());
        assert_ne!(first.request_id(1), again.request_id(1));
        assert_ne!(first.request_id(1), first.request_id(2));
    }

    #[test]
    fn the_end_of_the_session_withdraws_what_the_thread_only_shows() {
        use ide_agent_core::testing;
        use ide_process::Supervisor;
        use ide_thread::{EntryKind, Question, Thread, ThreadId};

        use crate::{Launch, Session};

        let dir = ide_core::testing::scratch("acp-withdraw-previews");
        let script = testing::sleeper(&dir, "agent");
        let mut launch = Launch::new(
            "stand-in",
            "Stand-in",
            script,
            Vec::new(),
            testing::env(&[]),
            dir.to_path_buf(),
        );
        launch.trusted = true;
        let supervisor = Supervisor::new();
        let thread = Thread::new(ThreadId::from("t"), launch.agent.clone(), launch.cwd.clone());
        let session = Session::start(&supervisor, launch, thread, |_| {}).unwrap();
        let preview = EntryKind::Question(Question {
            request_id: None,
            tool_call: "call-q".into(),
            items: Vec::new(),
            state: RequestState::Pending,
            answered_by: None,
        });
        let put = ide_agent_core::mapping::put("preview".into(), SystemTime::now(), preview);
        session.shared.core.apply(vec![put]);
        session.shared.finish(Ok(()));
        let state = session.with_thread(|t| match t.entry_by_key("preview").map(|e| &e.kind) {
            Some(EntryKind::Question(q)) => Some(q.state.clone()),
            _ => None,
        });
        assert_eq!(state, Some(RequestState::Withdrawn));
    }
}
