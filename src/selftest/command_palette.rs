//! The `command-palette` scenario (E229): ⇧⌘P opens the palette over a folder's window through its menu item, in front
//! of the sidebar, the content and the inspector; it lists the menu bar's commands that work there, not the palette
//! itself nor a greyed-out one; typing finds "Neues Terminal" first, and Return runs it as the menu does, which opens a
//! terminal tab. Over that terminal, while its find bar has the keyboard and after it closed, the palette shows in
//! front too and stays, and one left open there moves to the tab brought forward instead of closing.

use std::time::Duration;

use ide_ui_terminal::palette;
use ide_ui_terminal::probe::state;
use objc2::rc::Retained;
use objc2_app_kit::NSEventModifierFlags;
use splat_i18n::t;

use super::a11y::keys::{Went, press};
use super::helpers::{open_project, wait_within};
use super::{check, finish, give_up};
use crate::window::WindowController;

const NAME: &str = "command-palette";
/// The key code of P.
const P: u16 = 35;
const SHORTCUT: NSEventModifierFlags = NSEventModifierFlags::Command.union(NSEventModifierFlags::Shift);
/// How long a palette that opened must stay open, which focus moving back after it opened would cut short.
const SETTLE: Duration = Duration::from_millis(500);

pub(crate) fn run() {
    open_project(NAME, "palette-project", &[("notes.md", "# Notes\n")], listed);
}

fn listed(controller: Retained<WindowController>) {
    let Some(window) = controller.window() else {
        return give_up(NAME, "the folder's window shows");
    };
    let went = press(&window, "p", P, SHORTCUT);
    let by_menu = matches!(&went, Went::Menu(title) if title == t("Befehlspalette …"));
    let opened = palette::is_open(&state());
    check(
        "the palette shows in front of the window's panes",
        ide_ui_terminal::probe::palette::in_front(),
        format!("open {opened}"),
    );
    let all = ide_ui_terminal::probe::palette::drive("", false);
    let has = |title: &str| all.iter().any(|entry| entry == title);
    check(
        "⇧⌘P opens the palette through its menu item, with the commands that work in the window and neither itself \
         nor one greyed out",
        by_menu
            && opened
            && has(t("Neues Terminal"))
            && has(t("Schnell öffnen …"))
            && !has(t("Befehlspalette …"))
            && !has(t("Nächsten Tab zeigen"))
            && all.iter().all(|entry| !entry.is_empty()),
        format!("{went}, open {opened}, {} entries: {all:?}", all.len()),
    );
    let before = crate::probe::tab_count(&controller);
    let found = ide_ui_terminal::probe::palette::drive(t("Neues Terminal"), true);
    check(
        "typing finds the command by its title first",
        found.first().map(String::as_str) == Some(t("Neues Terminal")),
        format!("{:?}", &found[..found.len().min(5)]),
    );
    let probe = controller.clone();
    wait_within(
        Duration::from_secs(10),
        move || !palette::is_open(&state()) && crate::probe::tab_count(&probe) > before && front_is_terminal(&probe),
        move |ran| {
            check(
                "Return runs the command as its menu item does: a terminal tab opens and the palette closes",
                ran,
                format!(
                    "open {}, tabs {before} → {}, terminal in front {}",
                    palette::is_open(&state()),
                    crate::probe::tab_count(&controller),
                    front_is_terminal(&controller)
                ),
            );
            over_terminal(controller);
        },
    );
}

/// ⇧⌘P over the terminal tab while its find bar has the keyboard and after it closed, then in the first tab with the
/// palette left open; each checked a moment later, as focus moving back would close the palette after it opened.
fn over_terminal(controller: Retained<WindowController>) {
    let terminal = controller
        .tabs()
        .selected()
        .and_then(|tab| crate::terminal::of_document(&controller, tab));
    let Some((terminal, window)) = terminal.and_then(|view| view.window().map(|window| (view, window))) else {
        return give_up(NAME, "the terminal tab is in front");
    };
    terminal.search_for("palette");
    press(&window, "p", P, SHORTCUT);
    settled(
        "the palette shows in front of a terminal whose find bar has the keyboard, and stays",
        move || {
            palette::close(&state());
            terminal.end_find();
            press(&window, "p", P, SHORTCUT);
            settled(
                "the palette shows in front of a terminal whose find bar was open, and stays",
                move || in_first_tab(&controller),
            );
        },
    );
}

/// ⇧⌘P in the first tab while the palette is open in the terminal's.
fn in_first_tab(controller: &WindowController) {
    let Some(first) = controller.tabs().ids().first().copied() else {
        return give_up(NAME, "the first tab is open");
    };
    controller.tabs().select(first);
    let Some(window) = controller.window() else {
        return give_up(NAME, "the first tab's window shows");
    };
    press(&window, "p", P, SHORTCUT);
    settled(
        "⇧⌘P in another tab while the palette is open in the terminal's brings it there instead of closing it",
        || {
            palette::close(&state());
            finish(NAME);
        },
    );
}

/// Checks a moment after ⇧⌘P that the palette is open and in front, then runs `next`.
fn settled(what: &'static str, next: impl FnOnce() + 'static) {
    wait_within(
        SETTLE,
        || false,
        move |_| {
            let (open, front) = (palette::is_open(&state()), ide_ui_terminal::probe::palette::in_front());
            check(
                what,
                open && front,
                format!(
                    "open {open}, in front {front}, {}",
                    ide_ui_terminal::probe::palette::whereabouts()
                ),
            );
            next();
        },
    );
}

fn front_is_terminal(controller: &WindowController) -> bool {
    controller
        .tabs()
        .selected()
        .is_some_and(|tab| crate::terminal::of_document(controller, tab).is_some())
}
