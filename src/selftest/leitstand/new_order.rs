//! The end of the `leitstand` scenario (E219, E220, E176): "Neuer Auftrag" opens a draft in a tab, which keeps
//! "Starten" off while the title or a readable budget is missing and says why, needs criteria where the order goes
//! without planning, shows the course with the chain of agents or why planning cannot run, offers no specification
//! without approval where the project does not allow it, and leaves nothing behind once discarded. Taken from an
//! issue, it starts with the issue's title and text, says that the text is the issue's and offers its open tasks as
//! criteria.

use ide_factory::intake::{IssueOrigin, task_list};
use ide_factory::options::OptionProblem;
use ide_ui_factory::model::draft::Prefill;
use ide_ui_factory::model::words;
use ide_ui_factory::selftest::{DraftControl, DraftSeen, DraftTyped};
use objc2::rc::Retained;
use splat_i18n::t;

use super::super::helpers::wait_until;
use super::super::{check, finish, give_up, snapshot};
use super::SCENARIO;
use crate::window::WindowController;

const ISSUE: &str = "Login fails after an update.\n\n- [ ] reproduce it\n- [ ] fix the session check\n";

/// Opens a draft as "Neuer Auftrag …" does and waits for its tab.
pub(super) fn run(controller: &Retained<WindowController>) {
    ide_ui_factory::new_order(controller.handle(), controller.context().factory_ui());
    let probe = controller.clone();
    let controller = controller.clone();
    wait_until(
        move || seen(&probe).is_some(),
        move |open| {
            if !open {
                return give_up(SCENARIO, "\"Neuer Auftrag\" opens a draft's tab");
            }
            typed(&controller);
        },
    );
}

fn seen(controller: &WindowController) -> Option<DraftSeen> {
    ide_ui_factory::selftest::draft(controller.handle(), controller.context().factory_ui())
}

fn type_in(controller: &WindowController, typed: &DraftTyped) -> bool {
    ide_ui_factory::selftest::type_into_draft(controller.handle(), controller.context().factory_ui(), typed)
}

fn press(controller: &WindowController, control: DraftControl) -> bool {
    ide_ui_factory::selftest::press_draft(controller.handle(), controller.context().factory_ui(), control)
}

fn typing(budget: &str, criteria: &[&str]) -> DraftTyped {
    DraftTyped {
        title: "CSV-Export".into(),
        description: "Export the table as CSV.".into(),
        criteria: criteria.iter().map(|c| (*c).to_string()).collect(),
        scope: "src/export/**".into(),
        budget: budget.into(),
        setup_command: None,
    }
}

/// An empty draft, then one whose budget is no amount, then one that goes directly and needs its criteria.
fn typed(controller: &Retained<WindowController>) {
    let empty = seen(controller);
    let no_title = words::problem(&OptionProblem::MissingTitle);
    check(
        "the empty draft keeps \"Starten\" off and says that the title is missing",
        empty
            .as_ref()
            .is_some_and(|s| !s.start && s.messages.contains(&no_title)),
        format!("{empty:?}"),
    );
    type_in(controller, &typing("zwei", &[]));
    let unreadable = seen(controller);
    let no_amount = t("Das Budget ist kein Betrag in Dollar.").to_string();
    check(
        "a budget that is no amount keeps \"Starten\" off and says so, the title no longer missing",
        unreadable
            .as_ref()
            .is_some_and(|s| !s.start && s.messages.contains(&no_amount) && !s.messages.contains(&no_title)),
        format!("{unreadable:?}"),
    );
    let pressed = press(controller, DraftControl::Direct);
    type_in(controller, &typing("2,50", &[]));
    let bare = seen(controller);
    let no_criteria = words::problem(&OptionProblem::MissingCriteria);
    check(
        "without planning the draft needs a criterion and names the chain of agents without a planner",
        pressed
            && bare.as_ref().is_some_and(|s| {
                !s.planned && !s.start && s.messages.contains(&no_criteria) && !s.chain.contains(t("Planer"))
            }),
        format!("{bare:?}"),
    );
    type_in(controller, &typing("2,50", &["the export holds every row"]));
    let ready = seen(controller);
    let only_low = t("Spezifikation ohne Freigabe");
    check(
        "with title, description, a criterion and a budget in dollars only the project's setup (E227) can keep \
         \"Starten\" off; without the project's leave no specification goes without its approval",
        ready.as_ref().is_some_and(|s| {
            let only_setup = s.setup.is_some() && s.messages == [t("Erst die Einrichtung abschließen.")];
            (s.start || only_setup)
                && s.criteria == ["the export holds every row"]
                && !s.skip
                && s.labels.iter().any(|l| l == only_low)
        }),
        format!("{ready:?}"),
    );
    course(controller);
}

/// Where planning cannot run, "Mit Planung" is off with its reason; the tab's picture; then the draft goes.
fn course(controller: &Retained<WindowController>) {
    let shown = seen(controller);
    let root = controller.folder().project_root().unwrap_or_default();
    let why = crate::leitstand::draft_context(crate::context::app().leitstand(), &root).why_no_planning();
    check(
        "\"Mit Planung\" can be chosen, or is off and says why",
        shown
            .as_ref()
            .is_some_and(|s| s.can_plan || why.as_ref().is_some_and(|why| s.labels.contains(why))),
        format!("{shown:?}"),
    );
    if let Some(window) = controller.window() {
        window.displayIfNeeded();
        snapshot(&window, "leitstand-new-order");
    }
    discard(controller, from_issue);
}

/// Empties the draft and presses "Verwerfen", which asks nothing for an empty draft; the tab goes and the folder keeps
/// no draft. Then `then`.
fn discard(controller: &Retained<WindowController>, then: fn(&Retained<WindowController>)) {
    let id = seen(controller).map(|s| s.id).unwrap_or_default();
    type_in(controller, &DraftTyped::default());
    let pressed = press(controller, DraftControl::Discard);
    let probe = controller.clone();
    let controller = controller.clone();
    wait_until(
        move || seen(&probe).is_none(),
        move |gone| {
            let root = controller.folder().project_root().unwrap_or_default();
            let kept = crate::leitstand::drafts(crate::context::app().leitstand(), &root);
            if !pressed || !gone {
                return give_up(SCENARIO, "\"Verwerfen\" closes the draft's tab");
            }
            check(
                "\"Verwerfen\" leaves no draft behind",
                kept.iter().all(|d| d.id() != id),
                format!("{id} in {:?}", kept.iter().map(|d| d.id()).collect::<Vec<_>>()),
            );
            then(&controller);
        },
    );
}

/// A draft filled in from an issue.
fn from_issue(controller: &Retained<WindowController>) {
    let origin = IssueOrigin::freeze("https://example.invalid/issues/42", 42, Some("octo"), ISSUE);
    let prefill = Prefill::new(" Login fails ", origin);
    if !ide_ui_factory::new_order_from_issue(controller.handle(), controller.context().factory_ui(), prefill) {
        return give_up(SCENARIO, "the folder has a Leitstand for an order from an issue");
    }
    let shown = seen(controller);
    let tasks = task_list(ISSUE);
    check(
        "an issue fills in its title and text, says the text is the issue's and offers its open tasks as criteria",
        shown.as_ref().is_some_and(|s| {
            s.title == "Login fails"
                && s.description == ISSUE.trim()
                && s.labels.iter().any(|l| l.contains("#42"))
                && tasks.len() == 2
                && s.criteria == tasks
                && !s.skip
        }),
        format!("{shown:?}"),
    );
    discard(controller, |_| finish(SCENARIO));
}
