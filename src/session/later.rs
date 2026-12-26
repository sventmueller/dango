//! The workspaces that were off screen at the last quit come back after the windows show, one per turn of the main
//! queue, each in its place of its group (E202); their rows show in the workspaces panel from the start.

use std::rc::Rc;

use dispatch2::MainThreadBound;
use ide_window_model::launch::Returning;
use objc2::MainThreadMarker;
use objc2::rc::Retained;

use super::{Restore, WindowRecord};
use crate::util::main_soon;
use crate::window::AppContext;
use crate::window::WindowController;
use crate::window::workspaces::Coming;

/// What the workspaces still to come back need.
pub(super) struct Later {
    pub(super) cx: Rc<AppContext>,
    pub(super) restore: Rc<Restore>,
    pub(super) windows: Vec<WindowRecord>,
    pub(super) waiting: Returning<Retained<WindowController>>,
    /// The machines of the remote workspaces, held until their windows hold them.
    pub(super) remotes: Vec<Rc<ide_ui_remote::Remote>>,
}

/// Puts the waiting workspaces back, one per turn of the main queue; the record of the windows is not written until
/// they are all back, so that a crash before keeps the last run's.
pub(super) fn start(later: Later, mtm: MainThreadMarker) {
    later.cx.session().set_restoring(true);
    later.cx.workspaces().expect(coming(&later));
    for front in later.waiting.fronts() {
        crate::window::workspaces::refresh(front);
    }
    next(later, mtm);
}

/// The rows of the workspaces still to come back, each at its place among all workspaces of its group.
fn coming(later: &Later) -> Vec<Coming> {
    let untitled = splat_i18n::t("Ohne Ordner");
    (later.waiting.coming(&later.windows).into_iter())
        .map(|(index, front, slot)| {
            let record = &later.windows[index];
            Coming {
                front: front.id(),
                slot,
                id: Coming::id_of(index),
                title: ide_workspaces::windows::title(record.name.as_deref(), record.project.as_deref(), untitled),
                folder: record.project.clone(),
            }
        })
        .collect()
}

fn next(later: Later, mtm: MainThreadMarker) {
    if later.waiting.is_empty() {
        finish(later);
        return;
    }
    let later = MainThreadBound::new(later, mtm);
    main_soon(move || {
        if let Some(mtm) = MainThreadMarker::new() {
            step(later.into_inner(mtm), mtm);
        }
    });
}

fn step(mut later: Later, mtm: MainThreadMarker) {
    // A quit keeps the record of the last run, which still holds the workspaces that did not come back.
    if later.cx.session().is_quitting() {
        return;
    }
    let wanted = later.cx.workspaces().take_wanted();
    let next_one = later.waiting.next(|index| wanted == Some(Coming::id_of(index)));
    let Some((index, asked)) = next_one else {
        finish(later);
        return;
    };
    later.cx.workspaces().arrived(Some(Coming::id_of(index)));
    let record = &later.windows[index];
    let back = record.group.and_then(|group| {
        let (front, name) = later.waiting.group(group)?;
        Some((group, front.clone(), name.map(str::to_owned)))
    });
    if let Some((group, front, name)) = back.filter(|(_, front, _)| !front.is_closed()) {
        let controller = later.restore.window(&later.cx, mtm, record, true);
        let at = later.waiting.place(group, index);
        crate::window::workspaces::rejoin(&front, name.as_deref(), &controller, record.name.clone(), at);
        if asked {
            crate::window::workspaces::show(&controller);
        }
    }
    next(later, mtm);
}

fn finish(later: Later) {
    let Later {
        cx, restore, remotes, ..
    } = later;
    drop(remotes);
    cx.workspaces().arrived(None);
    cx.session().set_restoring(false);
    restore.all_opened(&cx);
    crate::window::record::changed();
    crate::server_tabs::follow_all(&cx);
}
