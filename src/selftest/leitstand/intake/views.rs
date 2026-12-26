//! What the views' host opens in the window (B42): a new order from the sheet, then from the order's tab a terminal, the
//! merge request's pages, the worktree and the tabs that come back with the layout. At the end both orders are aborted,
//! which ends their setup commands.

use std::path::Path;
use std::rc::Rc;

use ide_factory::options::NewOrder;
use ide_factory::{Condition, OrderId};
use ide_ui_factory::{FactoryHost, OpenHost, ViewsHost};

use super::super::super::helpers::{wait_within, window_of};
use super::super::super::{check, finish, give_up};
use super::super::setup::setup_runs;
use super::{Flow, READ, SCENARIO, SHORT, host};
use crate::window::{Panel, WindowController};
use ide_leitstand::Command;

pub(super) fn run(flow: Flow, id: OrderId) {
    let order = NewOrder {
        title: "Zweiter Auftrag".into(),
        goal: "Nothing to change.".into(),
        criteria: "- nothing changes\n".into(),
        ..NewOrder::default()
    };
    let new = at_once(|then| host().factory(&flow.root).new_order(order, then));
    let second = new.as_ref().and_then(|new| new.as_ref().ok()).cloned();
    // The runtime reads the folder's branch on the git lane before the order comes in.
    let (probe, root) = (second.clone(), flow.root.clone());
    wait_within(
        SHORT,
        move || {
            probe.as_ref().is_some_and(|second| {
                ide_leitstand::probe::order_ids(crate::window::app().leitstand(), &root).contains(second)
            })
        },
        move |came| {
            check("an order from the views' sheet comes in", came, format!("{new:?}"));
            window_parts(flow, id, second);
        },
    );
}

/// The tab selected after `open` ran, closed again, if `open` opened one.
fn opened_tab(controller: &WindowController, open: impl FnOnce()) -> Option<crate::window::TabId> {
    let before = controller.tabs().ids();
    open();
    controller.tabs().selected().filter(|tab| !before.contains(tab))
}

/// What the order tab opens in the window: a terminal, the pages of a merge request, the worktree in the Git panel,
/// and the tabs that come back with the layout.
fn window_parts(flow: Flow, id: OrderId, second: Option<OrderId>) {
    let Some(controller) = window_of(&flow.root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let host = host();
    let window = controller.handle().id();
    let terminal = opened_tab(&controller, || host.open_terminal(window, &flow.root));
    if let Some(tab) = terminal {
        controller.tabs().close(tab);
    }
    check(
        "the views open a terminal as a tab of the window",
        terminal.is_some(),
        "",
    );
    let page = format!("http://127.0.0.1:{}/acme/widget/pull/32", flow.stub.port);
    let change = opened_tab(&controller, || host.open_change(window, &page));
    let shown = change.and_then(|tab| crate::browser::url_of_tab(&controller, tab));
    if let Some(tab) = change {
        controller.tabs().close(tab);
    }
    check(
        "the views open a merge request's page in a browser tab of the window",
        change.is_some() && shown.as_deref().is_none_or(|shown| shown == page),
        format!("{shown:?}"),
    );
    let before = controller.tabs().ids();
    host.open_merge_request(window, &flow.root, &ide_factory::ids::BranchName::new("order/o-1"));
    let probe = (flow.root.clone(), before);
    wait_within(
        READ,
        move || new_change_tab(&probe.0, &probe.1).is_some(),
        move |_| {
            let found = new_change_tab(&flow.root, &[]);
            if let (Some(controller), Some((tab, _))) = (window_of(&flow.root), found.as_ref()) {
                controller.tabs().close(*tab);
            }
            check(
                "the views open the page of a new merge request of the order's branch on the folder's service",
                found.is_some(),
                "",
            );
            restored_tabs(flow, id, second);
        },
    );
}

/// A browser tab of the folder's window not among `before` that shows the page of a new merge request of the
/// order's branch, with its address.
fn new_change_tab(root: &Path, before: &[crate::window::TabId]) -> Option<(crate::window::TabId, String)> {
    let controller = window_of(root)?;
    controller
        .tabs()
        .ids()
        .into_iter()
        .filter(|tab| !before.contains(tab))
        .find_map(|tab| {
            let url = crate::browser::url_of_tab(&controller, tab)?;
            url.contains("/acme/widget/compare/order%2Fo-1").then_some((tab, url))
        })
}

/// An order without a session or specification shows its worktree; the Leitstand tab and the order's tab come back
/// with the layout.
fn restored_tabs(flow: Flow, id: OrderId, second: Option<OrderId>) {
    let Some(controller) = window_of(&flow.root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let host = host();
    let window = controller.handle().id();
    let issue = host.spec_view(window, &flow.root, &id, Rc::new(|_| {}));
    let manual = second
        .as_ref()
        .and_then(|second| host.spec_view(window, &flow.root, second, Rc::new(|_| {})));
    check(
        "the order from an issue has a view of its specification, the one from the sheet has none",
        issue.is_some() && second.is_some() && manual.is_none(),
        format!("{} {}", issue.is_some(), manual.is_some()),
    );
    host.open_session(window, &flow.root, &id);
    let worktree = crate::window::app().leitstand().worktree(&flow.root, &id);
    let panel = crate::probe::inspect(&controller).panel;
    check(
        "an order without a session shows its worktree in the Git panel once it has one",
        worktree.is_none() || panel == Some(Panel::Git),
        format!("{worktree:?}, {panel:?}"),
    );
    let board = crate::leitstand_ui::reopen_leitstand(&controller);
    let order = crate::leitstand_ui::reopen_order(&controller, &id.0);
    check(
        "the Leitstand tab and the order's tab open again as the layout brings them back",
        board && order,
        format!("{board} {order}"),
    );
    abort(flow, [Some(id), second].into_iter().flatten().collect());
}

/// Aborts `orders`, which ends their setup commands, and ends the scenario.
fn abort(flow: Flow, orders: Vec<OrderId>) {
    let cx = crate::window::app();
    for id in &orders {
        cx.leitstand().command(&*cx, &flow.root, Command::Abort(id.clone()));
    }
    let probe = (flow.root.clone(), orders.clone());
    wait_within(
        SHORT,
        move || {
            probe.1.iter().all(|id| {
                !setup_runs(id)
                    && crate::window::app()
                        .leitstand()
                        .with_order(&probe.0, id, |o| *o.condition() == Condition::Aborted)
                        .unwrap_or(false)
            })
        },
        move |ended| {
            check(
                "aborting the orders ends their setup commands",
                ended && orders.len() == 2,
                format!("{orders:?}"),
            );
            let cx = crate::window::app();
            ide_leitstand::probe::use_script(cx.leitstand(), None);
            ide_leitstand::probe::use_agents(cx.leitstand(), None);
            finish(SCENARIO);
        },
    );
}

/// What `call` hands its callback, which the runtime in the app does at once.
fn at_once<T: 'static>(call: impl FnOnce(ide_ui_factory::Then<T>)) -> Option<T> {
    let heard = std::rc::Rc::new(std::cell::RefCell::new(None));
    let into = std::rc::Rc::clone(&heard);
    call(Box::new(move |value| *into.borrow_mut() = Some(value)));
    heard.borrow_mut().take()
}
