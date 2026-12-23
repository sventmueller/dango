//! The sessions the session's subagents run in (OpenCode's task tool starts one with the session as its parent):
//! their permissions and forms wait for the user as the session's own do, labelled with the subagent, and their
//! answers go to the subagent's session.

use std::time::Duration;

use serde_json::Value;

use super::{OpenCodeError, SessionError, Shared, open};
use crate::http::encode;
use crate::mapping::text;

/// How many parents up a session may be the session's own subagent's subagent.
const DEPTH: usize = 8;

/// How long to wait before the server is asked again whose a session is, after each failure.
pub(super) const AGAIN: [Duration; 3] = [
    Duration::from_millis(300),
    Duration::from_secs(1),
    Duration::from_secs(3),
];

/// Who asks a request: the session itself, one of its subagents by session and name, or a session that has nothing to
/// do with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Origin {
    Own,
    Child(String, String),
    Foreign,
}

/// Who the session `session` is to the session, where it knows.
pub(super) fn origin(shared: &Shared, session: &str) -> Option<Origin> {
    let state = shared.core.state();
    if state.session_id.as_deref() == Some(session) {
        return Some(Origin::Own);
    }
    let name = state.children.get(session)?;
    Some(Origin::Child(session.to_string(), name.clone()))
}

/// The name a subagent's session `info` (a `Session.Info` or the data of `session.created`) shows by.
fn name(info: &Value, id: &str) -> String {
    ["title", "agent", "slug"]
        .iter()
        .find_map(|field| text(info, field).filter(|t| !t.is_empty()))
        .unwrap_or(id)
        .to_string()
}

/// Learns the session `session.created` announces when the session or one of its subagents is its parent.
pub(super) fn created(shared: &Shared, data: &Value) {
    let (Some(id), Some(parent)) = (text(data, "sessionID"), text(data, "parentID")) else {
        return;
    };
    let mut state = shared.core.state();
    if state.session_id.as_deref() == Some(parent) || state.children.contains_key(parent) {
        state.children.insert(id.to_string(), name(data, id));
    }
}

/// Asks the server whether the session `session` descends from the session, such as one that started before it was
/// resumed, and learns it when it does; reads on the calling thread. A session the server does not have is foreign, and
/// any other failure leaves open whose it is.
fn learn(shared: &Shared, session: &str) -> Result<Origin, SessionError> {
    let mut current = session.to_string();
    let mut shown = None;
    for _ in 0..DEPTH {
        let answer = shared.request_now("GET", &format!("/api/session/{}", encode(&current)), None);
        let info = match answer.and_then(|answer| open::data(answer, "session.get")) {
            Ok(info) => info,
            Err(SessionError::Own(OpenCodeError::Server(error))) if error.status == 404 => return Ok(Origin::Foreign),
            Err(error) => return Err(error),
        };
        let shown = shown.get_or_insert_with(|| name(&info, session)).clone();
        let Some(parent) = text(&info, "parentID") else {
            return Ok(Origin::Foreign);
        };
        let mut state = shared.core.state();
        if state.session_id.as_deref() == Some(parent) || state.children.contains_key(parent) {
            state.children.insert(session.to_string(), shown.clone());
            return Ok(Origin::Child(session.to_string(), shown));
        }
        current = parent.to_string();
    }
    Ok(Origin::Foreign)
}

/// Whose the session `session` is, asked again after each of `pauses` while the server gives no answer; the last
/// failure where it never did.
pub(super) fn place(shared: &Shared, session: &str, pauses: &[Duration]) -> Result<Origin, SessionError> {
    let mut pauses = pauses.iter();
    loop {
        if let Some(known) = origin(shared, session) {
            return Ok(known);
        }
        let failed = match learn(shared, session) {
            Err(error) if !shared.core.is_ended() && !shared.core.is_stopping() => error,
            placed => return placed,
        };
        match pauses.next() {
            Some(pause) => std::thread::sleep(*pause),
            None => return Err(failed),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_subagent_shows_by_its_title_else_its_agent_else_its_id() {
        assert_eq!(
            name(&json!({"title": "Explore the tests", "agent": "explore"}), "ses_c"),
            "Explore the tests"
        );
        assert_eq!(name(&json!({"title": "", "agent": "explore"}), "ses_c"), "explore");
        assert_eq!(name(&json!({}), "ses_c"), "ses_c");
    }
}
