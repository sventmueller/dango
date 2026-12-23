//! The Problems panel (E369): per window the problems of its folder that the language servers published and that
//! failed commands printed in a terminal (E349), read again shortly after either changes, at once while the panel
//! shows and otherwise when it comes into view.

mod rows;
mod view;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ide_ui_common::workbench::Panel;
use objc2::rc::Retained;

use crate::context::AppContext;
use crate::window::WindowController;
use ide_ui_common::workspace_host::WindowId;
use ide_window_model::problems::{Filter, Problems};
use view::ProblemsPanel;
#[cfg(feature = "selftest")]
pub(crate) use view::selftest_probe;

/// How long changes gather before the panels read them, as servers publish file after file.
const SETTLE: Duration = Duration::from_millis(250);

/// The Problems panels of every window.
#[derive(Default)]
pub(crate) struct ProblemsPanels {
    panels: RefCell<Vec<(WindowId, Retained<ProblemsPanel>)>>,
    /// Whether the language servers tell the panels of what they publish.
    listening: Cell<bool>,
}

/// The window shows a folder: its panel takes the place of the placeholder.
pub(crate) fn attach(controller: &WindowController) {
    let Some(root) = controller.folder().project_root() else {
        return;
    };
    let cx = controller.context();
    listen(cx);
    let panel = ProblemsPanel::new(controller, root);
    if let Some(page) = panel.page() {
        controller.sidebar().set_panel_page(Panel::Problems, page);
    }
    let mut panels = cx.problems().panels.borrow_mut();
    panels.retain(|(window, _)| *window != controller.id());
    panels.push((controller.id(), panel.clone()));
    drop(panels);
    let problems = read(cx, &panel);
    count(cx, controller.id(), &problems);
    panel.set_problems(problems);
}

/// The window's folder closes: its panel goes.
pub(crate) fn window_closed(controller: &WindowController) {
    controller
        .context()
        .problems()
        .panels
        .borrow_mut()
        .retain(|(window, _)| *window != controller.id());
}

/// The window shows its Problems panel: it reads what changed while it was hidden.
pub(crate) fn shown(controller: &WindowController) {
    let cx = controller.context();
    if let Some(panel) = panel_of(cx, controller.id())
        && panel.is_stale()
    {
        load(cx, &panel);
    }
}

/// The problems changed: the panels on screen read them now, the others once they show.
pub(crate) fn changed(cx: &AppContext) {
    let panels: Vec<(WindowId, Retained<ProblemsPanel>)> = cx.problems().panels.borrow().clone();
    for (window, panel) in panels {
        let problems = read(cx, &panel);
        count(cx, window, &problems);
        if panel.on_screen() {
            panel.set_problems(problems);
        } else {
            panel.mark_stale();
        }
    }
}

/// Shows on the window's Problems symbol how many errors and warnings `problems` holds.
fn count(cx: &AppContext, window: WindowId, problems: &Problems) {
    let [errors, warnings, _] = problems.counts(&Filter::default());
    if let Some(controller) = cx.windows().get(window.get()) {
        controller.sidebar().set_problem_counts(errors, warnings);
    }
}

fn panel_of(cx: &AppContext, window: WindowId) -> Option<Retained<ProblemsPanel>> {
    cx.problems()
        .panels
        .borrow()
        .iter()
        .find(|(id, _)| *id == window)
        .map(|(_, panel)| panel.clone())
}

fn load(cx: &AppContext, panel: &ProblemsPanel) {
    panel.set_problems(read(cx, panel));
}

fn read(cx: &AppContext, panel: &ProblemsPanel) -> Problems {
    let root = panel.root();
    Problems::merge(
        ide_ui_lsp::published_below(cx.lsp(), root),
        cx.terminals().problems().below(root),
    )
}

/// Has the language servers report what they publish, once; the reports of a moment come as one.
fn listen(cx: &Rc<AppContext>) {
    if cx.problems().listening.replace(true) {
        return;
    }
    let back = cx.back();
    let pending = Arc::new(AtomicBool::new(false));
    ide_ui_lsp::on_published(cx.lsp(), move || {
        if pending.swap(true, Ordering::AcqRel) {
            return;
        }
        let (back, pending) = (back.clone(), pending.clone());
        crate::util::main_after(SETTLE, move || {
            pending.store(false, Ordering::Release);
            back.with(|cx| changed(cx));
        });
    });
}
