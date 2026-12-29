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

/// How long a notice iCloud did not take is tried again; what happened longer ago is no news any more.
const LATEST_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;

/// What the notices remember between two snapshots.
#[derive(Default)]
pub(super) struct Notices {
    before: Option<Snapshot>,
    running: HashMap<String, Cycle>,
    /// The notices iCloud did not take, with when they arose; a save whose answer was lost may have arrived, so each
    /// keeps its record.
    unsent: Vec<(Save, f64)>,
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
        if !hub.connected().with_windows().is_empty() {
            notices.unsent.clear();
            return Ok(());
        }
        notices.unsent.extend((millis..).zip(told).map(|(n, told)| {
            let fields = vec![
                (WAIT_TITLE.to_owned(), Value::Text(told.title)),
                (WAIT_TEXT.to_owned(), Value::Text(told.text)),
                (WAIT_SESSION.to_owned(), Value::Text(told.target)),
            ];
            ((WAIT_TYPE.to_owned(), told.notice.record(n), fields), now)
        }));
        notices.unsent.retain(|(_, arose)| now - arose <= LATEST_MS);
        if notices.unsent.is_empty() || hub.keeps_quiet() {
            return Ok(());
        }
        let saves: Vec<Save> = notices.unsent.iter().map(|(save, _)| save.clone()).collect();
        self.written
            .retain(|(name, _)| !saves.iter().any(|(_, record, _)| record == name));
        self.written
            .extend(saves.iter().map(|(_, record, _)| (record.clone(), now)));
        for request in super::requests(saves) {
            self.cloud.save_all(Priority::State, &request)?;
            let sent = |record: &str| request.iter().any(|(_, name, _)| name == record);
            (self.notices.unsent).retain(|((_, record, _), _)| !sent(record));
        }
        Ok(())
    }
}
