//! The `central` scenario (docs/phase-43.md, E620–E630): the first symbol of the activity bar shows the overview in the
//! sidebar of every workspace, whose first row leads to the central workspace with its one fixed tab, the conversation,
//! and whose entries open in their own project; two windows show the same, a restart of the server keeps it, and the
//! settings choose its projects and switch it off.

mod drafts;
mod moved;
mod plans;
mod runs;
mod served;
mod settings;
mod stand_in;
mod talk;

use std::sync::Arc;

use ide_automations::wire::Call as AutomationCall;
use ide_automations::{Automation, Moment, Schedule, Work};
use ide_central::wire::CentralOverview;
use ide_ui_central::probe as page;
use ide_ui_common::workspace_host::TabKind;
use ide_wire::capability::AUTOMATIONS;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSView};
use splat_i18n::{t, tf};

use super::helpers::{self, on_screen, wait_until};
use super::{check, give_up, snapshot};
use crate::server_tabs::Local;
use crate::window::{Panel, WindowController, app};

type Window = Retained<WindowController>;

const SCENARIO: &str = "central";
const FILES: [(&str, &str); 1] = [("README.md", "# Central\n")];
/// What the server itself lists: an automation of the second project.
const NIGHTLY: &str = "Nightly";
const LACKING: [Panel; 4] = [Panel::Git, Panel::Tests, Panel::Debug, Panel::Ci];

/// The first two projects of the scenario, workspaces of one window; the third has a window of its own.
#[derive(Clone)]
struct Projects {
    a: Window,
    b: Window,
}

pub(crate) fn run() {
    helpers::open_project(SCENARIO, "central-a", &FILES, |a| {
        // A second workspace made at once can be missing from the server's word on the first, which closes its window.
        settled(a, |a| {
            helpers::open_project(SCENARIO, "central-b", &FILES, move |b| {
                settled(b, move |b| automate(Projects { a, b }))
            });
        });
    });
}

/// Calls `then` with `window` once it shows its project as a workspace of the server.
fn settled(window: Window, then: impl FnOnce(Window) + 'static) {
    let probe = window.clone();
    wait_until(
        move || on_screen(&probe) && id_of(&probe).is_some(),
        move |_| then(window),
    );
}

fn id_of(controller: &WindowController) -> Option<String> {
    let folder = controller.folder().project()?;
    app().server_workspaces().entry_of(&folder).map(|entry| entry.id)
}

/// The number beside the symbol of the central workspace in `controller`'s window; none without the symbol.
fn count(controller: &WindowController) -> Option<usize> {
    let symbols = crate::probe::shown_symbols(controller);
    symbols.contains(&Panel::Central).then(|| {
        let number = crate::probe::symbol_count(controller, Panel::Central);
        number.and_then(|number| number.parse().ok()).unwrap_or(0)
    })
}

/// Shows the overview in the sidebar of `controller`'s window and opens the conversation from there.
fn click(controller: &WindowController) {
    controller.sidebar().activate_panel(Panel::Central);
    if let Some(view) = view(controller) {
        page::open_talk(&view);
    }
}

fn view(controller: &WindowController) -> Option<Retained<NSView>> {
    crate::probe::overview_of(controller)
}

fn texts(controller: &WindowController) -> Vec<String> {
    view(controller).map(|view| page::texts(&view)).unwrap_or_default()
}

fn says(controller: &WindowController, words: &str) -> bool {
    texts(controller).iter().any(|text| text.contains(words))
}

fn is_central_shown(controller: &WindowController) -> bool {
    crate::probe::central_window(controller).is_some_and(|central| on_screen(&central))
}

fn picture(controller: &WindowController, name: &str) {
    if let Some(window) = controller.window() {
        snapshot(&window, name);
    }
}

/// Gives the second project an automation, which the server's own overview names next.
fn automate(of: Projects) {
    let Some(workspace) = id_of(&of.b) else {
        return give_up(SCENARIO, "the second project is a workspace of the server");
    };
    let automation = Automation {
        id: "nightly".into(),
        name: NIGHTLY.into(),
        workspace,
        work: Work::Script {
            text: "true".into(),
            again_at_limit: false,
        },
        schedule: Schedule::Day {
            at: Moment::of(3, 0),
            days: Vec::new(),
        },
        on: true,
        most_minutes: None,
    };
    let Ok(call) = ide_wire::Call::addon(AUTOMATIONS, &AutomationCall::Set { automation }) else {
        return give_up(SCENARIO, "the automation can be sent");
    };
    crate::server_workspaces::ask_on(&app(), None, call, |_, reply| {
        check("the server takes the automation", reply.is_ok(), "");
    });
    let probe = of.b.clone();
    wait_until(
        move || count(&probe).is_some(),
        move |has_row| {
            let count = count(&of.b);
            check(
                "the symbol stands first and counts the one reply the artificial server holds",
                has_row && count == Some(1) && crate::probe::shown_symbols(&of.b).first() == Some(&Panel::Central),
                format!("{count:?}"),
            );
            of.b.sidebar().activate_panel(Panel::Central);
            check(
                "the symbol changes the sidebar alone",
                on_screen(&of.b) && view(&of.b).is_some() && !is_central_shown(&of.b),
                "",
            );
            click(&of.b);
            let probe = of.b.clone();
            wait_until(
                move || is_central_shown(&probe) && says(&probe, NIGHTLY),
                move |shown| fixed(of, shown),
            );
        },
    );
}

fn fixed(of: Projects, shown: bool) {
    check(
        "the first row of the overview leads to the conversation",
        shown,
        format!("{:?}", texts(&of.b)),
    );
    let (Some(central), Some((tab, _))) = (crate::probe::central_window(&of.b), crate::probe::fixed_tab(&of.b)) else {
        return give_up(SCENARIO, "the central workspace has its tab");
    };
    let titles = crate::probe::tab_titles(&central);
    central.tabs().close(tab);
    check(
        "its one tab cannot be closed",
        titles == [t("Zentrale")] && crate::probe::tab_titles(&central) == titles,
        format!("{titles:?} → {:?}", crate::probe::tab_titles(&central)),
    );
    let symbols = crate::probe::shown_symbols(&central);
    check(
        "it goes without the panels of a project",
        !symbols.is_empty() && !symbols.iter().any(|panel| LACKING.contains(panel)),
        format!("{symbols:?}"),
    );
    let is_marked = view(&of.b).is_some_and(|view| page::is_talk_picked(&view));
    check("the row of the conversation is marked", is_marked, "");
    let opened = view(&of.b).is_some_and(|view| page::pick(&view, NIGHTLY) && page::press_return(&view));
    let probe = of.b.clone();
    wait_until(
        move || on_screen(&probe) && crate::probe::kind_in_front(&probe) == Some(TabKind::Automation),
        move |came| {
            check(
                "Return opens an automation in its own project",
                opened && came,
                format!("{:?}", crate::probe::tab_titles(&of.b)),
            );
            terminal(of);
        },
    );
}

/// The server's tab that a terminal of `controller`'s window shows.
fn tab_of_terminal(controller: &WindowController) -> Option<String> {
    let views = ide_ui_terminal::probe::state().all().into_iter();
    let mut own = views.filter(|view| view.window_id().get() == controller.id().get());
    app().server_tabs().tab_of(&Local::Terminal(own.next()?.id()))
}

/// Gives the first project a terminal, which an entry of the overview then names by the server's tab.
fn terminal(of: Projects) {
    let folder = of.a.folder().project();
    crate::terminal::open_tab(&of.a, folder.as_deref());
    of.a.tabs().open_file(&folder.unwrap_or_default().join(FILES[0].0));
    let probe = of.a.clone();
    wait_until(
        move || tab_of_terminal(&probe).is_some(),
        move |_| {
            let (Some(workspace), Some(tab)) = (id_of(&of.a), tab_of_terminal(&of.a)) else {
                return give_up(SCENARIO, "the server keeps the terminal of the first project");
            };
            click(&of.b);
            stands_in(of, stand_in::filled(&workspace, &tab));
        },
    );
}

fn stands_in(of: Projects, overview: CentralOverview) {
    crate::probe::stand_in_overview(&app(), overview.clone());
    let probe = of.b.clone();
    wait_until(
        move || is_central_shown(&probe) && says(&probe, stand_in::QUESTION),
        move |_| {
            let said = texts(&of.b);
            let groups: Vec<&String> = said.iter().filter(|text| text.starts_with('#')).collect();
            check(
                "the overview has its three groups",
                groups.len() == 3 && said.len() == 12,
                format!("{said:?}"),
            );
            check(
                "every state is said in words",
                [
                    t("Rückfrage"),
                    t("Freigabe"),
                    t("Abnahme"),
                    t("Befund"),
                    t("Anmeldung nötig"),
                ]
                .iter()
                .all(|state| said.iter().any(|text| text.contains(state)))
                    && said
                        .iter()
                        .any(|text| text.contains(&tf("{} fehlgeschlagen", &["Nächtlicher Test"]))),
                format!("{said:?}"),
            );
            let count = crate::probe::central_window(&of.b).and_then(|central| count(&central));
            check("the symbol counts what waits", count == Some(6), format!("{count:?}"));
            looks(&of);
            keeps_selection(&of, overview);
            opens_terminal(of);
        },
    );
}

/// The filled overview as it is and dark.
fn looks(of: &Projects) {
    let central = crate::probe::central_window(&of.b);
    let Some(window) = central.and_then(|central| central.window()) else {
        return;
    };
    lines_up(&of.b);
    snapshot(&window, "central-overview");
    // SAFETY: The appearance's name is a constant AppKit defines for the life of the process.
    let dark = unsafe { NSAppearanceNameDarkAqua };
    window.setAppearance(NSAppearance::appearanceNamed(dark).as_deref());
    snapshot(&window, "central-overview-dark");
    window.setAppearance(None);
    let whole = view(&of.b).is_some_and(|view| page::shows_whole(&view, stand_in::LONG));
    check("the row of a long title is as high as its lines", whole, "");
}

/// Every row of the overview begins below the panel's title, as the rows of the other panels do.
fn lines_up(controller: &WindowController) {
    let edges = view(controller)
        .map(|view| page::leading_edges(&view))
        .unwrap_or_default();
    // A label draws its text 2 points into its frame, which the title does 8 points from the edge.
    check(
        "the overview's rows line up with the panel's title",
        !edges.is_empty() && edges.iter().all(|edge| (6.0..=8.0).contains(edge)),
        format!("{edges:?}"),
    );
}

/// The automations begin below the toolbar and the tab bar, not under them.
fn starts_below_bars(controller: &WindowController) {
    let room = crate::probe::automations_of(controller).and_then(|view| page::room_above(&view));
    check(
        "the automations begin below the window's bars",
        room.is_some_and(|room| (0.0..=100.0).contains(&room)),
        format!("{room:?}"),
    );
}

fn keeps_selection(of: &Projects, mut overview: CentralOverview) {
    let Some(view) = view(&of.b) else { return };
    page::focus(&view);
    let picked = page::pick(&view, stand_in::RUNNING);
    overview.waiting.remove(0);
    crate::probe::stand_in_overview(&app(), overview);
    let now = page::picked(&view);
    check(
        "the selection stays with its entry when the overview changes",
        picked && !says(&of.b, stand_in::QUESTION) && now.as_deref() == Some(stand_in::RUNNING),
        format!("{now:?}"),
    );
}

fn opens_terminal(of: Projects) {
    let pressed = view(&of.b).is_some_and(|view| page::press_return(&view));
    let probe = of.a.clone();
    wait_until(
        move || on_screen(&probe) && crate::probe::kind_in_front(&probe) == Some(TabKind::Terminal),
        move |came| {
            check(
                "an entry opens its tab in its own project",
                pressed && came && !on_screen(&of.b) && !is_central_shown(&of.b),
                format!("{:?}", crate::probe::kind_in_front(&of.a)),
            );
            picture(&of.a, "central-row");
            second_window(of);
        },
    );
}

/// A third project in a window of its own, which shows the same overview.
fn second_window(of: Projects) {
    let made = helpers::make_project("central-c", &FILES);
    let (Ok(folder), Some(mtm)) = (made, MainThreadMarker::new()) else {
        return give_up(SCENARIO, "the third project is made");
    };
    crate::trust::trust(&folder);
    helpers::open_beside(mtm, &folder);
    helpers::wait_for_window(&folder, move |c| {
        let Some(c) = c else {
            return give_up(SCENARIO, "the third project has a window");
        };
        click(&of.a);
        click(&c);
        let (first, second) = (of.a.clone(), c.clone());
        wait_until(
            move || is_central_shown(&first) && is_central_shown(&second),
            move |shown| {
                let same = texts(&of.a) == texts(&c) && !texts(&c).is_empty();
                check(
                    "two windows show the same overview",
                    shown && same,
                    format!("{:?}", texts(&c)),
                );
                without_entries(of, c);
            },
        );
    });
}

fn without_entries(of: Projects, c: Window) {
    let cx = app();
    let states = [
        (Some(stand_in::empty(2)), t("Nichts wartet auf dich"), "central-empty"),
        (
            Some(stand_in::empty(0)),
            t("Kein Projekt ausgewählt"),
            "central-no-project",
        ),
        (None, t("Server nicht erreichbar"), "central-no-server"),
    ];
    let central = crate::probe::central_window(&of.a);
    for (overview, words, name) in states {
        match overview {
            Some(overview) => crate::probe::stand_in_overview(&cx, overview),
            None => crate::probe::stand_in_no_server(&cx),
        }
        let said = [texts(&of.a), texts(&c)];
        check(
            "the overview without entries says why in both windows",
            said.iter().all(|said| said == &[words]),
            format!("{said:?}"),
        );
        if let Some(central) = &central {
            picture(central, name);
        }
    }
    crate::probe::real_overview(&cx);
    let probe = of.a.clone();
    wait_until(move || says(&probe, NIGHTLY), move |_| restart(of, c));
}

fn restart(of: Projects, c: Window) {
    let cx = app();
    let before = cx.server().client();
    crate::server_link::restart(&cx);
    let probe = of.a.clone();
    let is_new = move || {
        let now = app().server().client();
        now.is_some_and(|now| before.as_ref().is_none_or(|before| !Arc::ptr_eq(before, &now)))
    };
    wait_until(
        move || is_new() && says(&probe, NIGHTLY),
        move |back| {
            check(
                "a restart of the server keeps the central workspace and what it shows",
                back && is_central_shown(&of.a) && is_central_shown(&c),
                format!("{:?}", texts(&of.a)),
            );
            talk::run(of, c);
        },
    );
}
