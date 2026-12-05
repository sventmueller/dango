//! The `memory` scenario: the app's own physical footprint with several workspaces that each hold an AI tab, with every
//! panel shown once, and after all but one workspace closed (E197).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use ide_core::system::physical_footprint;
use objc2::MainThreadMarker;
use objc2::rc::Weak;
use objc2_app_kit::NSView;

use super::{check, finish, give_up, helpers};
use crate::window::{Panel, WindowController};

const NAME: &str = "memory";
const WORKSPACES: usize = 6;
const MIB: f64 = 1024.0 * 1024.0;

type Readings = Rc<RefCell<Vec<(String, f64)>>>;

pub(super) fn run() {
    let folders: Vec<PathBuf> = (0..WORKSPACES)
        .map(|n| {
            let name = format!("memory-{n}");
            let root =
                helpers::make_project(&name, &[("main.rs", "fn main() {}\n")]).unwrap_or_else(|_| helpers::root(&name));
            crate::project::trust(&root);
            root.canonicalize().unwrap_or(root)
        })
        .collect();
    add(Rc::new(folders), 0, Readings::default());
}

/// Opens the `n`th workspace, then an AI tab in it, reading the footprint after each.
fn add(folders: Rc<Vec<PathBuf>>, n: usize, readings: Readings) {
    let Some(folder) = folders.get(n).cloned() else {
        return panel(folders, 0, readings);
    };
    if let Some(mtm) = MainThreadMarker::new() {
        crate::app::open_project(&crate::context::app(), mtm, folder.clone());
    }
    let probe = folder.clone();
    helpers::wait_until(
        move || helpers::window_of(&probe).is_some_and(|w| shown(&w)),
        move |opened| {
            if !opened {
                return give_up(NAME, "the workspace opens");
            }
            settled(move || {
                read(&readings, format!("workspace {}", n + 1));
                let Some(tab) = helpers::window_of(&folder).and_then(|w| ide_ui_agent::open_replay(&w)) else {
                    return give_up(NAME, "an AI tab opens");
                };
                tab.probe().feed(&super::agent::long_session());
                settled(move || {
                    read(&readings, format!("AI tab {}", n + 1));
                    add(folders, n + 1, readings);
                });
            });
        },
    );
}

/// Shows the `n`th panel of the workspace that shows.
fn panel(folders: Rc<Vec<PathBuf>>, n: usize, readings: Readings) {
    let Some(panel) = Panel::ALL.get(n).copied() else {
        return close(&folders, readings);
    };
    let Some(controller) = folders.last().and_then(|folder| helpers::window_of(folder)) else {
        return give_up(NAME, "the last workspace is open");
    };
    controller.activate_panel(panel);
    settled(move || {
        read(&readings, format!("panel {panel:?}"));
        self::panel(folders, n + 1, readings);
    });
}

/// What the pages of every panel of `folders`' workspaces hold.
fn panel_views(folders: &[PathBuf]) -> Vec<(Panel, Weak<NSView>)> {
    folders
        .iter()
        .filter_map(|folder| helpers::window_of(folder))
        .flat_map(|controller| Panel::ALL.map(|panel| (panel, controller.panel_page(panel))))
        .filter_map(|(panel, page)| Some((panel, page?)))
        .flat_map(|(panel, page)| page.subviews().to_vec().into_iter().map(move |view| (panel, view)))
        .map(|(panel, view)| (panel, Weak::from(&*view)))
        .collect()
}

/// Closes every workspace but the first.
fn close(folders: &[PathBuf], readings: Readings) {
    let views = panel_views(&folders[1..]);
    for folder in &folders[1..] {
        if let Some(controller) = helpers::window_of(folder) {
            controller.remove_workspace();
        }
    }
    let gone: Vec<PathBuf> = folders[1..].to_vec();
    helpers::wait_until(
        move || gone.iter().all(|folder| helpers::window_of(folder).is_none()),
        move |closed| {
            settled(move || {
                read(&readings, "one workspace left".into());
                let kept: Vec<Panel> = (views.iter())
                    .filter(|(_, view)| view.load().is_some())
                    .map(|(panel, _)| *panel)
                    .collect();
                check(
                    "a closed workspace's panels go with it",
                    !views.is_empty() && kept.is_empty(),
                    format!("{} views, still there: {kept:?}", views.len()),
                );
                report(&readings.borrow(), closed);
                finish(NAME);
            });
        },
    );
}

fn report(readings: &[(String, f64)], closed: bool) {
    let peak = readings.iter().map(|(_, mib)| *mib).fold(0.0, f64::max);
    let told: Vec<String> = readings.iter().map(|(what, mib)| format!("{what} {mib:.0}")).collect();
    check(
        "the app's footprint is read at every step",
        closed && readings.len() == 2 * WORKSPACES + Panel::ALL.len() + 1 && readings.iter().all(|(_, mib)| *mib > 0.0),
        format!("MiB: {}", told.join(", ")),
    );
    if super::snappy::timed_run() {
        ide_core::perf::value("memory: six workspaces with an AI tab each", "MB", true, peak);
    }
}

/// Runs `then` once every window drew what the step attached and the freed pages went back, which
/// `ide_core::memory` otherwise does two seconds after a release.
fn settled(then: impl FnOnce() + 'static) {
    helpers::wait_windows_drawn(move || {
        ide_core::memory::give_back_now();
        then();
    });
}

fn read(readings: &Readings, what: String) {
    let bytes = physical_footprint(std::process::id()).unwrap_or_default();
    readings.borrow_mut().push((what, bytes as f64 / MIB));
}

fn shown(controller: &WindowController) -> bool {
    !controller.is_away() && controller.windows_on_screen() > 0
}
