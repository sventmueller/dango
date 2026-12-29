//! What automations and the panel ask of the runtime (E598, E600, E601): an order that remembers its automation, none
//! while one is open, the issues that wait for a release, a release that lasts while the issue reads the same, and one
//! order for a released issue, never a second.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

#[expect(dead_code, reason = "no order of this test is accepted by the test's app")]
mod app;

use std::collections::BTreeMap;
use std::sync::Arc;

use app::App;
use ide_ci::{Client, Method, Recorded, candidates};
use ide_factory::options::{Elsewhere, Flow, NewOrder};
use ide_factory::release::NotReleased;
use ide_factory::routing::Agent;
use ide_factory::services::OrderServices;
use ide_factory::workflow::WORKFLOW_FILE;
use ide_factory::{Condition, OrderId};
use ide_leitstand::Command;
use ide_leitstand::wire::{
    AutomationWork, Call, Made, NoOrder, OrderStanding, OrderState, RecurringLine, ReleaseOutcome, ReleaseRefusal,
    WaitingIssues,
};

const WORKFLOW: &str = "[[gates.command]]\nname = \"check\"\nrun = \"true\"\n\n[worktree]\nsetup = \"sleep 600\"\n\n\
                        [[recurring]]\ntitle = \"Tidy\"\ngoal = \"Tidy up.\"\ncriteria = [\"check passes\"]\ninterval = \"weekly\"\n";
const REPO: &str = "https://api.github.com/repos/acme/widget";
const URL: &str = "https://github.com/acme/widget/issues/28";
const ISSUE: &str = r#"{"number":28,"title":"Crash","body":"Fix it.","state":"open","labels":[],
    "user":{"login":"octo"},"html_url":"https://github.com/acme/widget/issues/28"}"#;

fn service() -> Client {
    let list = format!("{REPO}/issues?state=open&sort=updated&direction=desc&per_page=50");
    let recorded = Recorded::new()
        .answer(Method::Get, &list, 200, &format!("[{ISSUE}]"), &[])
        .answer(Method::Get, &format!("{REPO}/issues/28"), 200, ISSUE, &[])
        .answer(
            Method::Get,
            "https://api.github.com/user",
            200,
            r#"{"login":"sam"}"#,
            &[],
        )
        .answer(
            Method::Get,
            REPO,
            200,
            r#"{"permissions":{"admin":false,"maintain":false,"push":true}}"#,
            &[],
        )
        .answer(
            Method::Get,
            REPO,
            200,
            r#"{"permissions":{"admin":false,"maintain":true,"push":true}}"#,
            &[],
        );
    let forge = candidates("git@github.com:acme/widget.git", &[]).remove(0);
    Client::new(forge, Some("t".into()), Arc::new(recorded))
}

fn main() {
    let app = App::start_with(
        (WORKFLOW_FILE, WORKFLOW),
        &[Agent::Claude],
        |_| BTreeMap::new(),
        Some(service()),
    );
    an_automation_has_one_order_at_a_time(&app);
    another_server_gets_one_order_for_an_id(&app);
    a_recurring_order_nobody_confirmed_is_listed_as_off(&app);
    an_issue_becomes_an_order_once_after_its_release(&app);
    app.quit();
}

fn work(app: &App, automation: &str, work: AutomationWork) -> Made {
    app.answer(Call::AutomationWork {
        root: app.root.clone(),
        automation: automation.into(),
        work,
        once: "c".into(),
    })
}

#[track_caller]
fn only(made: Made) -> OrderId {
    let Made::Orders { orders } = made else {
        panic!("no order: {made:?}");
    };
    assert_eq!(orders.len(), 1);
    orders[0].id.clone()
}

fn standing(app: &App, id: &OrderId) -> OrderStanding {
    let states: Option<Vec<OrderState>> = app.answer(Call::OrderStates {
        root: app.root.clone(),
        orders: vec![id.clone()],
    });
    states.unwrap()[0].standing
}

fn an_automation_has_one_order_at_a_time(app: &App) {
    let tidy = |goal: &str| AutomationWork::Order {
        title: "Tidy".into(),
        goal: goal.into(),
        flow: Flow::Single,
        criteria: Vec::new(),
    };
    let refused = work(app, "a-1", tidy(""));
    assert!(
        matches!(
            refused,
            Made::Nothing {
                why: NoOrder::Refused { .. }
            }
        ),
        "{refused:?}"
    );
    let id = only(work(app, "a-1", tidy("Remove dead code.")));
    assert_eq!(
        standing(app, &id),
        OrderStanding::Working,
        "also before it reached its factory"
    );
    let again = work(app, "a-1", tidy("Remove dead code."));
    assert!(
        matches!(&again, Made::Nothing { why: NoOrder::StillOpen { order, .. } } if *order == id),
        "{again:?}"
    );
    app.until("the order came in", || app.order(&id, |_| ()).is_some());
    let kept = app.order(&id, |o| (o.options().automation.clone(), o.options().flow));
    assert_eq!(kept, Some((Some("a-1".into()), Flow::Single)));
    app.command(Command::Abort(id.clone()));
    app.until("the order is aborted", || {
        app.order(&id, |o| *o.condition() == Condition::Aborted) == Some(true)
    });
    assert_eq!(standing(app, &id), OrderStanding::Aborted);
}

fn another_server_gets_one_order_for_an_id(app: &App) {
    let sheet = |id: &str| NewOrder {
        title: "Tidy".into(),
        goal: "Remove dead code.".into(),
        flow: Flow::Single,
        services: Some(Box::new(OrderServices {
            agent: "claude".into(),
            model: "m".into(),
            uses: Vec::new(),
            agreed: "mark".into(),
        })),
        elsewhere: Some(Box::new(Elsewhere {
            server: "ab12".into(),
            name: "evo-1".into(),
            id: id.into(),
        })),
        ..NewOrder::default()
    };
    let ask = |order: NewOrder| -> Made {
        app.answer(Call::OrderFrom {
            root: app.root.clone(),
            order: Box::new(order),
            once: "c".into(),
        })
    };
    let id = only(ask(sheet("w1")));
    assert_eq!(only(ask(sheet("w1"))), id, "also before it reached its factory");
    app.until("the order came in", || app.order(&id, |_| ()).is_some());
    assert_eq!(only(ask(sheet("w1"))), id);
    app.command(Command::Abort(id.clone()));
    app.until("the order is aborted", || {
        app.order(&id, |o| *o.condition() == Condition::Aborted) == Some(true)
    });
    assert_eq!(only(ask(sheet("w1"))), id, "an id that is over makes no second one");
    assert_ne!(only(ask(sheet("w2"))), id);
    let mut open = sheet("w3");
    open.services = None;
    assert!(
        matches!(
            ask(open),
            Made::Nothing {
                why: NoOrder::Refused { .. }
            }
        ),
        "never outside the closed environment"
    );
}

fn a_recurring_order_nobody_confirmed_is_listed_as_off(app: &App) {
    let lines: Vec<RecurringLine> = app.answer(Call::Recurring(app.root.clone()));
    let lines: Vec<(&str, bool)> = lines.iter().map(|l| (l.title.as_str(), l.on)).collect();
    assert_eq!(lines, [("Tidy", false)]);
}

fn an_issue_becomes_an_order_once_after_its_release(app: &App) {
    let issues = || work(app, "a-2", AutomationWork::Issues { most: 3 });
    let nothing = Made::Nothing {
        why: NoOrder::NothingReleased,
    };
    assert_eq!(issues(), nothing);
    let asked = |all| {
        let root = app.root.clone();
        app.answer::<WaitingIssues>(Call::WaitingIssues { root, all })
    };
    let waiting = || asked(true);
    assert_eq!(asked(false), WaitingIssues::default(), "nobody confirmed an intake");
    let listed = waiting();
    assert_eq!((listed.issues.len(), listed.failure.as_str()), (1, ""));
    let issue = &listed.issues[0];
    assert_eq!((issue.url.as_str(), issue.why), (URL, NotReleased::LabelsOff));
    let release = |hash: &str| {
        app.answer::<ReleaseOutcome>(Call::ReleaseIssue {
            root: app.root.clone(),
            url: URL.into(),
            hash: hash.into(),
            once: "c".into(),
        })
    };
    let below = ReleaseRefusal::BelowMaintainer { by: Some("sam".into()) };
    assert_eq!(release(&issue.hash), ReleaseOutcome::Refused { why: below });
    let changed = ReleaseRefusal::TextChanged;
    assert_eq!(release("other"), ReleaseOutcome::Refused { why: changed });
    let released = release(&issue.hash);
    assert!(matches!(released, ReleaseOutcome::Released { .. }), "{released:?}");
    assert!(waiting().issues.is_empty());
    let id = only(issues());
    app.until("the issue's order came in", || app.order(&id, |_| ()).is_some());
    let by = app.order(&id, |o| o.issue_release().and_then(|r| r.by.clone()));
    assert_eq!(by, Some(Some("sam".into())));
    app.command(Command::Abort(id.clone()));
    app.until("the issue's order is aborted", || {
        standing(app, &id) == OrderStanding::Aborted
    });
    assert_eq!(issues(), nothing, "an issue makes an order once");
}
