//! The self-test's hooks of the crate's root.

use super::Host;
use super::calls::ASK;

/// The agent's ids of the server's sessions, for the self-test's report.
pub fn server_session_ids(cx: &dyn Host) -> Vec<(u64, Option<String>)> {
    let Some(client) = cx.client() else {
        return Vec::new();
    };
    let list = client.session_list(ASK);
    list.map_or_else(|_| Vec::new(), |list| list.sessions)
        .into_iter()
        .map(|entry| (entry.id, entry.resume))
        .collect()
}
