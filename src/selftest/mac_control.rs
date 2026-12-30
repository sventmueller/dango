//! The `mac-control` scenario (docs/phase-45.md, E655–E662): the settings' page switches the use of other apps on,
//! says which rights are missing and where to give them, takes back what was allowed for good and shows the last
//! steps, and the window over every app stops the agent. The Mac is artificial and nothing opens outside the app.

use std::cell::Cell;
use std::rc::Rc;

use ide_mac_control_app::desk::Working;
use ide_mac_control_app::panel::Panel;
use ide_ui_mac_control::probe as page;
use ide_ui_settings::probe::{MAC_CONTROL_TAB, page_view, select_page};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSSwitch, NSView};
use splat_i18n::t;

use super::connectors::{find, pictures, press, texts_of};
use super::helpers::{self, wait_until};
use super::settings_general::act;
use super::{check, finish, snapshot};
use crate::window::app;

const SCENARIO: &str = "mac-control";

pub(crate) fn run() {
    helpers::open_project(SCENARIO, "mac-control-project", &[("notes.txt", "Notes\n")], |_| {
        let Some(mtm) = MainThreadMarker::new() else { return };
        ide_ui_settings::show_mac_control(app().settings(), mtm);
        select_page(MAC_CONTROL_TAB);
        wait_until(
            || is_on() == Some(false),
            |off| {
                check(
                    "no agent uses other apps before the user switches it on",
                    off && !says(t("Erlaubnisse von macOS")),
                    said(),
                );
                pictures("mac-control-off");
                turn(true);
                wait_until(|| says(t("Bedienungshilfen")), switched_on);
            },
        );
    });
}

fn shown() -> Option<Retained<NSView>> {
    page_view(MAC_CONTROL_TAB)
}

fn said() -> String {
    format!("{:?}", texts_of(shown()))
}

fn says(words: &str) -> bool {
    texts_of(shown()).iter().any(|text| text.contains(words))
}

fn switch() -> Option<Retained<NSSwitch>> {
    find(shown(), sel!(ideControlUse:), "")?.downcast::<NSSwitch>().ok()
}

fn is_on() -> Option<bool> {
    switch()
        .filter(|switch| switch.isEnabled())
        .map(|switch| switch.state() != 0)
}

fn turn(on: bool) {
    if let Some(switch) = switch() {
        switch.setState(isize::from(on));
        act(&switch);
    }
}

fn is_there(action: Sel, of: &str) -> bool {
    find(shown(), action, of).is_some()
}

fn switched_on(read: bool) {
    let missing = is_there(sel!(ideControlRight:), t("Bedienungshilfen"))
        && is_there(sel!(ideControlRight:), t("Bildschirm- & Systemaudioaufnahme"));
    check(
        "both rights are missing and each has its button",
        read && missing && is_on() == Some(true),
        said(),
    );
    pictures("mac-control-rights");
    press(shown(), sel!(ideControlRight:), t("Bedienungshilfen"));
    wait_until(
        || !is_there(sel!(ideControlRight:), t("Bedienungshilfen")),
        |given| {
            let opened = crate::probe::opened_for_control(&app());
            check(
                "the button opens that page of System Settings, and the page shows the right once it is given",
                given
                    && says(t("Erlaubt"))
                    && opened
                        .last()
                        .is_some_and(|address| address.ends_with("?Privacy_Accessibility")),
                format!("{opened:?} {}", said()),
            );
            press(shown(), sel!(ideControlRight:), t("Bildschirm- & Systemaudioaufnahme"));
            wait_until(|| !is_there(sel!(ideControlRight:), ""), allowed);
        },
    );
}

fn allowed(given: bool) {
    let steps = says(t("Geklickt")) && says(t("Angesehen"));
    check(
        "the page shows what the user allowed for good and the last steps",
        given && steps && is_there(sel!(ideControlForget:), ""),
        said(),
    );
    pictures("mac-control");
    press(shown(), sel!(ideControlForget:), "");
    wait_until(
        || says(t("Noch keine App dauerhaft erlaubt.")),
        |gone| {
            check("the button takes it back", gone, said());
            turn(false);
            wait_until(
                || is_on() == Some(false) && !says(t("Letzte Schritte")),
                |off| {
                    let told = shown().and_then(|view| page::control(&view));
                    check(
                        "switching it off leaves nothing to the agents",
                        off && told.is_none_or(|control| !control.on),
                        said(),
                    );
                    stop();
                },
            );
        },
    );
}

/// The window that says which agent uses which app.
fn stop() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let stopped = Rc::new(Cell::new(false));
    let tells = stopped.clone();
    let panel = Panel::new(mtm, move || tells.set(true));
    panel.show(&Working {
        agent: "Claude".into(),
        app: "Notizen".into(),
    });
    let window = panel.window();
    snapshot(window, "mac-control-panel");
    // SAFETY: The appearance's name is a constant AppKit defines for the life of the process.
    let dark = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua });
    window.setAppearance(dark.as_deref());
    snapshot(window, "mac-control-panel-dark");
    check("the window takes no keyboard", !window.isKeyWindow(), "");
    press(window.contentView(), sel!(ideControlStop:), "");
    check(
        "its button stops the agent and the window goes",
        stopped.get() && !window.isVisible(),
        "",
    );
    finish(SCENARIO);
}
