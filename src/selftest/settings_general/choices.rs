//! What the settings pages let the user pick beyond switches: the appearance, the terminal's font, cursor, history and
//! ⌥ keys, the shortcuts and the agents of new tabs.

use ide_core::settings::Settings;
use ide_terminal_config::{CursorStyle, OptionAsMeta, keys as terminal};
use ide_ui_settings::keys::{AGENTS_OFFERED, APPEARANCE, Appearance};
use ide_ui_settings::probe;
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::sel;
use objc2_app_kit::{
    NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSPopUpButton, NSStepper, NSSwitch, NSView, NSWindow,
};
use objc2_foundation::NSPoint;

use super::{NAME, act, control_for, controls, set_on, tab_view};
use crate::selftest::helpers::{wait_drawn, wait_until};
use crate::selftest::{check, give_up, snapshot};
use crate::util::ns;

/// Picks the item at `index` of the menu in `view` that sends `action`, as a user does.
fn pick(view: &NSView, action: Sel, index: isize) -> bool {
    let popup = control_for(view, action).and_then(|control| control.downcast::<NSPopUpButton>().ok());
    popup.is_some_and(|popup| {
        popup.selectItemAtIndex(index);
        act(&popup);
        popup.indexOfSelectedItem() == index
    })
}

/// The menu of the appearance stores what it shows, and the app takes it at once.
pub(super) fn appearance() {
    let Some(view) = tab_view(probe::LOOK_TAB) else {
        return give_up(NAME, "the settings window has its page of the look");
    };
    let picked = pick(&view, sel!(ideLookChanged:), 2);
    let stored = Settings::load_user().get(&APPEARANCE);
    let app = NSApplication::sharedApplication(objc2::MainThreadOnly::mtm(&*view));
    wait_until(
        move || {
            app.appearance()
                .is_some_and(|own| own.name().to_string().contains("Dark"))
        },
        move |dark| {
            check(
                "the appearance picked is stored and the app's windows take it",
                picked && stored == Appearance::Dark && dark,
                format!("{stored:?}, dark {dark}"),
            );
            pick(&view, sel!(ideLookChanged:), 0);
        },
    );
}

/// The Terminal tab's menus and its stepper store what they show, and the terminals' settings follow.
pub(super) fn terminal() {
    let Some(view) = tab_view(probe::TERMINAL_TAB) else {
        return give_up(NAME, "the settings window has its Terminal tab");
    };
    let picked = [
        (sel!(ideTerminalFontChanged:), 0),
        (sel!(ideTerminalCursorChanged:), 1),
        (sel!(ideTerminalHistoryChanged:), 3),
        (sel!(ideTerminalMetaChanged:), 1),
    ]
    .map(|(action, index)| pick(&view, action, index));
    let height = control_for(&view, sel!(ideTerminalLineHeightChanged:)).and_then(|c| c.downcast::<NSStepper>().ok());
    if let Some(stepper) = &height {
        stepper.setDoubleValue(1.300_000_01);
        act(stepper);
    }
    let settings = Settings::load_user();
    let family = control_for(&view, sel!(ideTerminalFontChanged:))
        .and_then(|control| control.downcast::<NSPopUpButton>().ok())
        .and_then(|popup| popup.titleOfSelectedItem())
        .map(|title| title.to_string());
    let stored = (
        settings.get(&terminal::TERMINAL_CURSOR),
        settings.get(&terminal::TERMINAL_SCROLLBACK),
        settings.get(&terminal::OPTION_AS_META).0,
        settings.get(&terminal::TERMINAL_LINE_HEIGHT),
    );
    let wanted = (CursorStyle::Bar, 50_000, OptionAsMeta::Left, 1.3);
    let font = settings.get(&terminal::TERMINAL_FONT);
    check(
        "the Terminal tab's menus and its line height store what they show",
        picked.iter().all(|ok| *ok) && stored == wanted && family.as_deref() == Some(font.as_str()),
        format!("{picked:?}, {stored:?}, {family:?} stored as {font}"),
    );
    wait_until(
        move || {
            let config = crate::window::app().terminals().config();
            config.cursor.style == CursorStyle::Bar
                && config.font.family == font
                && config.terminal.scrollback == 50_000
        },
        |followed| {
            check(
                "the terminals take up the font, the cursor and the history",
                followed,
                "",
            )
        },
    );
}

/// Takes a picture of the pages the user picks things on, then has the Shortcuts tab take shortcuts.
pub(super) fn pictures(then: fn()) {
    let pages = [
        (0, "settings-general-page"),
        (probe::EDITOR_TAB, "settings-editor"),
        (probe::TERMINAL_TAB, "settings-terminal"),
        (probe::SHORTCUTS_TAB, "settings-shortcuts"),
    ];
    picture(pages.to_vec(), Box::new(move || record(then)));
}

fn picture(mut pages: Vec<(isize, &'static str)>, then: Box<dyn FnOnce()>) {
    let Some(window) = probe::window() else {
        return give_up(NAME, "the settings window is open");
    };
    if pages.is_empty() {
        return then();
    }
    let (page, name) = pages.remove(0);
    probe::select_page(page);
    wait_drawn(&window.clone(), move || {
        snapshot(&window, name);
        picture(pages, then);
    });
}

fn press(command: &str, which: &str) -> bool {
    let button = probe::shortcut_button(command, which);
    button.is_some_and(|button| {
        act(&button);
        true
    })
}

/// Posts a key press to the app's queue, where the page's monitor sees it as it does the keyboard's.
fn key(window: &NSWindow, characters: &str, code: u16, flags: NSEventModifierFlags) {
    let app = NSApplication::sharedApplication(objc2::MainThreadOnly::mtm(window));
    let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::KeyDown,
        NSPoint::new(0.0, 0.0),
        flags,
        0.0,
        window.windowNumber(),
        None,
        &ns(characters),
        &ns(characters),
        false,
        code,
    );
    if let Some(event) = event {
        app.postEvent_atStart(&event, false);
    }
}

fn key_of(command: &str) -> Option<String> {
    crate::window::app().keymap().borrow().key(command).map(str::to_string)
}

/// ⌃⌘F5 for a command without a shortcut, then the same for another, which takes it, then the defaults back.
fn record(then: fn()) {
    let Some(window) = probe::window() else {
        return give_up(NAME, "the settings window is open");
    };
    let flags = NSEventModifierFlags::Command | NSEventModifierFlags::Control;
    let asked = press("order.new", "");
    let waits = probe::shortcut_row("order.new").map(|(title, ..)| title);
    key(&window, "\u{f708}", 0x60, flags);
    wait_until(
        || key_of("order.new").as_deref() == Some("ctrl+cmd+f5"),
        move |stored| {
            let row = probe::shortcut_row("order.new");
            check(
                "a click on a shortcut waits for the next one pressed, which the menus and the page take up",
                asked
                    && waits.as_deref() == Some(splat_i18n::t("Kürzel drücken …"))
                    && stored
                    && row
                        .as_ref()
                        .is_some_and(|(title, changed, _)| title == "⌃⌘F5" && *changed),
                format!("{waits:?}, {row:?}"),
            );
            press("order.open", "");
            key(&window, "\u{f708}", 0x60, flags);
            wait_until(
                || key_of("order.open").as_deref() == Some("ctrl+cmd+f5"),
                move |moved| {
                    let row = probe::shortcut_row("order.open");
                    check(
                        "a shortcut another command had moves, and the page says so",
                        moved && key_of("order.new").is_none() && row.as_ref().is_some_and(|(.., note)| note.is_some()),
                        format!("{row:?}"),
                    );
                    if let Some(button) = probe::shortcut_button("order.open", "") {
                        button.scrollRectToVisible(button.bounds());
                    }
                    snapshot(&window, "settings-shortcut-moved");
                    refused(window, then);
                },
            );
        },
    );
}

/// ⌘Q stays the menu bar's, and the default comes back.
fn refused(window: Retained<NSWindow>, then: fn()) {
    press("order.open", "");
    key(&window, "q", 0x0c, NSEventModifierFlags::Command);
    let waiting = || {
        let row = probe::shortcut_row("order.open");
        row.is_some_and(|(title, _, note)| title == "⌃⌘F5" && note.is_some())
    };
    wait_until(waiting, move |kept| {
        let kept = kept && key_of("order.open").as_deref() == Some("ctrl+cmd+f5");
        press("order.open", "reset");
        press("tab.new", "clear");
        let cleared = key_of("tab.new").is_none();
        press("tab.new", "reset");
        check(
            "a fixed shortcut of the menu bar is refused; clearing and the default work",
            kept && cleared && key_of("order.open").is_none() && key_of("tab.new").as_deref() == Some("cmd+t"),
            format!("kept {kept}, cleared {cleared}"),
        );
        then();
    });
}

/// The first agent's switch on the Agents tab takes it out of the menu of new tabs and brings it back.
pub(super) fn offers() {
    let Some(view) = probe::selected_page().and_then(tab_view) else {
        return crate::selftest::helpers::gone();
    };
    let mut found = Vec::new();
    controls(&view, &mut found);
    let switch = found
        .into_iter()
        .find(|control| control.action() == Some(sel!(ideAgentsOfferToggled:)))
        .and_then(|control| control.downcast::<NSSwitch>().ok());
    let Some(switch) = switch else {
        return check("the Agents tab has a switch per agent", false, "");
    };
    let first = probe::offered_agents().first().cloned();
    set_on(&switch, false);
    act(&switch);
    let off = Settings::load_user().get(&AGENTS_OFFERED);
    set_on(&switch, true);
    act(&switch);
    let on = Settings::load_user().get(&AGENTS_OFFERED);
    let id = ide_ui_agent::Agent::Claude.id();
    check(
        "an agent's switch stores that new tabs leave it out, and nothing once they offer it again",
        first == Some((id.to_string(), true)) && off.get(id) == Some(&false) && on.is_empty(),
        format!("{first:?}, {off:?}, {on:?}"),
    );
    if let Some(window) = probe::window() {
        snapshot(&window, "settings-agents");
    }
}
