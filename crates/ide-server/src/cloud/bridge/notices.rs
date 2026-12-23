//! The notices beyond a waiting request (E251) from the server's snapshots: an agent finished after a while, an order
//! waits, a pipeline failed. The bridge tells them only while no Mac app is connected, which tells those of what its
//! windows show.

use std::collections::HashMap;

use ide_agent_host::notices::{Cycle, between};
use ide_cloud::{Priority, Value};
use ide_companion::{Snapshot, WAIT_SESSION, WAIT_TEXT, WAIT_TITLE, WAIT_TYPE};

use super::super::Host;
use super::super::store::{Error, Save, Store};
use super::Bridge;

/// What the notices remember between two snapshots.
#[derive(Default)]
pub(super) struct Notices {
    before: Option<Snapshot>,
    running: HashMap<String, Cycle>,
}

impl<S: Store> Bridge<S> {
    /// Writes the notices the step to `shown` at `now` gives, deleted again with the other notices.
    pub(super) fn tell(&mut self, hub: &dyn Host, shown: &Snapshot, now: f64) -> Result<(), Error> {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "milliseconds since 1970"
        )]
        let millis = now as u64;
        let notices = &mut self.notices;
        let told = between(notices.before.as_ref(), shown, &mut notices.running, millis);
        notices.before = Some(shown.clone());
        if told.is_empty() || !hub.connected().with_windows().is_empty() {
            return Ok(());
        }
        let saves: Vec<Save> = (millis..)
            .zip(told)
            .map(|(n, told)| {
                let record = told.notice.record(n);
                self.written.push((record.clone(), now));
                let fields = vec![
                    (WAIT_TITLE.to_owned(), Value::Text(told.title)),
                    (WAIT_TEXT.to_owned(), Value::Text(told.text)),
                    (WAIT_SESSION.to_owned(), Value::Text(told.target)),
                ];
                (WAIT_TYPE.to_owned(), record, fields)
            })
            .collect();
        self.cloud.save_all(Priority::State, &saves)
    }
}
