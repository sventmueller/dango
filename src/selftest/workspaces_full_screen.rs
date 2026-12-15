//! The `workspaces-full-screen` scenario (E202): a switch in full screen moves the other workspace's tabs with their
//! live views into the window in the Space, which stays in full screen, and the first workspace's tabs off screen; a
//! switch back does the same the other way, and after full screen a switch swaps windows as before. Real full screen
//! needs a Space and the active app, which the runner has neither of, so the scenario skips itself there and runs by
//! hand, as docs/development.md says.

use std::path::{Path, PathBuf};

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSSplitViewController, NSTrackingSeparatorToolbarItem, NSViewController, NSWindow, NSWindowOcclusionState,
    NSWindowStyleMask,
};

use super::helpers::{self, stays, wait_until, window_of};
use super::{check, finish, give_up, skip};
use crate::window::{WindowController, workspaces};

const SCENARIO: &str = "workspaces-full-screen";

fn folder(name: &str) -> PathBuf {
    let files = [("main.rs", "fn main() {}\n"), ("more.rs", "fn more() {}\n")];
    let root = helpers::make_project(name, &files).unwrap_or_else(|_| helpers::root(name));
    crate::project::trust(&root);
    root.canonicalize().unwrap_or(root)
}

fn open(folder: &Path) {
    if let Some(mtm) = MainThreadMarker::new() {
        crate::app::open_project(&crate::context::app(), mtm, folder.to_path_buf());
    }
}

fn shown(controller: &WindowController) -> bool {
    !controller.workspace().is_away() && crate::window::windows_on_screen(controller) > 0
}

fn window(folder: &Path) -> Option<Retained<NSWindow>> {
    window_of(folder).and_then(|w| w.window())
}

fn content(folder: &Path) -> Option<Retained<NSViewController>> {
    window(folder).and_then(|window| window.contentViewController())
}

/// Whether `window` is in full screen and macOS finished moving to its Space.
fn settled_full(window: &NSWindow) -> bool {
    window.styleMask().contains(NSWindowStyleMask::FullScreen)
        && window.isOnActiveSpace()
        && window.occlusionState().contains(NSWindowOcclusionState::Visible)
}

/// Whether `folder`'s workspace shows in `space`, the window in the Space, with the views it had before, `content`.
fn shows_in(folder: &Path, space: &NSWindow, content_before: Option<&NSViewController>) -> bool {
    window_of(folder).is_some_and(|w| shown(&w))
        && window(folder).is_some_and(|window| std::ptr::eq(&*window, space))
        && settled_full(space)
        && content(folder).as_deref().map(std::ptr::from_ref) == content_before.map(std::ptr::from_ref)
}

/// Whether the sidebar separator of `window`'s toolbar follows the divider of the split view `window` shows.
fn separator_follows(window: &NSWindow) -> bool {
    let Some(split) = window
        .contentViewController()
        .and_then(|content| content.downcast::<NSSplitViewController>().ok())
    else {
        return false;
    };
    window.toolbar().is_some_and(|toolbar| {
        toolbar.items().iter().any(|item| {
            item.downcast::<NSTrackingSeparatorToolbarItem>()
                .is_ok_and(|separator| separator.splitView() == split.splitView())
        })
    })
}

/// Whether no titlebar background lies visible in front of the sidebar's column of the split view `window` shows, where
/// its lower edge draws a line across the sidebar.
fn background_out_of_sight(window: &NSWindow) -> bool {
    let Some(split) = window
        .contentViewController()
        .and_then(|content| content.downcast::<NSSplitViewController>().ok())
    else {
        return false;
    };
    let subviews = split.splitView().subviews();
    let is_background =
        |view: &objc2_app_kit::NSView| view.class().name().to_bytes().ends_with(b"NSTitlebarBackgroundView");
    subviews.iter().enumerate().all(|(index, background)| {
        !is_background(&background)
            || background.frame().origin.x >= 1.0
            || background.alphaValue() == 0.0
            || !subviews.iter().take(index).any(|column| {
                !is_background(&column)
                    && column.frame().size.width >= 1.0
                    && (column.frame().origin.x - background.frame().origin.x).abs() < 1.0
                    && (column.frame().size.width - background.frame().size.width).abs() < 1.0
            })
    })
}

/// The sizes of the app's windows that show now in the normal layer, as the window server has them.
fn sizes_on_screen() -> Vec<(f64, f64)> {
    use objc2::runtime::AnyObject;
    use objc2_core_foundation::CFRetained;
    use objc2_core_graphics::{CGWindowListCopyWindowInfo, CGWindowListOption};
    use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};
    let Some(list) = CGWindowListCopyWindowInfo(CGWindowListOption::OptionOnScreenOnly, 0) else {
        return Vec::new();
    };
    // SAFETY: The list is a CFArray of CFDictionaries with CFString keys, toll-free bridged; it outlives the borrow.
    let list: &NSArray<NSDictionary<NSString, AnyObject>> = unsafe {
        CFRetained::as_ptr(&list)
            .cast::<NSArray<NSDictionary<NSString, AnyObject>>>()
            .as_ref()
    };
    let number = |info: &NSDictionary<NSString, AnyObject>, key: &str| {
        info.objectForKey(&NSString::from_str(key))
            .and_then(|value| value.downcast::<NSNumber>().ok())
    };
    let pid = std::process::id();
    list.iter()
        .filter(|info| number(info, "kCGWindowOwnerPID").is_some_and(|n| n.unsignedIntValue() == pid))
        .filter(|info| number(info, "kCGWindowLayer").is_some_and(|n| n.intValue() == 0))
        .filter_map(|info| {
            let bounds = info
                .objectForKey(&NSString::from_str("kCGWindowBounds"))?
                .downcast::<NSDictionary>()
                .ok()?;
            // SAFETY: The window server's bounds are a dictionary of CFString keys and CFNumber values.
            let bounds = unsafe { Retained::cast_unchecked::<NSDictionary<NSString, AnyObject>>(bounds) };
            let value = |key| number(&bounds, key).map(|n| n.doubleValue());
            Some((value("Width")?, value("Height")?))
        })
        .filter(|(width, height)| *width > 1.0 && *height > 1.0)
        .collect()
}

fn away(folder: &Path) -> bool {
    window_of(folder).is_some_and(|w| w.workspace().is_away())
}

fn step(from: &Path) {
    if let Some(shown) = window_of(from) {
        workspaces::step(&shown, 1);
    }
}

pub(super) fn run() {
    if std::env::var_os("IDE_SELFTEST_DISPLAY").is_some() {
        return skip(
            SCENARIO,
            "a switch in real full screen keeps the window in its Space",
            "real full screen needs a Space and the active app, which the runner forbids; docs/development.md says how to run it by hand",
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
                move |_| second_tab(a, b),
            );
        },
    );
}

/// Gives the workspace that leaves the Space first a second tab, whose emptied window then has to leave the Space's
/// tab group, and selects the first tab again.
fn second_tab(a: PathBuf, b: PathBuf) {
    let (Some(controller), Some(first)) = (window_of(&b), window(&b)) else {
        return give_up(SCENARIO, "the second workspace has a window");
    };
    controller.open_file(&b.join("more.rs"));
    let probe = first.clone();
    wait_until(
        move || probe.tabbedWindows().is_some_and(|tabs| tabs.count() == 2),
        move |two| {
            check("the second workspace has two tabs", two, "");
            if let Some(group) = first.tabGroup() {
                group.setSelectedWindow(Some(&first));
            }
            first.makeKeyAndOrderFront(None);
            enter(a, b);
        },
    );
}

/// Whether `space` is its tab group's selected window and takes the keyboard, which an emptied window left in the
/// group would take from it.
fn takes_input(space: &NSWindow) -> bool {
    space
        .tabGroup()
        .and_then(|group| group.selectedWindow())
        .is_some_and(|selected| std::ptr::eq(&*selected, space))
        && space.isKeyWindow()
}

fn enter(a: PathBuf, b: PathBuf) {
    let (Some(space), before) = (window(&b), window(&b).map(|window| window.frame())) else {
        return give_up(SCENARIO, "the second workspace has a window");
    };
    space.toggleFullScreen(None);
    let probe = space.clone();
    wait_until(
        move || settled_full(&probe),
        move |entered| {
            check("the workspace that shows enters full screen", entered, "");
            if !entered {
                return give_up(SCENARIO, "the workspace that shows enters full screen");
            }
            let (content_a, content_b) = (content(&a), content(&b));
            step(&b);
            let (probe_a, probe_space, probe_content) = (a.clone(), space.clone(), content_a.clone());
            // Held for a while so that a picture of the screen shows the other workspace in the Space.
            stays(
                std::time::Duration::from_secs(2),
                move || shows_in(&probe_a, &probe_space, probe_content.as_deref()),
                move |held| {
                    check(
                        "a switch in full screen shows the other workspace's own views and toolbar in the window in the Space",
                        held && away(&b)
                            && separator_follows(&space)
                            && background_out_of_sight(&space)
                            && takes_input(&space),
                        format!(
                            "a in the Space {}, b away {}, separator follows {}, background out of sight {}, takes input {}",
                            shows_in(&a, &space, content_a.as_deref()),
                            away(&b),
                            separator_follows(&space),
                            background_out_of_sight(&space),
                            takes_input(&space)
                        ),
                    );
                    let sizes = sizes_on_screen();
                    check(
                        "a window emptied by the switch leaves no window of its own in front of the Space",
                        sizes.len() <= 2,
                        format!("windows on screen {sizes:?}, expected the toolbar's and the Space's"),
                    );
                    step(&a);
                    check(
                        "a switch back shows the first workspace's own views and toolbar there again",
                        shows_in(&b, &space, content_b.as_deref())
                            && away(&a)
                            && separator_follows(&space)
                            && background_out_of_sight(&space),
                        format!(
                            "b in the Space {}, a away {}, separator follows {}, background out of sight {}",
                            shows_in(&b, &space, content_b.as_deref()),
                            away(&a),
                            separator_follows(&space),
                            background_out_of_sight(&space)
                        ),
                    );
                    from_second_tab(a, b, space, before);
                },
            );
        },
    );
}

/// A switch from the second tab in front, whose window the workspace that comes has no tab for: the emptied window is
/// the selected one of the Space's tab group then, and leaving the group would give it a full-screen Space of its own.
fn from_second_tab(a: PathBuf, b: PathBuf, space: Retained<NSWindow>, before: Option<objc2_foundation::NSRect>) {
    // The switch back gave the workspace with more tabs a fresh window in the Space's tab group, which must join it.
    stays(
        std::time::Duration::from_millis(1500),
        || true,
        move |_| {
            let sizes = sizes_on_screen();
            check(
                "a switch to more tabs leaves no window of its own in front of the Space",
                sizes.len() <= 2,
                format!("windows on screen {sizes:?}"),
            );
            second_in_front(a, b, space, before);
        },
    );
}

fn second_in_front(a: PathBuf, b: PathBuf, space: Retained<NSWindow>, before: Option<objc2_foundation::NSRect>) {
    let second = space
        .tabbedWindows()
        .and_then(|tabbed| tabbed.iter().find(|member| !std::ptr::eq(&**member, &*space)));
    let Some(second) = second else {
        return give_up(SCENARIO, "the second workspace keeps its second tab in the Space");
    };
    if let Some(group) = space.tabGroup() {
        group.setSelectedWindow(Some(&second));
    }
    second.makeKeyAndOrderFront(None);
    let (probe_b, probe_second) = (b.clone(), second.clone());
    wait_until(
        move || window(&probe_b).is_some_and(|window| std::ptr::eq(&*window, &*probe_second)),
        move |front| {
            check("the second tab comes to the front in the Space", front, "");
            step(&b);
            let (probe_a, probe_space) = (a.clone(), space.clone());
            stays(
                std::time::Duration::from_secs(2),
                move || window(&probe_a).is_some_and(|window| std::ptr::eq(&*window, &*probe_space)),
                move |held| {
                    let sizes = sizes_on_screen();
                    check(
                        "a switch from the second tab leaves no window of its own in front of the Space",
                        held && sizes.len() <= 2,
                        format!("a in the Space {held}, windows on screen {sizes:?}"),
                    );
                    step(&a);
                    let probe_b = b.clone();
                    wait_until(
                        move || window_of(&probe_b).is_some_and(|w| shown(&w)),
                        move |_| {
                            if let Some(group) = space.tabGroup() {
                                group.setSelectedWindow(Some(&space));
                            }
                            let sizes = sizes_on_screen();
                            check(
                                "a switch back to the second tab leaves no window of its own in front of the Space",
                                sizes.len() <= 2,
                                format!("windows on screen {sizes:?}"),
                            );
                            space.makeKeyAndOrderFront(None);
                            let (probe_b, probe_space) = (b.clone(), space.clone());
                            wait_until(
                                move || window(&probe_b).is_some_and(|window| std::ptr::eq(&*window, &*probe_space)),
                                move |_| leave(a, b, space, before),
                            );
                        },
                    );
                },
            );
        },
    );
}

fn leave(a: PathBuf, b: PathBuf, space: Retained<NSWindow>, before: Option<objc2_foundation::NSRect>) {
    space.toggleFullScreen(None);
    let probe = space.clone();
    wait_until(
        move || !probe.styleMask().contains(NSWindowStyleMask::FullScreen) && probe.isOnActiveSpace(),
        move |left| {
            let frame = window(&b).map(|window| window.frame());
            check(
                "leaving full screen puts the window back where it stood",
                left && frame == before,
                format!("at {frame:?}, before {before:?}"),
            );
            step(&b);
            let probe = a.clone();
            wait_until(
                move || window_of(&probe).is_some_and(|w| shown(&w)),
                move |_| {
                    check(
                        "a switch after full screen shows the other workspace where the window stood",
                        window(&a).map(|window| window.frame()) == before && away(&b),
                        format!("a at {:?}, before {before:?}", window(&a).map(|window| window.frame())),
                    );
                    finish(SCENARIO);
                },
            );
        },
    );
}
