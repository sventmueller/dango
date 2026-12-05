//! The `workspaces-full-screen` scenario (E202): a switch while the workspace that shows is in full screen leaves full
//! screen, shows the other workspace in its place and takes full screen there, with real full screen and its own
//! space. That needs a space and the active app, which the runner has neither of, so the scenario skips itself there and
//! runs by hand, as docs/development.md says.

use std::path::{Path, PathBuf};

use objc2::MainThreadMarker;
use objc2::rc::Retained;

use super::helpers::{self, wait_until, window_of};
use super::{check, finish, give_up, skip, snapshot};
use crate::window::{WindowController, workspaces};

const SCENARIO: &str = "workspaces-full-screen";

fn folder(name: &str) -> PathBuf {
    let root = helpers::make_project(name, &[("main.rs", "fn main() {}\n")]).unwrap_or_else(|_| helpers::root(name));
    crate::project::trust(&root);
    root.canonicalize().unwrap_or(root)
}

fn open(folder: &Path) {
    if let Some(mtm) = MainThreadMarker::new() {
        crate::app::open_project(&crate::context::app(), mtm, folder.to_path_buf());
    }
}

fn shown(controller: &WindowController) -> bool {
    !controller.is_away() && controller.windows_on_screen() > 0
}

fn in_full_screen(controller: &Retained<WindowController>) -> bool {
    controller.window().is_some_and(|window| {
        window
            .styleMask()
            .contains(objc2_app_kit::NSWindowStyleMask::FullScreen)
    })
}

pub(super) fn run() {
    if std::env::var_os("IDE_SELFTEST_DISPLAY").is_some() {
        return skip(
            SCENARIO,
            "a switch in real full screen keeps full screen",
            "real full screen needs a space and the active app, which the runner forbids; docs/development.md says how to run it by hand",
        );
    }
    let (a, b) = (folder("full-a"), folder("full-b"));
    open(&a);
    let probe = a.clone();
    wait_until(
        move || window_of(&probe).is_some(),
        move |_| {
            open(&b);
            let probe = b.clone();
            wait_until(
                move || window_of(&probe).is_some_and(|w| shown(&w)),
                move |_| enter(a, b),
            );
        },
    );
}

fn enter(a: PathBuf, b: PathBuf) {
    if let Some(window) = window_of(&b).and_then(|w| w.window()) {
        window.toggleFullScreen(None);
    }
    let probe = b.clone();
    wait_until(
        move || window_of(&probe).is_some_and(|w| in_full_screen(&w)),
        move |entered| {
            check("the workspace that shows enters full screen", entered, "");
            if !entered {
                return give_up(SCENARIO, "the workspace that shows enters full screen");
            }
            match window_of(&b) {
                Some(shown) => workspaces::step(&shown, 1),
                None => return give_up(SCENARIO, "the workspace stays open"),
            }
            let (probe_a, probe_b) = (a.clone(), b.clone());
            wait_until(
                move || {
                    window_of(&probe_a).is_some_and(|w| shown(&w) && in_full_screen(&w))
                        && window_of(&probe_b).is_some_and(|w| w.is_away() && !in_full_screen(&w))
                },
                move |switched| {
                    let state = |folder: &Path| window_of(folder).map(|w| (shown(&w), w.is_away(), in_full_screen(&w)));
                    check(
                        "a switch in full screen shows the other workspace in full screen, the first off screen",
                        switched,
                        format!("a {:?}, b {:?} (shown, away, full screen)", state(&a), state(&b)),
                    );
                    let Some(window) = window_of(&a).and_then(|w| w.window()) else {
                        return give_up(SCENARIO, "the other workspace has a window");
                    };
                    snapshot(&window, "workspaces-full-screen");
                    // AppKit takes a request to leave full screen only once the way into it has settled.
                    let probe = window.clone();
                    let filling = move || probe.screen().is_some_and(|screen| screen.frame() == probe.frame());
                    wait_until(filling, move |_| {
                        helpers::wait_drawn(&window.clone(), move || {
                            window.toggleFullScreen(None);
                            let probe = a.clone();
                            wait_until(
                                move || window_of(&probe).is_some_and(|w| !in_full_screen(&w)),
                                |left| {
                                    check("full screen ends again", left, "");
                                    finish(SCENARIO);
                                },
                            );
                        })
                    });
                },
            );
        },
    );
}
