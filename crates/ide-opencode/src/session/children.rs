//! The sessions the session's subagents run in (OpenCode's task tool starts one with the session as its parent):
//! their permissions and forms wait for the user as the session's own do, labelled with the subagent, and their
//! answers go to the subagent's session.

use std::sync::Arc;

use serde_json::Value;

use super::{Shared, open};
use crate::http::encode;
use crate::mapping::text;

/// How many parents up a session may be the session's own subagent's subagent.
const DEPTH: usize = 8;

/// Who asks a request: the session itself, one of its subagents by session and name, or a session the session does
/// not know yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Origin {
    Own,
    Child(String, String),
    Unknown,
}

/// Who the session `session` is to the session.
pub(super) fn origin(shared: &Shared, session: &str) -> Origin {
    let state = shared.core.state();
    if state.session_id.as_deref() == Some(session) {
        return Origin::Own;
    }
    match state.children.get(session) {
        Some(name) => Origin::Child(session.to_string(), name.clone()),
        None => Origin::Unknown,
    }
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
/// resumed, and learns it when it does; reads on the calling thread.
pub(super) fn learn(shared: &Arc<Shared>, session: &str) -> Origin {
    let mut current = session.to_string();
    let mut shown = None;
    for _ in 0..DEPTH {
        let Ok(info) = shared
            .request_now("GET", &format!("/api/session/{}", encode(&current)), None)
            .and_then(|answer| open::data(answer, "session.get"))
        else {
            return Origin::Unknown;
        };
        let shown = shown.get_or_insert_with(|| name(&info, session)).clone();
        let Some(parent) = text(&info, "parentID") else {
            return Origin::Unknown;
        };
        let mut state = shared.core.state();
        if state.session_id.as_deref() == Some(parent) || state.children.contains_key(parent) {
            state.children.insert(session.to_string(), shown.clone());
            return Origin::Child(session.to_string(), shown);
        }
        current = parent.to_string();
    }
    Origin::Unknown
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
