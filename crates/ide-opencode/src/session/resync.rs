//! Catching up with the server after a gap in the event stream (`docs/phase-13.md`, C62): the session's
//! messages, the requests that wait and its totals are read again, and the thread is rebuilt from them as a resumed one
//! is.

use std::sync::Arc;
use std::time::SystemTime;

use ide_agent_core::asks::withdrawn;
use ide_thread::Update;
use serde_json::Value;

use super::payload::SessionHead;
use super::{Reply, Session, SessionError, Shared, open, reply, unit};
use crate::http::{READ_TIMEOUT, encode};

impl Session {
    /// Reads the session's messages, its waiting permissions and forms and its `Session.Info` from the server again,
    /// on a thread of its own, and rebuilds the thread from them: a turn whose end the gap swallowed ends, requests
    /// that came meanwhile wait, the totals are the server's. The title stays when the server names none.
    pub fn resync(&self) -> Reply<()> {
        let (answering, reply) = reply::pair(unit, READ_TIMEOUT);
        let shared = self.shared.clone();
        ide_core::thread::detach_answering(
            "opencode-resync",
            answering,
            move |answering| answering.answer(resync(&shared).map(|()| Value::Null)),
            |answering, error| answering.answer(Err(SessionError::NotStarted(ide_agent_core::Cause::new(error)))),
        );
        reply
    }
}

fn resync(shared: &Arc<Shared>) -> Result<(), SessionError> {
    let id = shared.core.state().session_id.clone().ok_or(SessionError::Closed)?;
    let info = open::data(
        shared.request_now("GET", &format!("/api/session/{}", encode(&id)), None)?,
        "session.get",
    )?;
    let messages = open::messages(shared, &id)?;
    let stale = shared.core.change(|state| {
        let title = ide_agent_core::json::read::<SessionHead>(&info)
            .title
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| state.thread.title().to_string());
        let stale = state.asks.take_where(|offer| offer.sending.is_none());
        let mut updates = state.mapper.history(&messages, SystemTime::now());
        if !title.is_empty() {
            updates.push(Update::Title(title));
        }
        updates.push(Update::Session(id));
        updates.extend(state.mapper.resynced(&info, SystemTime::now()));
        (updates, stale)
    });
    open::waiting_requests(shared)?;
    shared.core.update(|state| {
        let gone = stale.into_iter().filter(|(id, _)| !state.asks.contains(id));
        gone.map(|(_, offer)| withdrawn(offer.key)).collect()
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use ide_thread::Decision;

    use ide_agent_core::Asks;

    use crate::requests::{AskKind, Offer};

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
        let mut asks = Asks::default();
        asks.insert("per_1", offer(None));
        asks.insert("per_2", offer(Some(Decision::Denied { message: None })));
        let taken = asks.take_where(|offer| offer.sending.is_none());
        assert_eq!(taken.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(), ["per_1"]);
        assert!(asks.contains("per_2") && asks.len() == 1);
    }
}
