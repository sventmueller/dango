//! The welcome tab. A window without a folder shows what to open and the folders opened recently (`start`); a
//! workspace with a folder shows the project's start page (`project`) with what there is to continue (`resume`).

mod layout;
mod project;
mod resume;
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
mod start;

use std::path::Path;

use objc2::rc::Retained;
use objc2::{MainThreadOnly, Message};
use objc2_app_kit::{NSUserInterfaceItemIdentification, NSView};
use splat_i18n::t;

use super::{TabId, TabKind, WindowController};
use crate::context::AppContext;
pub(super) use resume::State;
pub(super) use resume::{new_order, open_file, open_order, resume_session};
pub(crate) use start::folder_of;

/// Brings the welcome page of `controller`'s window to the front, or opens it; its number.
pub(crate) fn open(controller: &WindowController) -> TabId {
    let open = controller
        .tabs()
        .documents()
        .into_iter()
        .find(|doc| doc.kind == TabKind::Welcome)
        .map(|doc| doc.id);
    match open {
        Some(id) => {
            controller.tabs().select(id);
            came_back(controller);
            id
        }
        None => add(controller),
    }
}

/// Opens a welcome page; its number.
pub(super) fn add(controller: &WindowController) -> TabId {
    controller
        .tabs()
        .add(TabKind::Welcome, None, t("Willkommen"), view(controller))
}

/// The welcome page for `controller`'s window, which `rebuild` fills anew when the window takes up another folder.
fn view(controller: &WindowController) -> Retained<NSView> {
    let view = NSView::new(controller.mtm());
    fill(controller, &view);
    view
}

fn fill(controller: &WindowController, view: &NSView) {
    match controller.folder().project() {
        Some(root) => project::fill(controller, view, &root),
        None => start::fill(controller, view),
    }
}

/// The view of the window's welcome page, while it has one.
fn page(controller: &WindowController) -> Option<Retained<NSView>> {
    controller
        .tabs()
        .documents()
        .into_iter()
        .find(|doc| doc.kind == TabKind::Welcome)
        .map(|doc| doc.view.clone())
}

/// The window took up another folder, or let its folder go: its welcome page shows the window as it is now.
pub(super) fn rebuild(controller: &WindowController) {
    let Some(page) = page(controller) else { return };
    for view in page.subviews().iter() {
        view.removeFromSuperview();
    }
    fill(controller, &page);
}

/// The welcome page came to the front again: what there is to continue is read anew.
pub(super) fn came_back(controller: &WindowController) {
    if let Some(page) = page(controller) {
        resume::refresh(controller, &page);
    }
}

/// The workspace's name changed: the project's start page says the new one.
pub(super) fn renamed(controller: &WindowController) {
    if let Some(page) = page(controller) {
        project::show_name(controller, &page);
    }
}

/// The Git panel or the CI panel of the window read again: the project's status line says what they read.
pub(super) fn status_changed(controller: &WindowController) {
    if let Some(page) = page(controller) {
        project::show_status(controller, &page);
    }
}

/// The work orders of the folder `root` changed: the welcome pages of its windows list those that run.
pub(crate) fn orders_changed(cx: &AppContext, root: &Path) {
    for controller in cx.windows().all() {
        if controller.folder().project_root().as_deref() == Some(root)
            && let Some(page) = page(&controller)
        {
            resume::orders_changed(&controller, &page);
        }
    }
}

/// Names `view` for the code that finds it again on the page, and the self-test.
fn mark(view: &NSView, id: &str) {
    view.setIdentifier(Some(&crate::util::ns(id)));
}

/// The view below `view` that `mark` named `id`.
fn find(view: &NSView, id: &str) -> Option<Retained<NSView>> {
    if view.identifier().is_some_and(|own| own.to_string() == id) {
        return Some(view.retain());
    }
    view.subviews().iter().find_map(|sub| find(&sub, id))
}
