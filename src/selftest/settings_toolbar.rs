//! The `settings-toolbar` scenario: on every tab the settings window is wide enough for all tabs' items in its toolbar,
//! none of them in the overflow menu. `settings-toolbar-long` runs it in Greek, the language with the longest labels.

use std::time::Duration;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSTabViewController;

use super::helpers::{self, wait_until, wait_within};
use super::{check, finish, give_up, snapshot};

/// How long the window may take to resize to a tab it switched to.
const SETTLE: Duration = Duration::from_secs(5);

fn name() -> &'static str {
    if std::env::var("IDE_SELFTEST").is_ok_and(|scenario| scenario == "settings-toolbar-long") {
        "settings-toolbar-long"
    } else {
        "settings-toolbar"
    }
}

pub(crate) fn run() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    ide_ui_settings::show(crate::context::app().settings(), mtm);
    wait_until(|| tabs().is_some(), |_| step(0, Vec::new()));
}

/// Shows the tab at `index` and counts the toolbar items it shows; `crowded` names the tabs that hid some.
fn step(index: usize, crowded: Vec<String>) {
    let Some(tabs) = tabs() else {
        return give_up(name(), "the settings window opens");
    };
    let items = tabs.tabViewItems();
    if let Some(label) = items.iter().nth(index).map(|item| item.label().to_string()) {
        tabs.setSelectedTabViewItemIndex(isize::try_from(index).unwrap_or(0));
        return resized(move || counted(index, label, crowded));
    }
    check(
        "every settings tab shows all tabs' toolbar items, none in the overflow menu",
        crowded.is_empty() && items.count() >= 6,
        format!("{} tabs, crowded: {crowded:?}", items.count()),
    );
    finish(name());
}

/// Runs `then` once the settings window ended its animated resize, its frame unmoved between two looks, and drew.
fn resized(then: impl FnOnce() + 'static) {
    let last = std::cell::Cell::new(None);
    let still = move || {
        let frame = ide_ui_settings::selftest::window().map(|window| {
            let f = window.frame();
            [f.origin.x, f.origin.y, f.size.width, f.size.height]
        });
        frame.is_some() && last.replace(frame) == frame
    };
    wait_within(SETTLE, still, move |_| match ide_ui_settings::selftest::window() {
        Some(window) => helpers::wait_drawn(&window, then),
        None => then(),
    });
}

fn counted(index: usize, label: String, mut crowded: Vec<String>) {
    let Some(window) = ide_ui_settings::selftest::window() else {
        return give_up(name(), "the settings window opens");
    };
    let (shown, all) = window.toolbar().map_or((0, 0), |toolbar| {
        (
            toolbar.visibleItems().map_or(0, |visible| visible.count()),
            toolbar.items().count(),
        )
    });
    if shown != all || all == 0 {
        let width = window.contentView().map_or(0.0, |view| view.frame().size.width);
        crowded.push(format!("{label}: {shown} of {all} at {width:.0} pt"));
    }
    snapshot(&window, &format!("{}-{index}", name()));
    step(index + 1, crowded);
}

fn tabs() -> Option<Retained<NSTabViewController>> {
    ide_ui_settings::selftest::window()?
        .contentViewController()?
        .downcast::<NSTabViewController>()
        .ok()
}
