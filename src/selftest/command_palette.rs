//! The `command-palette` scenario (E229): ⇧⌘P opens the palette over a folder's window through its menu item; it lists
//! the menu bar's commands that work there, not the palette itself nor a greyed-out one; typing finds "Neues Terminal"
//! first, and Return runs it as the menu does, which opens a terminal tab.

use std::time::Duration;

use ide_ui_terminal::palette;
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

pub(crate) fn run() {
    open_project(NAME, "palette-project", &[("notes.md", "# Notes\n")], listed);
}

fn listed(controller: Retained<WindowController>) {
    let Some(window) = controller.window() else {
        return give_up(NAME, "the folder's window shows");
    };
    let went = press(
        &window,
        "p",
        P,
        NSEventModifierFlags::Command | NSEventModifierFlags::Shift,
    );
    let by_menu = matches!(&went, Went::Menu(title) if title == t("Befehlspalette …"));
    let opened = palette::is_open();
    let all = palette::drive("", false);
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
    let before = controller.tab_count();
    let found = palette::drive(t("Neues Terminal"), true);
    check(
        "typing finds the command by its title first",
        found.first().map(String::as_str) == Some(t("Neues Terminal")),
        format!("{:?}", &found[..found.len().min(5)]),
    );
    let probe = controller.clone();
    wait_within(
        Duration::from_secs(10),
        move || !palette::is_open() && probe.tab_count() > before && front_is_terminal(&probe),
        move |ran| {
            check(
                "Return runs the command as its menu item does: a terminal tab opens and the palette closes",
                ran,
                format!(
                    "open {}, tabs {before} → {}, terminal in front {}",
                    palette::is_open(),
                    controller.tab_count(),
                    front_is_terminal(&controller)
                ),
            );
            finish(NAME);
        },
    );
}

fn front_is_terminal(controller: &WindowController) -> bool {
    controller
        .selected_tab()
        .is_some_and(|tab| crate::terminal::of_document(controller, tab).is_some())
}
