//! The notices beyond a waiting request (E251): an agent finished after a while, an order waits for the user, a
//! pipeline of the current branch failed. Each comes from comparing two snapshots and goes as a `Wait` record of its
//! own, which the Mac removes after ten minutes.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ide_cloud::Value;
use ide_companion::{Kind, Notice, Snapshot, Status, WAIT_SESSION, WAIT_TEXT, WAIT_TITLE, WAIT_TYPE};
use ide_core::main_thread::main_after;
use splat_i18n::t;

use crate::{Link, State};

/// How long an agent has to work before its end is worth a notice, in milliseconds.
const LONG_RUN_MS: u64 = 30_000;
/// How long a notice's record stays.
const LIFETIME: Duration = Duration::from_secs(10 * 60);

/// What the notices remember between two snapshots.
#[derive(Default)]
pub(super) struct Notices {
    before: RefCell<Option<Snapshot>>,
    /// Since when each agent session runs, in milliseconds since 1970.
    running: RefCell<HashMap<String, u64>>,
}

/// A notice to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Told {
    pub(super) notice: Notice,
    pub(super) title: String,
    pub(super) text: String,
    /// The session, or for a pipeline the workspace, a tap opens.
    pub(super) target: String,
}

/// The notices the step from `before` to `after` at `now` gives; `running` keeps since when each agent session runs.
/// A session or workspace not in `before` gives none, so a launch does not repeat what already was.
pub(super) fn between(
    before: Option<&Snapshot>,
    after: &Snapshot,
    running: &mut HashMap<String, u64>,
    now: u64,
) -> Vec<Told> {
    let mut told = Vec::new();
    let name_of = |workspace: &str| {
        (after.workspaces.iter())
            .find(|w| w.id == workspace)
            .map(|w| w.name.clone())
            .unwrap_or_default()
    };
    for session in &after.sessions {
        let was = before.and_then(|b| b.sessions.iter().find(|s| s.id == session.id));
        let title = format!("{} · {}", name_of(&session.workspace), session.title);
        match session.kind {
            Kind::Agent if session.status == Status::Running => {
                running.entry(session.id.clone()).or_insert(now);
            }
            Kind::Agent => {
                let since = running.remove(&session.id);
                let long = since.is_some_and(|since| now.saturating_sub(since) >= LONG_RUN_MS);
                if long && session.status == Status::Idle && was.is_some_and(|w| w.status == Status::Running) {
                    told.push(Told {
                        notice: Notice::Done(session.id.clone()),
                        title,
                        text: t("Der Agent ist fertig.").to_owned(),
                        target: session.id.clone(),
                    });
                }
            }
            Kind::Order if session.status == Status::Waiting && was.is_some_and(|w| w.status != Status::Waiting) => {
                let text = if session.detail.is_empty() {
                    t("Der Auftrag wartet auf dich.").to_owned()
                } else {
                    session.detail.clone()
                };
                told.push(Told {
                    notice: Notice::Order(session.id.clone()),
                    title,
                    text,
                    target: session.id.clone(),
                });
            }
            Kind::Order | Kind::Terminal => {}
        }
    }
    running.retain(|id, _| after.sessions.iter().any(|s| s.id == *id));
    for workspace in &after.workspaces {
        let Some(ci) = workspace.ci.as_ref().filter(|ci| ci.status == Status::Failed) else {
            continue;
        };
        let was = before
            .and_then(|b| b.workspaces.iter().find(|w| w.id == workspace.id))
            .and_then(|w| w.ci.as_ref());
        if was.is_some_and(|was| was.status != Status::Failed) {
            told.push(Told {
                notice: Notice::Ci(workspace.id.clone()),
                title: format!("{} · CI", workspace.name),
                text: if ci.text.is_empty() {
                    t("Die Pipeline ist fehlgeschlagen.").to_owned()
                } else {
                    ci.text.clone()
                },
                target: workspace.id.clone(),
            });
        }
    }
    told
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
    use ide_companion::{CiSummary, Session, Workspace};

    use super::*;

    fn workspace(ci: Option<Status>) -> Workspace {
        Workspace {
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
                text: String::new(),
            }),
        }
    }

    fn session(id: &str, kind: Kind, status: Status) -> Session {
        Session {
            id: id.into(),
            workspace: "m-1".into(),
            kind,
            title: id.into(),
            detail: String::new(),
            status,
            agent: None,
        }
    }

    fn snapshot(ci: Option<Status>, sessions: Vec<Session>) -> Snapshot {
        Snapshot {
            workspaces: vec![workspace(ci)],
            sessions,
            ..Snapshot::default()
        }
    }

    #[test]
    fn an_agent_that_ran_long_enough_is_done_and_a_short_one_is_not() {
        let mut running = HashMap::new();
        let first = snapshot(None, vec![session("m-1-2", Kind::Agent, Status::Running)]);
        assert!(between(None, &first, &mut running, 1_000).is_empty());
        let idle = snapshot(None, vec![session("m-1-2", Kind::Agent, Status::Idle)]);
        let told = between(Some(&first), &idle, &mut running, 1_000 + LONG_RUN_MS);
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].notice, Notice::Done("m-1-2".into()));
        assert_eq!(told[0].title, "app · m-1-2");
        assert!(running.is_empty());

        between(Some(&idle), &first, &mut running, 50_000);
        assert!(between(Some(&first), &idle, &mut running, 60_000).is_empty());
    }

    #[test]
    fn an_order_that_starts_waiting_and_a_failing_pipeline_give_notices() {
        let mut running = HashMap::new();
        let before = snapshot(
            Some(Status::Running),
            vec![session("m-1-order-o1", Kind::Order, Status::Running)],
        );
        let after = snapshot(
            Some(Status::Failed),
            vec![session("m-1-order-o1", Kind::Order, Status::Waiting)],
        );
        let told = between(Some(&before), &after, &mut running, 1);
        let notices: Vec<Notice> = told.iter().map(|t| t.notice.clone()).collect();
        assert_eq!(
            notices,
            [Notice::Order("m-1-order-o1".into()), Notice::Ci("m-1".into())]
        );
        assert!(between(Some(&after), &after, &mut running, 2).is_empty());
        assert!(between(None, &after, &mut running, 3).is_empty());
        let unread = snapshot(None, Vec::new());
        assert!(between(Some(&unread), &after, &mut running, 4).is_empty());
    }
}
