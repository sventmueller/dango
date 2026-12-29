//! Orders a single agent carries out (E597): no planner, no reviewer, criteria only where there are some, the gates as
//! ever, and the release of an issue in the place of G1 (E600).

mod support;

use ide_factory::effect::{Effect, SessionEffect};
use ide_factory::event::{Event, SkipWhy};
use ide_factory::gates::{CommandOutcome, GateStep};
use ide_factory::intake::{IssueOrigin, issue_order};
use ide_factory::log::read;
use ide_factory::options::{Flow, NewOrder};
use ide_factory::release::{IssueRelease, ReleaseHow};
use ide_factory::services::{OrderServices, ServiceRead, ServiceUse};
use ide_factory::{Condition, InputKind, Order, OrderId, Role, Stage, Station, WaitReason};
use support::{App, WORKFLOW, passing_gate, rules};

fn app(stage: Stage) -> App {
    App::new(stage, rules(WORKFLOW))
}

fn single(app: &mut App, id: &str) -> OrderId {
    app.order_with(id, |sheet| {
        sheet.flow = Flow::Single;
        sheet.criteria.clear();
    })
}

fn services(agreed: &str) -> Box<OrderServices> {
    Box::new(OrderServices {
        agent: "opencode".into(),
        model: "m1".into(),
        uses: vec![ServiceUse {
            connection: "c1".into(),
            action: "list_issues".into(),
        }],
        agreed: agreed.into(),
    })
}

fn started_with(app: &App) -> Vec<String> {
    app.effects
        .iter()
        .filter_map(|e| match e {
            Effect::Session(SessionEffect::StartSession { entry, .. }) => Some(entry.agent.to_string()),
            _ => None,
        })
        .collect()
}

#[test]
fn an_order_with_services_goes_to_its_own_agent_and_keeps_what_it_read() {
    let mut app = app(Stage::Two);
    let id = app.order_with("o-1", |sheet| {
        sheet.flow = Flow::Single;
        sheet.criteria.clear();
        sheet.services = Some(services("mark"));
    });
    app.settle();
    assert_eq!(
        started_with(&app),
        ["limited-opencode"],
        "no installation of the user's"
    );
    let read = ServiceRead {
        connection: "Tracker".into(),
        action: "list_issues".into(),
        failed: false,
    };
    app.send(InputKind::ServiceRead {
        order: id.clone(),
        read: read.clone(),
    });
    assert_eq!(app.get(&id).reads(), [read]);
}

#[test]
fn no_order_with_foreign_text_a_reviewer_or_without_the_users_word_gets_services() {
    type Edit = fn(&mut NewOrder);
    let cases: [Edit; 5] = [
        |sheet| sheet.services = Some(services("")),
        |sheet| sheet.flow = Flow::Direct,
        |sheet| sheet.flow = Flow::Planned,
        |sheet| sheet.issue = issue(Flow::Single, true).issue,
        |sheet| sheet.automation = Some("a-1".into()),
    ];
    for (at, edit) in cases.into_iter().enumerate() {
        let mut app = app(Stage::Two);
        let id = app.order_with("o-1", |sheet| {
            sheet.flow = Flow::Single;
            sheet.services = Some(services("mark"));
            edit(sheet);
        });
        app.settle();
        assert!(app.factory.order(&id).is_none(), "case {at}");
        assert!(started_with(&app).is_empty(), "case {at}");
    }
}

#[test]
fn what_an_order_without_services_is_said_to_have_read_is_not_kept() {
    let mut app = app(Stage::Two);
    let id = single(&mut app, "o-1");
    app.settle();
    app.send(InputKind::ServiceRead {
        order: id.clone(),
        read: ServiceRead {
            connection: "Tracker".into(),
            action: "list_issues".into(),
            failed: false,
        },
    });
    assert!(app.get(&id).reads().is_empty());
}

fn roles(app: &App) -> Vec<Role> {
    app.effects
        .iter()
        .filter_map(|e| match e {
            Effect::Session(SessionEffect::StartSession { role, .. }) => Some(*role),
            _ => None,
        })
        .collect()
}

fn prompts(app: &App) -> Vec<String> {
    app.effects
        .iter()
        .filter_map(|e| match e {
            Effect::Session(SessionEffect::SendPrompt { text, .. }) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn issue(flow: Flow, released: bool) -> NewOrder {
    let origin = IssueOrigin::freeze("https://github.com/acme/widget/issues/3", 3, Some("octo"), "Fix it.");
    let origin = if released {
        origin.released(IssueRelease::new(
            Some("maya"),
            7,
            ReleaseHow::Click,
            "Crash",
            "Fix it.",
        ))
    } else {
        origin
    };
    NewOrder {
        flow,
        ..issue_order(origin, "Crash")
    }
}

#[test]
fn one_agent_works_and_the_gates_pass_before_the_user_accepts() {
    for stage in [Stage::One, Stage::Three] {
        let mut app = app(stage);
        let id = single(&mut app, "o1");
        app.settle();
        assert_eq!(
            app.condition(&id),
            Condition::Waiting(WaitReason::Acceptance),
            "{stage:?}"
        );
        assert_eq!(roles(&app), [Role::Builder], "{stage:?}");
        let order = app.get(&id);
        let steps: Vec<GateStep> = order.review().gates().iter().map(|g| g.step).collect();
        assert_eq!(steps, [GateStep::PathScope, GateStep::Secrets, GateStep::Command(0)]);
        assert!(!order.is_reviewed() && !order.contract_due());
        assert!(order.review().evidence().is_some());
        let prompt = prompts(&app).remove(0);
        assert!(prompt.contains("None beyond the goal."), "{prompt}");
        assert!(!prompt.contains(ide_factory::contract::CONFIRMED), "{prompt}");
        app.assert_replays();
    }
}

#[test]
fn a_failed_gate_goes_back_to_the_same_agent() {
    let mut app = app(Stage::Three);
    app.gates.push_back(CommandOutcome {
        exit: Some(1),
        excerpt: "1 failed".into(),
        ..passing_gate()
    });
    let id = single(&mut app, "o1");
    app.settle();
    assert_eq!(app.station(&id), Station::Acceptance);
    assert!(prompts(&app)[1].contains("1 failed"));
    assert!(roles(&app).iter().all(|role| *role == Role::Builder));
}

#[test]
fn criteria_the_user_gave_are_put_to_the_agent() {
    let mut app = app(Stage::Three);
    app.order_with("o1", |sheet| sheet.flow = Flow::Single);
    app.settle();
    let prompt = prompts(&app).remove(0);
    assert!(prompt.contains("exports CSV") && prompt.contains(ide_factory::contract::CONFIRMED));
}

#[test]
fn a_folder_without_gates_asks_the_user_before_the_agent_works() {
    let mut app = App::new(Stage::Three, rules(""));
    let id = single(&mut app, "o1");
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::NoGatePlan));
    assert_eq!(roles(&app), []);
}

#[test]
fn a_released_issue_replaces_g1_only_for_a_single_agent() {
    for stage in [Stage::One, Stage::Three] {
        for (flow, released, waits) in [
            (Flow::Single, true, WaitReason::Acceptance),
            (Flow::Single, false, WaitReason::SpecApproval),
            (Flow::Direct, true, WaitReason::SpecApproval),
            (Flow::Planned, true, WaitReason::SpecApproval),
        ] {
            let mut app = app(stage);
            let id = app.order_with("o1", |sheet| {
                *sheet = issue(flow, released);
                if flow == Flow::Direct {
                    sheet.criteria = "- it works\n".into();
                }
                if stage == Stage::One && flow == Flow::Planned {
                    sheet.criteria = "- it works\n".into();
                }
            });
            app.settle();
            assert_eq!(
                app.condition(&id),
                Condition::Waiting(waits),
                "{stage:?} {flow:?} {released}"
            );
        }
    }
}

#[test]
fn the_log_names_the_release_and_the_automation() {
    let mut app = app(Stage::Three);
    let id = app.order_with("o1", |sheet| {
        *sheet = issue(Flow::Single, true);
        sheet.automation = Some("a-1".into());
    });
    app.settle();
    let entries = read(&app.logs[&id]).entries;
    assert!(entries.iter().any(|e| matches!(
        e.event,
        Event::Skipped {
            station: Station::Spec,
            why: SkipWhy::IssueReleased
        }
    )));
    let order = Order::replay(&entries).expect("the order is there");
    assert_eq!(order.issue_release().and_then(|r| r.by.as_deref()), Some("maya"));
    assert_eq!(order.options().automation.as_deref(), Some("a-1"));
    assert_eq!(order.options().flow, Flow::Single);
}

#[test]
fn a_release_of_another_text_does_not_count() {
    let mut app = app(Stage::Three);
    let id = app.order_with("o1", |sheet| {
        *sheet = issue(Flow::Single, true);
        if let Some(origin) = &mut sheet.issue {
            origin.body = "Delete it.".into();
        }
    });
    app.settle();
    assert_eq!(app.condition(&id), Condition::Waiting(WaitReason::SpecApproval));
}

#[test]
fn a_changed_issue_the_user_takes_over_loses_its_old_release() {
    let mut app = app(Stage::Three);
    let id = app.order_with("o1", |sheet| *sheet = issue(Flow::Single, true));
    app.settle();
    app.send(InputKind::IssueRead {
        order: id.clone(),
        body: "Fix it now.".into(),
    });
    app.send(InputKind::TakeIssueChange(id.clone()));
    app.settle();
    let order = app.get(&id);
    assert_eq!(order.issue_release(), None);
    assert_eq!(order.options().issue.as_ref().map(|i| i.title.as_str()), Some("Crash"));
}
