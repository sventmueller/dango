use ide_companion::{Change, FileChange, OrderDraft, OrderRequest};

use super::*;

fn order(view: OrderView) -> Order {
    let mut order = Order::default();
    order.arrived(Ok(Detail::Order(view)));
    order
}

fn result(actions: &[OrderAction]) -> OrderView {
    OrderView {
        title: "Login".into(),
        actions: actions.to_vec(),
        fingerprint: Some("f1".into()),
        files: vec![FileChange {
            path: "src/login.rs".into(),
            change: Change::Modified,
            added: Some(1),
            removed: None,
        }],
        ..OrderView::default()
    }
}

fn asking() -> OrderView {
    OrderView {
        requests: vec![OrderRequest {
            id: "q".into(),
            permission: false,
            text: "Which?".into(),
        }],
        ..result(&[])
    }
}

fn draft() -> OrderView {
    OrderView {
        title: "Export".into(),
        criteria: vec!["Exports CSV".into()],
        draft: Some(OrderDraft {
            can_plan: true,
            messages: vec!["Kein Kriterium".into()],
            ..OrderDraft::default()
        }),
        ..OrderView::default()
    }
}

#[test]
fn an_order_that_cannot_be_read_says_so_and_a_failed_reload_keeps_the_one_shown() {
    let mut order = Order::default();
    assert_eq!(order.cover(), Some(Cover::Loading));
    order.arrived(Err(Failure::Lost("offline".into())));
    assert_eq!(order.cover(), Some(Cover::Failed("offline".into())));
    order.retry();
    assert_eq!(order.cover(), Some(Cover::Loading));
    order.arrived(Ok(Detail::Busy(Vec::new())));
    assert!(matches!(order.cover(), Some(Cover::Failed(_))));

    order.arrived(Ok(Detail::Order(result(&[]))));
    assert_eq!((order.cover(), order.footer(0)), (None, None));
    order.arrived(Err(Failure::Lost("offline".into())));
    assert_eq!((order.cover(), order.title()), (None, Some("Login")));
    assert_eq!(order.view(), Some(&result(&[])));
    assert!(order.footer(0).is_some_and(|text| text.ends_with("offline")));
}

#[test]
fn a_refused_answer_stays_typed_and_one_the_mac_took_goes() {
    let mut order = order(asking());
    order.type_answer("q", "the second".into());
    let act = answer("q", " the second ").expect("a text answers");
    assert_eq!(answer("q", "  "), None);
    order.sent();
    order.settled(&act, false);
    assert!(!order.busy());
    order.arrived(Ok(Detail::Order(asking())));
    assert_eq!(order.typed("q"), "the second");
    order.settled(&act, true);
    assert_eq!(order.typed("q"), "");
}

#[test]
fn what_was_typed_for_a_request_that_is_gone_goes_with_it() {
    let mut order = order(asking());
    order.type_answer("q", "the second".into());
    order.arrived(Ok(Detail::Order(result(&[]))));
    assert_eq!(order.typed("q"), "");
}

#[test]
fn a_refused_comment_is_there_again_on_the_next_try() {
    let mut order = order(result(&[OrderAction::Comment, OrderAction::Back]));
    assert_eq!(order.step(OrderAction::Comment), Some(Step::Write(String::new())));
    let act = OrderAct::Comment("smaller".into());
    order.settled(&act, false);
    assert_eq!(order.step(OrderAction::Comment), Some(Step::Write("smaller".into())));
    assert_eq!(order.step(OrderAction::Back), Some(Step::Write(String::new())));
    order.settled(&act, true);
    assert_eq!(order.step(OrderAction::Comment), Some(Step::Write(String::new())));
}

#[test]
fn accepting_waits_for_the_diff_and_the_mac_hears_of_it_once() {
    let mut order = order(OrderView {
        needs_diff: true,
        ..result(&[OrderAction::Accept, OrderAction::Abort])
    });
    assert_eq!(order.primary(), Some((OrderAction::Accept, false)));
    assert_eq!(order.step(OrderAction::Accept), Some(Step::Unseen));
    let last = order.sections() - 2;
    assert!(order.footer(last).is_some());
    assert!(order.diff_seen());
    assert!(!order.diff_seen());
    assert_eq!(order.primary(), Some((OrderAction::Accept, true)));
    let accept = OrderAct::Accept {
        fingerprint: "f1".into(),
    };
    assert_eq!(order.step(OrderAction::Accept), Some(Step::Send(accept)));
    order.diff_unheard();
    assert_eq!(order.primary(), Some((OrderAction::Accept, false)));
    assert!(order.diff_seen());
}

#[test]
fn taps_do_nothing_twice_while_a_command_is_on_its_way() {
    let mut order = order(result(&[OrderAction::Approve, OrderAction::Abort]));
    let files = order.section_of(Part::Files).expect("it has files");
    let actions = order.section_of(Part::Actions).expect("it can be aborted");
    assert_eq!(order.tap(actions, 0), Some(Tap::Do(OrderAction::Abort)));
    assert_eq!(order.tap(actions, 1), None);
    order.sent();
    assert_eq!(order.tap(actions, 0), None);
    assert_eq!(order.primary(), Some((OrderAction::Approve, false)));
    assert_eq!(order.tap(files, 0), Some(Tap::Diff("src/login.rs".into())));
    order.settled(&OrderAct::Approve, true);
    assert_eq!(order.primary(), Some((OrderAction::Approve, true)));
}

#[test]
fn a_drafts_criteria_grow_and_shrink_by_rows() {
    let mut order = order(draft());
    let section = order.section_of(Part::DraftCriteria).expect("a draft has criteria");
    assert_eq!(order.title(), Some(t("Entwurf")));
    assert_eq!(order.rows(section), 2);
    assert_eq!(order.tap(section, 0), None);
    assert_eq!(order.tap(section, 1), Some(Tap::AddCriterion));
    assert_eq!(order.add_criterion(), Some(1));
    assert_eq!(order.rows(section), 3);
    assert!(order.removable(section, 1) && !order.removable(section, 2));
    order.remove_criterion(1);
    order.remove_criterion(7);
    assert_eq!(order.rows(section), 2);
}

#[test]
fn leaving_a_draft_saves_edits_only_and_not_after_it_started() {
    let mut order = order(draft());
    assert_eq!(order.leaving(), None);
    assert!(!order.can_start());
    order.edit(|form| form.title = "Export all".into());
    assert!(order.can_start());
    assert!(matches!(order.leaving(), Some(OrderAct::EditDraft(edit)) if edit.title == "Export all"));
    let discard = order.section_of(Part::DraftDiscard).expect("a draft can go");
    assert_eq!(order.tap(discard, 0), Some(Tap::Discard("Export all".into())));
    assert!(matches!(order.start(), Some(OrderAct::StartDraft(edit)) if edit.title == "Export all"));
    order.sent();
    assert_eq!(order.leaving(), None);
    assert!(!order.can_start());
    order.settled(&OrderAct::Delete, true);
    order.gone();
    assert_eq!((order.leaving(), order.start()), (None, None));
}

#[test]
fn a_reload_after_a_failed_start_keeps_what_was_typed() {
    let mut order = order(draft());
    order.edit(|form| form.description = "All of it".into());
    order.settled(&OrderAct::Delete, false);
    order.arrived(Ok(Detail::Order(draft())));
    assert_eq!(order.form().map(|f| f.description.as_str()), Some("All of it"));
}
