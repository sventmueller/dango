//! The notices beyond a waiting request (E251): an agent finished after a while (E285), an order waits for the user, a
//! pipeline of the current branch failed. Each comes from comparing two snapshots and goes as a `Wait` record of its
//! own, which the Mac removes after ten minutes.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ide_agent_host::notices::{Cycle, between};
use ide_cloud::Value;
use ide_companion::{Snapshot, WAIT_SESSION, WAIT_TEXT, WAIT_TITLE, WAIT_TYPE};
use ide_core::main_thread::main_after;

use crate::{Link, State};

/// How long a notice's record stays.
const LIFETIME: Duration = Duration::from_secs(10 * 60);

/// What the notices remember between two snapshots.
#[derive(Default)]
pub(super) struct Notices {
    before: RefCell<Option<Snapshot>>,
    /// How long each agent session works in the cycle that its next finish ends.
    running: RefCell<HashMap<String, Cycle>>,
}

fn millis_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
}

/// Writes the notices the step to `snapshot` gives, each removed again after ten minutes.
pub(super) fn publish(cx: &State, link: &Link, snapshot: &Snapshot) {
    let notices = &cx.notices;
    let now = millis_now();
    let told = between(
        notices.before.borrow().as_ref(),
        snapshot,
        &mut notices.running.borrow_mut(),
        now,
    );
    notices.before.replace(Some(snapshot.clone()));
    for (n, told) in (now..).zip(told) {
        // Beyond the notifications a minute these go untold; the overview on the iPhone still shows them (E275).
        #[expect(clippy::cast_precision_loss, reason = "milliseconds since 1970 stay far below 2^53")]
        if !cx.alerts.borrow_mut().allow(n as f64) {
            continue;
        }
        let record = told.notice.record(n);
        let fields = [
            (WAIT_TITLE, Value::Text(told.title)),
            (WAIT_TEXT, Value::Text(told.text)),
            (WAIT_SESSION, Value::Text(told.target)),
        ];
        link.cloud.save(WAIT_TYPE, &record, &fields, |done| {
            if let Err(why) = done {
                ide_core::diag::report("writing a notice for the iPhone", why);
            }
        });
        let back = crate::Back;
        main_after(LIFETIME, move || {
            back.with(|cx| {
                if let Some(link) = cx.link() {
                    link.cloud.delete(&record, |done| {
                        if let Err(why) = done {
                            ide_core::diag::report("removing a notice for the iPhone", why);
                        }
                    });
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use ide_companion::{CiSummary, Status, Workspace};

    use super::*;

    fn snapshot(ci: Option<Status>, sessions: Vec<ide_companion::Session>) -> Snapshot {
        let workspace = Workspace {
            served: None,
            id: "m-1".into(),
            name: "app".into(),
            path: "~/app".into(),
            mac: "Mac".into(),
            remote: None,
            agents: Vec::new(),
            trusted: true,
            runs_untrusted: false,
            orders: true,
            git: None,
            ci: ci.map(|status| CiSummary {
                status,
                end: ide_companion::CiEnd::Success,
                text: String::new(),
            }),
        };
        Snapshot {
            workspaces: vec![workspace],
            sessions,
            ..Snapshot::default()
        }
    }

    #[test]
    fn a_pipeline_that_failed_is_written_as_a_notice_for_the_iphone() {
        let stage = crate::testing::stage(Vec::new());
        let (cx, fake) = stage.linked("mac");
        let link = cx.link().unwrap();
        publish(&cx, link, &snapshot(Some(Status::Running), Vec::new()));
        assert!(fake.calls().is_empty(), "the first snapshot only sets what was");
        publish(&cx, link, &snapshot(Some(Status::Failed), Vec::new()));
        let calls = fake.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].name.starts_with("ci-m-1-"), "{}", calls[0].name);
        assert_eq!(calls[0].kind, WAIT_TYPE);
        let text = |key: &str| {
            (calls[0].fields.iter())
                .find(|(name, _)| name == key)
                .and_then(|(_, value)| value.text().map(str::to_owned))
        };
        assert_eq!(text(WAIT_TITLE).as_deref(), Some("app · CI"));
        assert_eq!(text(WAIT_SESSION).as_deref(), Some("m-1"));
        publish(&cx, link, &snapshot(Some(Status::Failed), Vec::new()));
        assert_eq!(fake.calls().len(), 1, "a pipeline that stays failed is told once");
    }
}
