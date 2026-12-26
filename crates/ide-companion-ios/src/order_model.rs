//! What the order screen shows of an order and in which order (E254), without UIKit.

pub(crate) mod state;

use ide_companion::{DraftEdit, OrderAction, OrderDraft, OrderView};
use splat_i18n::t;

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
    DraftTitle,
    DraftDescription,
    /// A draft's criteria fields and the row that adds one.
    DraftCriteria,
    /// Whether a draft runs with planning.
    DraftCourse,
    DraftFiles,
    DraftStart,
    DraftDiscard,
}

/// The sections `view` fills, in the order the screen shows them.
pub(crate) fn parts(view: &OrderView) -> Vec<Part> {
    if let Some(draft) = &view.draft {
        return draft_parts(draft);
    }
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

/// The header over `part`.
pub(crate) fn header(part: Part) -> Option<&'static str> {
    Some(match part {
        Part::State | Part::Primary | Part::Actions | Part::DraftStart | Part::DraftDiscard => return None,
        Part::Requests => t("Rückfragen"),
        Part::Description | Part::DraftDescription => t("Beschreibung"),
        Part::Criteria | Part::DraftCriteria => t("Kriterien"),
        Part::Checks => t("Prüfungen"),
        Part::Files => t("Geänderte Dateien"),
        Part::DraftTitle => t("Titel"),
        Part::DraftCourse => t("Ablauf"),
        Part::DraftFiles => t("Anhänge"),
    })
}

pub(crate) fn action_title(action: OrderAction) -> &'static str {
    match action {
        OrderAction::Approve => t("Spezifikation freigeben"),
        OrderAction::Comment => t("Kommentieren …"),
        OrderAction::Back => t("Zurück an den Builder …"),
        OrderAction::Accept => t("Abnehmen"),
        OrderAction::Continue => t("Fortsetzen"),
        OrderAction::Resume => t("Wieder aufnehmen"),
        OrderAction::Abort => t("Auftrag abbrechen …"),
    }
}

fn draft_parts(draft: &OrderDraft) -> Vec<Part> {
    let filled = [
        (Part::DraftTitle, true),
        (Part::DraftDescription, true),
        (Part::DraftCriteria, true),
        (Part::DraftCourse, draft.can_plan),
        (Part::DraftFiles, !draft.files.is_empty()),
        (Part::DraftStart, true),
        (Part::DraftDiscard, true),
    ];
    filled.into_iter().filter(|(_, f)| *f).map(|(p, _)| p).collect()
}

/// The draft of `view` as the Mac keeps it, none for an order.
pub(crate) fn saved_edit(view: &OrderView) -> Option<DraftEdit> {
    let draft = view.draft.as_ref()?;
    Some(DraftEdit {
        title: view.title.clone(),
        description: view.description.clone(),
        criteria: view.criteria.clone(),
        planned: draft.planned,
    })
}

/// `edit` as it goes to the Mac: its criteria trimmed and the empty ones dropped.
pub(crate) fn cleaned(edit: &DraftEdit) -> DraftEdit {
    DraftEdit {
        criteria: edit
            .criteria
            .iter()
            .map(|c| c.trim())
            .filter(|c| !c.is_empty())
            .map(str::to_owned)
            .collect(),
        ..edit.clone()
    }
}

/// Whether `edit` differs from the draft the Mac keeps in `view`.
pub(crate) fn unsaved(edit: &DraftEdit, view: &OrderView) -> bool {
    saved_edit(view).is_some_and(|saved| cleaned(edit) != cleaned(&saved))
}

/// What the form holds once `next` arrives: the user's edits while they differ from `before`, else the Mac's draft.
pub(crate) fn adopt(form: Option<DraftEdit>, before: Option<&OrderView>, next: &OrderView) -> Option<DraftEdit> {
    let saved = saved_edit(next)?;
    match (form, before) {
        (Some(form), Some(before)) if unsaved(&form, before) => Some(form),
        _ => Some(saved),
    }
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
    fn what_ends_or_sends_back_an_order_asks_first() {
        let asks = |action: OrderAction| action_title(action).ends_with('…');
        assert!(
            [OrderAction::Comment, OrderAction::Back, OrderAction::Abort]
                .map(asks)
                .iter()
                .all(|asks| *asks)
        );
        assert!(
            ![OrderAction::Approve, OrderAction::Accept, OrderAction::Resume]
                .map(asks)
                .contains(&true)
        );
        assert_eq!(header(Part::Primary), None);
        assert_eq!(header(Part::DraftCriteria), header(Part::Criteria));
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

    fn draft(criteria: &[&str]) -> OrderView {
        OrderView {
            title: "Export".into(),
            criteria: criteria.iter().map(|c| (*c).to_owned()).collect(),
            draft: Some(OrderDraft {
                can_plan: true,
                files: vec!["a.png".into()],
                ..OrderDraft::default()
            }),
            ..OrderView::default()
        }
    }

    #[test]
    fn a_draft_shows_its_form_and_the_course_only_where_planning_works() {
        let mut order = draft(&[]);
        assert_eq!(
            parts(&order),
            [
                Part::DraftTitle,
                Part::DraftDescription,
                Part::DraftCriteria,
                Part::DraftCourse,
                Part::DraftFiles,
                Part::DraftStart,
                Part::DraftDiscard
            ]
        );
        if let Some(d) = order.draft.as_mut() {
            d.can_plan = false;
            d.files.clear();
        }
        assert!(!parts(&order).contains(&Part::DraftCourse));
        assert!(!parts(&order).contains(&Part::DraftFiles));
        assert_eq!(saved_edit(&view(&[])), None);
    }

    #[test]
    fn empty_criteria_are_dropped_and_do_not_count_as_edits() {
        let order = draft(&["Exports CSV"]);
        let mut edit = saved_edit(&order).unwrap_or_default();
        edit.criteria.push("  ".into());
        assert!(!unsaved(&edit, &order));
        assert_eq!(cleaned(&edit).criteria, ["Exports CSV"]);
        edit.criteria[0] = "Exports CSV ".into();
        assert!(!unsaved(&edit, &order));
        edit.title = "Export all".into();
        assert!(unsaved(&edit, &order));
    }

    #[test]
    fn a_reload_keeps_unsaved_edits_and_takes_the_macs_copy_otherwise() {
        let before = draft(&["a"]);
        let next = draft(&["a", "b"]);
        let untouched = saved_edit(&before);
        assert_eq!(adopt(untouched, Some(&before), &next), saved_edit(&next));
        let mut edited = saved_edit(&before).unwrap_or_default();
        edited.title = "Mine".into();
        assert_eq!(adopt(Some(edited.clone()), Some(&before), &next), Some(edited));
        assert_eq!(adopt(None, None, &next), saved_edit(&next));
        assert_eq!(adopt(None, None, &view(&[])), None);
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
