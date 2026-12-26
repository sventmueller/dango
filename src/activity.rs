//! What the activity view lists of a folder window beside its agent tabs: the sessions of its orders, its debug
//! sessions and the processes the supervisor keeps.

use std::rc::Rc;
use std::time::SystemTime;

use ide_process::{Kind, ProcessInfo, Supervisor};
use ide_ui_activity::model::{Action, Line, Section, Tint, process_line};
use ide_ui_common::workspace_host::Tabs;
use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::NSToolbarItem;
use splat_i18n::t;

use crate::window::WindowController;

pub(crate) fn sections(controller: &WindowController) -> Vec<Section> {
    let now = SystemTime::now();
    vec![
        ide_ui_agent::activity_section(
            &ide_ui_agent::of_workspace(controller.context().agent(), controller),
            now,
        ),
        Section::new(t("Aufträge"), order_lines(controller)),
        Section::new(t("Debuggen"), debug_lines(controller)),
        Section::new(t("Prozesse"), process_lines(controller, now)),
    ]
}

/// How many things run in `controller`'s window, for the tooltip.
pub(crate) fn count(controller: &WindowController) -> usize {
    ide_ui_agent::activity_count(&ide_ui_agent::of_workspace(controller.context().agent(), controller))
        + processes().len()
        + orders(controller).len()
}

pub(crate) fn toolbar_item(controller: &WindowController) -> Retained<NSToolbarItem> {
    let (state, workspace) = (controller.context().activity(), controller.handle().id());
    ide_ui_activity::toolbar_item(state, workspace, count(controller), controller.mtm())
}

/// Tells the activity view that something changed in `controller`'s window.
pub(crate) fn refresh(controller: &WindowController) {
    ide_ui_companion::changed(controller.context().companion());
    ide_ui_activity::changed(controller.context().activity(), controller.handle().id());
}

/// The supervisor's processes the list shows: not the agents, which have their own lines, and not git.
fn processes() -> Vec<ProcessInfo> {
    Supervisor::global()
        .running()
        .into_iter()
        .filter(|p| !matches!(p.kind, Kind::Agent | Kind::Git))
        .collect()
}

/// The lines of the supervisor's processes; those of a terminal, or started in one, can show its tab.
fn process_lines(controller: &WindowController, now: SystemTime) -> Vec<Line> {
    let workspace = controller.handle();
    processes()
        .iter()
        .map(|p| {
            let tab = matches!(p.kind, Kind::Terminal | Kind::DevServer)
                .then(|| crate::terminal::tab_of_process(controller, p.pid))
                .flatten();
            let show = tab.map(|tab| {
                Action::new(format!("show-terminal:{}", tab.get()), move || {
                    workspace.select_tab_by_id(tab);
                })
            });
            process_line(p, now, show)
        })
        .collect()
}

fn debug_lines(controller: &WindowController) -> Vec<Line> {
    let workspace = controller.handle();
    let state = controller.context().debug();
    ide_ui_debug::activity(state, workspace)
        .into_iter()
        .map(|(id, name, detail)| {
            Line::new("ladybug", Tint::Accent, name, detail)
                .button(
                    t("Zeigen"),
                    Action::new(format!("show-debug:{id}"), move || ide_ui_debug::show(workspace)),
                )
                .button(
                    t("Stopp"),
                    Action::new(format!("stop-debug:{id}"), {
                        let state = Rc::downgrade(state);
                        move || {
                            if let Some(state) = state.upgrade() {
                                ide_ui_debug::stop(&state, workspace, id);
                            }
                        }
                    }),
                )
        })
        .collect()
}

/// The working sessions of the orders of `controller`'s folder, which run without an agent tab.
fn orders(controller: &WindowController) -> Vec<(String, ide_factory::Role, ide_factory::SessionKey)> {
    controller.folder().project_root().map_or_else(Vec::new, |root| {
        crate::leitstand::factory(controller.context(), &root).activity()
    })
}

/// The lines of those sessions: each names the order and its role and can stop the turn, which leaves the order
/// waiting for the user.
fn order_lines(controller: &WindowController) -> Vec<Line> {
    let workspace = controller.handle();
    let root = controller.folder().project_root().unwrap_or_default();
    orders(controller)
        .into_iter()
        .map(|(name, kind, key)| {
            let id = format!("stop-order:{key:?}");
            let root = root.clone();
            let stop = move || {
                if let Some(c) = crate::window::by_id(ide_ui_common::workbench::window_of(workspace.id())) {
                    crate::leitstand::factory(c.context(), &root).stop_turn(&key);
                }
            };
            Line::new("gearshape.2", Tint::Accent, name, role(kind)).button(t("Stopp"), Action::new(id, stop))
        })
        .collect()
}

/// The role's name in the activity view.
fn role(role: ide_factory::Role) -> &'static str {
    match role {
        ide_factory::Role::Planner => t("Planer"),
        ide_factory::Role::Builder => t("Builder"),
        ide_factory::Role::Reviewer => t("Prüfer"),
        ide_factory::Role::Scout => t("Helfer"),
    }
}
