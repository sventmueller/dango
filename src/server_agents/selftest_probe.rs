//! The self-test's hooks of `server_agents.rs` and its parts.

pub(crate) use super::asleep::selftest_probe::*;
use super::{ASK, AppContext};

/// The agent's ids of the server's sessions, for the self-test's report.
pub(crate) fn server_session_ids(cx: &AppContext) -> Vec<(u64, Option<String>)> {
    let Some(client) = cx.server().client() else {
        return Vec::new();
    };
    let list = client.session_list(ASK);
    list.map_or_else(|_| Vec::new(), |list| list.sessions)
        .into_iter()
        .map(|entry| (entry.id, entry.resume))
        .collect()
}
