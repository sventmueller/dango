//! Catching up with the server after a gap in the event stream (`docs/phase-13.md`, C62): the session's
//! messages, the requests that wait and its totals are read again, and the thread is rebuilt from them as a resumed one
//! is.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::SystemTime;

use ide_thread::Update;
use serde_json::Value;

use super::payload::SessionHead;
use super::{Reply, Session, SessionError, Shared, open, unit};
use crate::http::encode;
use crate::requests::{self, Offer};

impl Session {
    /// Reads the session's messages, its waiting permissions and forms and its `Session.Info` from the server again,
    /// on a thread of its own, and rebuilds the thread from them: a turn whose end the gap swallowed ends, requests
    /// that came meanwhile wait, the totals are the server's. The title stays when the server names none.
    pub fn resync(&self) -> Reply<()> {
        let (tx, reply) = Reply::channel(unit);
        let shared = self.shared.clone();
        let spawned = std::thread::Builder::new()
            .name("opencode-resync".into())
            .spawn(move || drop(tx.send(resync(&shared).map(|()| Value::Null))));
        match spawned {
            Ok(_) => reply,
            Err(error) => Reply::failed(SessionError::NotStarted(ide_agent_core::Cause::new(error)), unit),
        }
    }
}

fn resync(shared: &Arc<Shared>) -> Result<(), SessionError> {
    let id = shared.core.state().session_id.clone().ok_or(SessionError::Closed)?;
    let info = open::data(
        shared.request_now("GET", &format!("/api/session/{}", encode(&id)), None)?,
        "session.get",
    )?;
    let messages = open::messages(shared, &id)?;
    let (updates, stale) = {
        let mut state = shared.core.state();
        let state = &mut *state;
        let title = ide_agent_core::json::read::<SessionHead>(&info)
            .title
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| state.thread.title().to_string());
        let stale = unsent(&mut state.asks);
        let mut updates = state.mapper.history(&messages, SystemTime::now());
        if !title.is_empty() {
            updates.push(Update::Title(title));
        }
        updates.push(Update::Session(id));
        updates.extend(state.mapper.resynced(&info, SystemTime::now()));
        (updates, stale)
    };
    shared.core.apply(updates);
    open::waiting_requests(shared)?;
    let withdrawn: Vec<Update> = {
        let state = shared.core.state();
        (stale.into_iter())
            .filter(|(id, _)| !state.asks.contains_key(id))
            .map(|(_, offer)| requests::withdrawn(offer))
            .collect()
    };
    shared.core.apply(withdrawn);
    Ok(())
}

/// Takes the requests out of `asks` that no answer is on its way to; those with one stay, so that reading the waiting
/// requests again neither makes them answerable twice nor forgets the answer.
fn unsent(asks: &mut HashMap<String, Offer>) -> Vec<(String, Offer)> {
    let ids: Vec<String> = (asks.iter())
        .filter(|(_, offer)| offer.sending.is_none())
        .map(|(id, _)| id.clone())
        .collect();
    ids.into_iter().filter_map(|id| asks.remove_entry(&id)).collect()
}

#[cfg(test)]
mod tests {
    use ide_thread::Decision;

    use super::*;
    use crate::requests::AskKind;

    #[test]
    fn reading_the_requests_again_keeps_those_with_an_answer_on_its_way() {
        let offer = |sending: Option<Decision>| Offer {
            kind: AskKind::Permission,
            picks: Vec::new(),
            key: "k".into(),
            item: None,
            session: None,
            sending,
        };
        let mut asks = HashMap::from([
            ("per_1".to_string(), offer(None)),
            ("per_2".to_string(), offer(Some(Decision::Denied { message: None }))),
        ]);
        let taken: Vec<String> = unsent(&mut asks).into_iter().map(|(id, _)| id).collect();
        assert_eq!(taken, ["per_1"]);
        assert_eq!(asks.keys().collect::<Vec<_>>(), ["per_2"]);
    }
}
