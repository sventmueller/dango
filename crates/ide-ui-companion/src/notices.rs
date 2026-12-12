//! The notices beyond a waiting request (E251): an agent finished after a while (E285), an order waits for the user, a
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
    /// How long each agent session works in the cycle that its next finish ends.
    running: RefCell<HashMap<String, Cycle>>,
}

/// An agent session's work since it last finished, in milliseconds since 1970.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Cycle {
    /// When it started running.
    since: u64,
    /// When it last stopped running, `None` while it runs.
    until: Option<u64>,
}

impl Cycle {
    /// Whether it ran long enough by `now` for its end to be worth a notice.
    fn long(self, now: u64) -> bool {
        self.until.unwrap_or(now).saturating_sub(self.since) >= LONG_RUN_MS
    }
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

/// The notices the step from `before` to `after` at `now` gives; `running` keeps how long each agent session worked
/// since it last finished. An agent is done when the Mac counted a finish (E285), not when its status went idle,
/// which a subagent's end or a pause between turns does too. A session or workspace not in `before` gives none, so a
/// launch does not repeat what already was.
pub(super) fn between(
    before: Option<&Snapshot>,
    after: &Snapshot,
    running: &mut HashMap<String, Cycle>,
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
            Kind::Agent => {
                let finished = was.is_some_and(|was| session.finished > was.finished);
                if finished && running.remove(&session.id).is_some_and(|cycle| cycle.long(now)) {
                    told.push(Told {
                        notice: Notice::Done(session.id.clone()),
                        title,
                        text: t("Der Agent ist fertig.").to_owned(),
                        target: session.id.clone(),
                    });
                }
                note_run(running, &session.id, session.status == Status::Running, now);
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

/// Notes in `running` whether session `id` runs at `now`: a run starts or goes on its cycle, a stop ends it for now.
fn note_run(running: &mut HashMap<String, Cycle>, id: &str, runs: bool, now: u64) {
    match running.get_mut(id) {
        Some(cycle) if runs => cycle.until = None,
        Some(cycle) => {
            cycle.until.get_or_insert(now);
        }
        None if runs => {
            running.insert(
                id.to_owned(),
                Cycle {
                    since: now,
                    until: None,
                },
            );
        }
        None => {}
    }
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
            finished: 0,
        }
    }

    fn snapshot(ci: Option<Status>, sessions: Vec<Session>) -> Snapshot {
        Snapshot {
            workspaces: vec![workspace(ci)],
            sessions,
            ..Snapshot::default()
        }
    }

    fn agent(status: Status, finished: u64) -> Snapshot {
        let mut session = session("m-1-2", Kind::Agent, status);
        session.finished = finished;
        snapshot(None, vec![session])
    }

    #[test]
    fn an_agent_that_ran_long_enough_is_done_once_the_mac_counts_its_finish() {
        let mut running = HashMap::new();
        let first = agent(Status::Running, 0);
        assert!(between(None, &first, &mut running, 1_000).is_empty());
        let idle = agent(Status::Idle, 0);
        assert!(
            between(Some(&first), &idle, &mut running, 1_000 + LONG_RUN_MS).is_empty(),
            "going idle alone is no finish"
        );
        let finished = agent(Status::Idle, 1);
        let told = between(Some(&idle), &finished, &mut running, 25_000 + LONG_RUN_MS);
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].notice, Notice::Done("m-1-2".into()));
        assert_eq!(told[0].title, "app · m-1-2");
        assert!(running.is_empty());
        assert!(between(Some(&finished), &finished, &mut running, 90_000).is_empty());
    }

    #[test]
    fn a_short_run_and_a_count_without_a_run_give_no_notice() {
        let mut running = HashMap::new();
        let first = agent(Status::Running, 0);
        between(None, &first, &mut running, 50_000);
        let idle = agent(Status::Idle, 0);
        between(Some(&first), &idle, &mut running, 60_000);
        let finished = agent(Status::Idle, 1);
        assert!(
            between(Some(&idle), &finished, &mut running, 90_000).is_empty(),
            "ten seconds of work, however long the settle took"
        );
        let again = agent(Status::Idle, 2);
        assert!(between(Some(&finished), &again, &mut running, 200_000).is_empty());
    }

    #[test]
    fn a_pause_between_turns_belongs_to_the_cycle_until_the_finish() {
        let mut running = HashMap::new();
        let runs = agent(Status::Running, 0);
        let idle = agent(Status::Idle, 0);
        between(None, &runs, &mut running, 0);
        between(Some(&runs), &idle, &mut running, 20_000);
        between(Some(&idle), &runs, &mut running, 25_000);
        between(Some(&runs), &idle, &mut running, 40_000);
        let finished = agent(Status::Idle, 1);
        assert_eq!(between(Some(&idle), &finished, &mut running, 60_000).len(), 1);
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
