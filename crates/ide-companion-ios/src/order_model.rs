//! What the order screen shows of an order and in which order (E254), without UIKit.

use ide_companion::{OrderAction, OrderView};

/// A section of the order screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    State,
    Description,
    Criteria,
    Requests,
    Checks,
    Files,
    /// The prominent button.
    Primary,
    /// The other actions, aborting last.
    Actions,
}

/// The sections `view` fills, in the order the screen shows them.
pub(crate) fn parts(view: &OrderView) -> Vec<Part> {
    let filled = [
        (Part::State, true),
        (Part::Requests, !view.requests.is_empty()),
        (Part::Description, !view.description.trim().is_empty()),
        (Part::Criteria, !view.criteria.is_empty()),
        (Part::Checks, !view.checks.is_empty()),
        (Part::Files, !view.files.is_empty()),
        (Part::Primary, primary(view).is_some()),
        (Part::Actions, !others(view).is_empty()),
    ];
    filled.into_iter().filter(|(_, f)| *f).map(|(p, _)| p).collect()
}

/// The action the screen offers as its prominent button: the gate's, else going on.
pub(crate) fn primary(view: &OrderView) -> Option<OrderAction> {
    [
        OrderAction::Approve,
        OrderAction::Accept,
        OrderAction::Continue,
        OrderAction::Resume,
    ]
    .into_iter()
    .find(|a| view.actions.contains(a))
}

/// The actions of `view` besides the prominent one, aborting last.
pub(crate) fn others(view: &OrderView) -> Vec<OrderAction> {
    let first = primary(view);
    let mut out: Vec<OrderAction> = Vec::new();
    for action in &view.actions {
        if Some(*action) != first && *action != OrderAction::Abort && !out.contains(action) {
            out.push(*action);
        }
    }
    if view.actions.contains(&OrderAction::Abort) {
        out.push(OrderAction::Abort);
    }
    out
}

/// Whether accepting is possible now: the result has a fingerprint and, where the risk asks it, a diff was opened.
pub(crate) fn can_accept(view: &OrderView, diff_opened: bool) -> bool {
    view.fingerprint.is_some() && (!view.needs_diff || diff_opened)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_companion::{OrderCheck, OrderRequest};

    fn view(actions: &[OrderAction]) -> OrderView {
        OrderView {
            title: "Login".into(),
            actions: actions.to_vec(),
            ..OrderView::default()
        }
    }

    #[test]
    fn the_gate_comes_first_and_aborting_last() {
        let order = view(&[OrderAction::Abort, OrderAction::Comment, OrderAction::Approve]);
        assert_eq!(primary(&order), Some(OrderAction::Approve));
        assert_eq!(others(&order), [OrderAction::Comment, OrderAction::Abort]);
        let order = view(&[OrderAction::Back, OrderAction::Resume]);
        assert_eq!(primary(&order), Some(OrderAction::Resume));
        assert_eq!(others(&order), [OrderAction::Back]);
        assert_eq!(primary(&view(&[OrderAction::Abort])), None);
    }

    #[test]
    fn only_filled_sections_show_and_requests_come_early() {
        let mut order = view(&[]);
        assert_eq!(parts(&order), [Part::State]);
        order.description = "Do it".into();
        order.requests.push(OrderRequest {
            id: "q".into(),
            permission: false,
            text: "Which?".into(),
        });
        order.checks.push(OrderCheck {
            name: "test".into(),
            passed: true,
        });
        order.actions.push(OrderAction::Abort);
        assert_eq!(
            parts(&order),
            [
                Part::State,
                Part::Requests,
                Part::Description,
                Part::Checks,
                Part::Actions
            ]
        );
        order.actions.push(OrderAction::Approve);
        assert_eq!(parts(&order)[parts(&order).len() - 2..], [Part::Primary, Part::Actions]);
    }

    #[test]
    fn accepting_needs_a_fingerprint_and_maybe_an_opened_diff() {
        let mut order = view(&[OrderAction::Accept]);
        assert!(!can_accept(&order, true));
        order.fingerprint = Some("f".into());
        assert!(can_accept(&order, false));
        order.needs_diff = true;
        assert!(!can_accept(&order, false));
        assert!(can_accept(&order, true));
    }
}
