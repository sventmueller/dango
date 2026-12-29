//! Opening a project: in the window that shows it, in the one in front or in one of its own.

use std::path::PathBuf;
use std::rc::Rc;

use ide_core::lane::READS;
use ide_core::settings::State;
use ide_ui_common::disk;
use ide_workspaces::windows::{Front, Route, route};
use objc2::MainThreadMarker;
use objc2::rc::Retained;

use super::beyond::Then;
use super::flow::{self, Target};
use super::{AppContext, WindowController};

/// Shows `folder` in its window if one has it open, else as a workspace of the window in front while workspaces are on
/// (E202) or in place of its folder, else in an empty window or a new one.
pub(crate) fn open_project(cx: &Rc<AppContext>, mtm: MainThreadMarker, folder: PathBuf) {
    open_project_from(cx, folder, super::frontmost(mtm));
}

/// `open_project` with `target` in place of the window in front, such as the window whose welcome tab was clicked.
/// A folder the server does not list yet becomes a workspace there first, and its window opens once it is one.
pub(crate) fn open_project_from(cx: &Rc<AppContext>, folder: PathBuf, target: Option<Retained<WindowController>>) {
    let (back, target) = (cx.back(), target.map(|target| target.id().get()));
    disk::asked(
        &READS,
        "opening a folder",
        move || real_folder(folder),
        move |folder| {
            back.with(|cx| {
                if let (Some(folder), Some(mtm)) = (folder, MainThreadMarker::new()) {
                    open_folder(cx, mtm, folder, target.and_then(|id| cx.windows().get(id)));
                }
            });
        },
    );
}

/// `folder` with its links resolved, if there is one.
fn real_folder(folder: PathBuf) -> Option<PathBuf> {
    ide_core::main_guard::blocking("opening a folder");
    folder.is_dir().then(|| folder.canonicalize().unwrap_or(folder))
}

/// `open_project_from` for `folder`, which is there, its links resolved.
fn open_folder(
    cx: &Rc<AppContext>,
    mtm: MainThreadMarker,
    folder: PathBuf,
    target: Option<Retained<WindowController>>,
) {
    let _ = State::load_user().note_recent(&folder);
    if super::open_projects(cx).contains(&folder) {
        show_project(cx, mtm, folder, target);
        return;
    }
    let listed = folder.clone();
    let shown: Then = Box::new(move |cx| show_project(cx, mtm, folder, target));
    cx.beyond().workspaces.ensure(cx, &listed, shown);
}

/// Shows `folder`, a listed workspace's, as `open_project_from` decided.
fn show_project(
    cx: &Rc<AppContext>,
    mtm: MainThreadMarker,
    folder: PathBuf,
    target: Option<Retained<WindowController>>,
) {
    let target = target.filter(|target| !target.is_closed());
    let shown = super::open_projects(cx).contains(&folder);
    let state = target.as_ref().map(|target| Target {
        folder: target.folder().project().is_some() || target.workspace().is_central(),
        asks: target.window().is_some_and(|w| w.attachedSheet().is_some()),
    });
    let front = flow::front(state.as_ref());
    match (route(super::workspaces::enabled(), front, shown), target) {
        (Route::Replace, Some(target)) => target.folder().open_in_place(folder),
        (Route::Join, Some(target)) => {
            super::workspaces::join(&target, folder);
        }
        (Route::Window, _) if front == Front::Asking => {
            WindowController::open_new(cx, mtm, Some(folder))
                .restoring()
                .open_layout();
        }
        _ => {
            WindowController::open(cx, mtm, Some(folder));
        }
    }
}
