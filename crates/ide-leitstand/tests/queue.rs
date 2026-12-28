//! Four orders in stage 3 (E174, E168), with Claude and Codex ready so a planner and a reviewer of another vendor take
//! part: of two whose path scopes overlap the second waits and says for which, two with disjoint scopes build side by
//! side, and accepting all four at once takes them over one at a time, in the order they were accepted.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

#[expect(dead_code, reason = "nothing in this test asks as a client does")]
mod app;

use std::collections::BTreeMap;

use app::App;
use ide_factory::event::Phase;
use ide_factory::options::NewOrder;
use ide_factory::routing::Agent;
use ide_factory::{OrderId, Role, Station, WaitReason};
use ide_leitstand::Command;
use ide_session::{End, Script, ScriptTurn, Step};

const CRITERION: &str = "the file says hello";

/// An order: its title, its path scope and the file its builder writes.
type Planned = (&'static str, &'static str, &'static str);

const OVERLAPPING: [Planned; 2] = [
    ("Gemeinsam A", "shared/**", "shared/a.txt"),
    ("Gemeinsam B", "shared/b.txt", "shared/b.txt"),
];
const DISJOINT: [Planned; 2] = [("Getrennt C", "c/**", "c/c.txt"), ("Getrennt D", "d/**", "d/d.txt")];

fn main() {
    let app = App::start(("README.md", "# Queue\n"), &[Agent::Claude, Agent::Codex], |_| {
        scripts()
    });
    let mut ids = Vec::from(overlapping(&app));
    ids.extend(disjoint(&app));
    take_over_all(&app, &ids);
    app.quit();
}

/// A turn that says `text` and succeeds.
fn saying(text: &str) -> ScriptTurn {
    ScriptTurn::new(vec![Step::Say(text.into())], End::Succeed)
}

/// The planner's specification for every order, the reviewer's verdict for every round, and each builder's file.
fn scripts() -> BTreeMap<(String, Role), Script> {
    let spec = format!("# Spec\n\n## Criteria\n- {CRITERION}\n\n## Risk\nlow\n");
    let verdict = r#"{"criteria":[{"id":"K1","verdict":"met","reason":"the file says hello"}],"findings":[]}"#;
    let builders = OVERLAPPING.into_iter().chain(DISJOINT).map(|(title, _, file)| {
        let steps = vec![
            Step::Say("I confirm the criteria.".into()),
            Step::Write {
                path: file.into(),
                contents: "hello\n".into(),
            },
            Step::Say("Done.".into()),
        ];
        let script = Script::new(vec![ScriptTurn::new(steps, End::Succeed)]);
        ((title.to_string(), Role::Builder), script)
    });
    let every_order = [
        ((String::new(), Role::Planner), Script::new(vec![saying(&spec)])),
        ((String::new(), Role::Reviewer), Script::new(vec![saying(verdict); 3])),
    ];
    builders.chain(every_order).collect()
}

/// Starts `orders` and approves their specifications in one go, so none builds before the factory saw them all.
fn build(app: &App, orders: [Planned; 2]) -> [OrderId; 2] {
    let ids = orders.map(|(title, scope, _)| {
        app.new_order(NewOrder {
            title: title.into(),
            goal: format!("Write hello into the file of {title}."),
            criteria: format!("- {CRITERION}\n"),
            scope: vec![scope.into()],
            ..NewOrder::default()
        })
    });
    all_wait_for(app, &ids, &WaitReason::SpecApproval);
    for id in &ids {
        app.command(Command::Approve(id.clone()));
    }
    ids
}

fn all_wait_for(app: &App, ids: &[OrderId], reason: &WaitReason) {
    app.until(&format!("every order waits for {reason:?}"), || {
        ids.iter().all(|id| app.waits_for(id, reason))
    });
}

/// When `id` first entered `station`, wall clock.
fn entered(app: &App, id: &OrderId, station: Station) -> u64 {
    let at = app.order(id, |o| {
        o.visits().iter().find(|v| v.station == station).map(|v| v.at.wall)
    });
    at.flatten()
        .unwrap_or_else(|| panic!("never entered {station:?}: {}", app.states()))
}

fn overlapping(app: &App) -> [OrderId; 2] {
    let ids = build(app, OVERLAPPING);
    let words = app
        .leitstand()
        .detail(&app.root, &ids[1])
        .map(|d| d.condition().to_string());
    assert!(
        words.as_deref().is_some_and(|words| words.contains(OVERLAPPING[0].0)),
        "the waiting order names the one whose path scope it overlaps: {words:?}"
    );
    all_wait_for(app, &ids, &WaitReason::Acceptance);
    ids
}

/// With the first two waiting for acceptance, which holds no scope, the next two may build at once.
fn disjoint(app: &App) -> [OrderId; 2] {
    let ids = build(app, DISJOINT);
    all_wait_for(app, &ids, &WaitReason::Acceptance);
    for (one, other) in [(0, 1), (1, 0)] {
        assert!(
            entered(app, &ids[one], Station::Build) <= entered(app, &ids[other], Station::Acceptance),
            "each began to build before the other was done: {}",
            app.states()
        );
    }
    ids
}

fn take_over_all(app: &App, ids: &[OrderId]) {
    for id in ids {
        app.accept(id, Vec::new());
    }
    let in_phase = |id: &OrderId, test: fn(&Phase) -> bool| app.order(id, |o| test(&o.phase())) == Some(true);
    let queued: Vec<bool> = ids.iter().map(|id| in_phase(id, |p| *p == Phase::Queue)).collect();
    assert_eq!(
        queued,
        [false, true, true, true],
        "one is taken over and the others queue: {}",
        app.states()
    );
    app.until("every order is taken over", || {
        let working = ids.iter().filter(|id| {
            app.order(id, |o| {
                o.station() == Station::TakeOver
                    && !o.work().taken_over()
                    && !matches!(o.phase(), Phase::Queue | Phase::Idle)
            }) == Some(true)
        });
        assert!(working.count() <= 1, "one take-over at a time: {}", app.states());
        ids.iter()
            .all(|id| app.order(id, |o| o.station() == Station::Done) == Some(true))
    });
    let done: Vec<u64> = ids.iter().map(|id| entered(app, id, Station::Done)).collect();
    assert!(done.is_sorted(), "taken over in the order they were accepted: {done:?}");
    for (title, _, file) in OVERLAPPING.into_iter().chain(DISJOINT) {
        let text = std::fs::read_to_string(app.root.join(file)).ok();
        assert_eq!(
            text.as_deref(),
            Some("hello\n"),
            "{title} is in the working copy after all take-overs"
        );
    }
}
