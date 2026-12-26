//! The agent's permission requests (`session/request_permission`): each waits for the user as an entry of the thread
//! until it is answered with one of its options, which the entry records only once the answer went out (E283), or
//! withdrawn when the turn or the session ends.

use std::sync::atomic::Ordering;
use std::time::SystemTime;

use agent_client_protocol::Responder;
use agent_client_protocol::v1::schema as acp;
use ide_agent_core::asks::withdrawn;
use ide_thread::{Decision, ErrorKind, RequestState, Update};

use super::conversation::Whose;
use super::{AcpError, Choice, Session, SessionError, Shared, State};

/// Sends the agent the answer to a permission request; it only queues it.
pub(super) type Respond =
    Box<dyn FnOnce(acp::RequestPermissionOutcome) -> Result<(), agent_client_protocol::Error> + Send>;

pub(super) fn through(responder: Responder<acp::RequestPermissionResponse>) -> Respond {
    Box::new(|outcome| responder.respond(acp::RequestPermissionResponse::new(outcome)))
}

/// A permission request that waits for the user.
pub(super) struct Ask {
    respond: Respond,
    /// The options the user may pick, which are not always all of the agent's.
    options: Vec<acp::PermissionOption>,
    /// The key of its entry.
    key: String,
}

impl ide_agent_core::Ask for Ask {
    fn key(&self) -> &str {
        &self.key
    }
}

/// What the agent is told for `choice` among `options`, and what the thread records. Declining picks the option that
/// refuses this once, never one that refuses from now on; only without one it cancels the request, which agents take
/// as stopping the turn.
pub(super) fn outcome(
    options: &[acp::PermissionOption],
    choice: Choice,
) -> Result<(acp::RequestPermissionOutcome, Decision), SessionError> {
    let option = match choice {
        Choice::Option(n) => (options.get(n))
            .ok_or_else(|| SessionError::Own(AcpError::Agent(format!("the request has no option {n}"))))?,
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

/// Tells the agent that the user gave no answer.
fn cancel(respond: Respond) {
    if let Err(error) = respond(acp::RequestPermissionOutcome::Cancelled)
        && !super::closed(&error)
    {
        ide_core::diag::report("acp: withdrawing a permission request", error);
    }
}

impl State {
    /// Answers every open permission request as cancelled, as the protocol asks when a turn is cancelled, and
    /// withdraws them and the requests the thread only shows. The answers only queue, so the state may be locked.
    pub(super) fn withdraw_asks(&mut self) -> Vec<Update> {
        let mut updates = Vec::new();
        for (_, ask) in self.asks.take_where(|_| true) {
            cancel(ask.respond);
            updates.push(withdrawn(ask.key));
        }
        updates.push(Update::WithdrawPreviews { lane: None });
        updates
    }
}

impl Shared {
    pub(super) fn on_permission(&self, request: acp::RequestPermissionRequest, respond: Respond) {
        let n = self.next_ask.fetch_add(1, Ordering::SeqCst) + 1;
        self.core.update(|state| {
            let whose = state.conversation.whose(&request.session_id);
            if request.options.is_empty() || whose != Whose::Ours {
                // Nothing to choose from means nothing the user could allow, and a question beside the conversation
                // runs no tools; either request is refused.
                let aside = state.side.as_ref().is_some_and(|side| side.is(&request.session_id));
                if whose == Whose::Unknown && !aside {
                    let session = &request.session_id.0;
                    ide_core::diag::report("acp: a request of an unknown session was refused", session);
                }
                cancel(respond);
                return Vec::new();
            }
            state.works_on_prompt();
            let id = state.mapper.request_id(n);
            let mut updates = Vec::from_iter(state.makes_room());
            let (key, options, asked) = state.mapper.permission(&id, &request, SystemTime::now());
            updates.extend(asked);
            let ask = Ask { respond, options, key };
            state.asks.insert(id, ask);
            updates
        });
    }
}

impl Session {
    /// Answers the permission request `request` with `choice`; `Dismiss` declines it. The entry is decided once the
    /// answer went out; an answer the request does not take leaves it waiting, and one that could not be sent
    /// withdraws it with a notice, as the agent can no longer be told.
    pub fn answer(&self, request: &str, choice: Choice) -> Result<(), SessionError> {
        let unknown = || SessionError::UnknownRequest(request.to_string());
        let sent = self.shared.core.try_change(|state| {
            let planned = outcome(&state.asks.get(request).ok_or_else(unknown)?.options, choice)?;
            let ask = state.asks.take(request).ok_or_else(unknown)?;
            let (outcome, decision) = planned;
            // Answering only queues the answer, so it waits for nobody while the state is locked.
            let sent = (ask.respond)(outcome);
            let mut updates = match &sent {
                Ok(()) => vec![Update::Resolve {
                    key: ask.key,
                    state: RequestState::Decided(decision),
                }],
                Err(error) => {
                    let mut updates = vec![withdrawn(ask.key)];
                    let words = error.message.clone();
                    updates.extend(state.mapper.error(ErrorKind::Other, words, SystemTime::now()));
                    updates
                }
            };
            updates.extend(state.asks.resumed(state.thread.status(), state.mapper.turn.rests()));
            Ok::<_, SessionError>((updates, sent))
        })?;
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
        let (sent, decision) = outcome(&all, Choice::Dismiss).unwrap();
        assert_eq!(
            picked(&sent).as_deref(),
            Some("reject_once"),
            "never the lasting refusal"
        );
        assert_eq!(decision, Decision::Denied { message: None });
        let lasting = options(&["allow_once", "reject_always"]);
        let (sent, _) = outcome(&lasting, Choice::Dismiss).unwrap();
        assert_eq!(sent, acp::RequestPermissionOutcome::Cancelled);
        let (sent, decision) = outcome(&all, Choice::Option(2)).unwrap();
        assert_eq!(picked(&sent).as_deref(), Some("reject_always"), "picked on purpose");
        assert_eq!(decision, Decision::Denied { message: None });
    }

    #[test]
    fn an_answer_names_an_option_by_its_place() {
        let all = options(&["allow_once", "allow_always", "reject_once"]);
        let (sent, decision) = outcome(&all, Choice::Option(1)).unwrap();
        assert_eq!(picked(&sent).as_deref(), Some("allow_always"));
        assert_eq!(
            decision,
            Decision::Allowed {
                always: true,
                edited: false
            }
        );
        assert!(outcome(&all, Choice::Option(3)).is_err(), "an option the request lacks");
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
