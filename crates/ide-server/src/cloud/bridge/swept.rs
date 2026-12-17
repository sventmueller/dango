//! What an earlier run of the bridge left in iCloud (F14): it tracked its thread records, notices, details and receipts
//! only in memory, so at its start the bridge takes them over by a query, to update or delete them as its own.

use ide_cloud::{Priority, Value};
use ide_companion::{ASK_TYPE, DETAIL_AT, DETAIL_TYPE, RECEIPT_TYPE, THREAD_TYPE, WAIT_TYPE};

use super::super::store::{Error, Found, Store};
use super::{Bridge, now_ms};

impl<S: Store> Bridge<S> {
    /// Takes over the records an earlier run wrote, once per run: thread records count as written with unknown
    /// content, so a current one is written again and one of an ended session deleted; notices, details and receipts
    /// go once their lifetime from when they were written ended.
    pub(super) fn take_over(&mut self) -> Result<(), Error> {
        if self.taken_over {
            return Ok(());
        }
        let now = now_ms();
        for found in self.cloud.query(Priority::Bulk, THREAD_TYPE, &[])? {
            if found.kind == THREAD_TYPE && found.name.starts_with("thread-") && self.ours(&found) {
                self.threads.entry(found.name).or_default();
            }
        }
        for kind in [WAIT_TYPE, ASK_TYPE, DETAIL_TYPE, RECEIPT_TYPE] {
            for found in self.cloud.query(Priority::Bulk, kind, &[DETAIL_AT])? {
                let any_server = kind == RECEIPT_TYPE || (kind == DETAIL_TYPE && found.name.starts_with("detail-"));
                if found.kind != kind || !(any_server || self.ours(&found)) {
                    continue;
                }
                if kind == WAIT_TYPE || kind == ASK_TYPE {
                    self.waits.insert(found.name.clone());
                }
                if !self.written.iter().any(|(name, _)| *name == found.name) {
                    let at = written_at(&found).unwrap_or(now);
                    self.written.push((found.name, at));
                }
            }
        }
        self.taken_over = true;
        Ok(())
    }

    /// Whether `found` is a record of this server's, whose name holds its prefix.
    fn ours(&self, found: &Found) -> bool {
        found.name.contains(&format!("-{}-", self.ids.prefix))
    }
}

/// When `found` was written, in milliseconds since 1970.
fn written_at(found: &Found) -> Option<f64> {
    let field = (found.fields.iter()).find_map(|(key, value)| match value {
        Value::Number(at) if key == DETAIL_AT => Some(*at),
        _ => None,
    });
    field.or_else(|| found.modified.map(|seconds| seconds * 1000.0))
}
