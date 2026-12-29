//! The end of the `leitstand` scenario (E219, E220, E176): "Neuer Auftrag" opens a draft in a tab, which keeps
//! "Starten" off while it is empty and says why, shows why planning cannot run, offers no specification without approval
//! where the project does not allow it, and leaves nothing behind once discarded. For a single agent it offers what can be
//! read from connected services, in a sheet over a made-up offer that asks no server (E617). Taken from an issue, it
//! starts with the issue's title and text, says that the text is the issue's and offers its open tasks as criteria, and its
//! start as a single agent's order releases the issue (E597, E600) and offers no services.

use ide_connectors::recipe::Class;
use ide_connectors::rights::Setting;
use ide_connectors::wire::{ActionView, Kind, LimitedAgent, Listed, ServerModel, State};
use ide_factory::intake::{IssueOrigin, task_list};
use ide_ui_factory::model::draft::Prefill;
use ide_ui_factory::probe::{DraftControl, DraftSeen, DraftTyped};
use ide_ui_factory::services::Offer;
use objc2::rc::Retained;
use splat_i18n::t;

use super::super::helpers::{texts_in, wait_until};
use super::super::{check, drawn_snapshot, finish, give_up, snapshot};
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
    ide_ui_factory::probe::draft(controller.handle(), controller.context().factory_ui())
}

fn type_in(controller: &WindowController, typed: &DraftTyped) -> bool {
    ide_ui_factory::probe::type_into_draft(controller.handle(), controller.context().factory_ui(), typed)
}

fn press(controller: &WindowController, control: DraftControl) -> bool {
    ide_ui_factory::probe::press_draft(controller.handle(), controller.context().factory_ui(), control)
}

/// A draft filled in to go directly; what keeps an unfinished one back is the draft model's own test.
fn typed(controller: &Retained<WindowController>) {
    let empty = seen(controller);
    check(
        "the empty draft keeps \"Starten\" off and says why",
        empty.as_ref().is_some_and(|s| !s.start && !s.messages.is_empty()),
        format!("{empty:?}"),
    );
    press(controller, DraftControl::Direct);
    type_in(
        controller,
        &DraftTyped {
            title: "CSV-Export".into(),
            description: "Export the table as CSV.".into(),
            criteria: vec!["the export holds every row".into()],
            scope: "src/export/**".into(),
            budget: "2,50".into(),
            setup_command: None,
        },
    );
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
    let why = ide_leitstand::draft_context(crate::window::app().leitstand(), &root).why_no_planning();
    check(
        "\"Mit Planung\" can be chosen, or is off and says why",
        shown
            .as_ref()
            .is_some_and(|s| s.can_plan || why.as_ref().is_some_and(|why| s.labels.contains(why))),
        format!("{shown:?}"),
    );
    if let Some(window) = controller.window() {
        snapshot(&window, "leitstand-new-order");
    }
    let hidden = shown.as_ref().is_some_and(|s| s.services.is_none());
    press(controller, DraftControl::Single);
    let single = seen(controller);
    check(
        "only a single agent's order offers connected services",
        hidden && single.as_ref().is_some_and(|s| s.services.is_some()),
        format!("{:?} then {:?}", shown.map(|s| s.services), single.map(|s| s.services)),
    );
    services(controller);
}

/// The sheet over a made-up offer: only what reads without free text can be chosen, the rest and an agent that cannot
/// take the order say why.
fn services(controller: &Retained<WindowController>) {
    ide_ui_factory::probe::offer_services(controller.handle(), controller.context().factory_ui(), offer());
    let probe = controller.clone();
    let controller = controller.clone();
    wait_until(
        move || sheet(&probe).is_some_and(|sheet| sheet.isVisible()),
        move |open| {
            let Some(sheet) = sheet(&controller).filter(|_| open) else {
                return give_up(SCENARIO, "the services of an order open their sheet");
            };
            let mut words = Vec::new();
            if let Some(view) = sheet.contentView() {
                texts_in(&view, &mut words);
            }
            check(
                "the sheet says why an order cannot use an action",
                [
                    t("Ändert oder sendet etwas. Aufträge lesen nur."),
                    t("Braucht eine SQL-Anweisung. In einem Auftrag darf der Agent keine schreiben."),
                    t("Braucht freien Text oder eine Adresse. In einem Auftrag darf der Agent beides nicht senden."),
                ]
                .iter()
                .all(|why| words.iter().any(|word| word == why)),
                format!("{words:?}"),
            );
            drawn_snapshot(&sheet, "leitstand-order-services-sheet");
            let choose = |names: &[&str]| {
                let state = controller.context().factory_ui();
                ide_ui_factory::probe::choose_services(controller.handle(), state, names)
            };
            check(
                "an action that takes free text or a statement or writes cannot be chosen",
                !choose(&["search"]) && !choose(&["reply"]) && !choose(&["query"]),
                String::new(),
            );
            let taken = choose(&["open_tickets", "recent_errors"]);
            chosen(&controller, taken);
        },
    );
}

fn sheet(controller: &WindowController) -> Option<Retained<objc2_app_kit::NSWindow>> {
    ide_ui_factory::probe::services_sheet(controller.handle(), controller.context().factory_ui())
}

/// The draft names what was chosen and the agent under the hull, and the full and the direct flow let go of it.
fn chosen(controller: &Retained<WindowController>, taken: bool) {
    let probe = controller.clone();
    let controller = controller.clone();
    wait_until(
        move || sheet(&probe).is_none(),
        move |closed| {
            if !closed {
                return give_up(SCENARIO, "\"Auswahl übernehmen\" closes the sheet of the services");
            }
            let shown = seen(&controller);
            check(
                "the draft names the chosen services and the agent that reads them",
                taken
                    && shown.as_ref().is_some_and(|s| {
                        let services = s.services.as_deref().unwrap_or_default();
                        ["Tickets: Open tickets", "Errors: Recent errors", "OpenCode"]
                            .iter()
                            .all(|part| services.contains(part))
                            && s.chain.contains("OpenCode")
                    }),
                format!("{shown:?}"),
            );
            if let Some(window) = controller.window() {
                snapshot(&window, "leitstand-order-services");
            }
            press(&controller, DraftControl::Direct);
            let direct = seen(&controller);
            check(
                "a direct order reads no connected services",
                direct
                    .as_ref()
                    .is_some_and(|s| s.services.is_none() && !s.chain.contains("OpenCode")),
                format!("{direct:?}"),
            );
            discard(&controller, from_issue);
        },
    );
}

fn offer() -> Offer {
    let listed = |id: &str, name: &str| Listed {
        id: id.into(),
        name: name.into(),
        address: format!("https://{id}.example.invalid"),
        kind: Kind::Mcp,
        recipe: None,
        checked: false,
        state: State::Connected,
        projects: None,
        hold: None,
    };
    let action = |name: &str, title: &str, about: &str, class: Class, wordless: bool| ActionView {
        name: name.into(),
        title: Some(title.into()),
        description: about.into(),
        class,
        judged: true,
        setting: Setting::Usual,
        schema: Default::default(),
        foreign: false,
        trigger: None,
        wordless,
        wordings: std::collections::BTreeMap::new(),
    };
    let agent = |id: &str, name: &str, refused: Option<&str>| LimitedAgent {
        id: id.into(),
        name: name.into(),
        refused: refused.map(str::to_owned),
        models: vec!["m".into()],
    };
    let refused = t("Dieser Agent ist auf dem Server nicht installiert.");
    Offer {
        agents: vec![
            agent("claude", "Claude Code", Some(refused)),
            agent("opencode", "OpenCode", None),
        ],
        models: vec![ServerModel {
            id: "m".into(),
            name: "Office".into(),
            kind: "ollama".into(),
            address: "http://localhost:11434".into(),
            model: "qwen3-coder".into(),
        }],
        connections: vec![
            (
                listed("tickets", "Tickets"),
                vec![
                    action(
                        "open_tickets",
                        "Open tickets",
                        "Lists the open tickets.",
                        Class::Read,
                        true,
                    ),
                    action("search", "Search", "Finds tickets by a text.", Class::Read, false),
                    action("reply", "Reply", "Answers a ticket.", Class::Write, true),
                ],
            ),
            (
                Listed {
                    kind: Kind::Database,
                    ..listed("shop", "Shop")
                },
                vec![
                    action("list_tables", "", "", Class::Read, true),
                    action("query", "", "", Class::Read, false),
                ],
            ),
            (
                listed("errors", "Errors"),
                vec![action(
                    "recent_errors",
                    "Recent errors",
                    "Lists the errors of the last day.",
                    Class::Read,
                    true,
                )],
            ),
        ],
    }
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
            let kept = ide_leitstand::drafts(crate::window::app().leitstand(), &root).unwrap_or_default();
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
    single(controller);
}

/// The issue as a single agent's order, whose start releases the issue.
fn single(controller: &Retained<WindowController>) {
    let pressed = press(controller, DraftControl::Single);
    let shown = seen(controller);
    check(
        "a single agent's order from an issue has no reviewer, and its start says that it releases the issue",
        pressed
            && shown.as_ref().is_some_and(|s| {
                s.single
                    && !s.planned
                    && s.services.is_none()
                    && (s.chain.contains(t("ohne Prüfer")) || s.chain == t("Kein Builder ist bereit."))
                    && s.labels.iter().any(|l| l == t("Zur Umsetzung freigeben"))
            }),
        format!("{shown:?}"),
    );
    if let Some(window) = controller.window() {
        snapshot(&window, "leitstand-single-order");
    }
    discard(controller, |_| finish(SCENARIO));
}
