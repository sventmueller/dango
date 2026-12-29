//! The `mac-sources` scenario (docs/phase-44.md, E640–E642, R259): the settings' page sets the reading program up, says
//! which rights are missing and where to give them, shows what of the chats is released, which only the program's own
//! window changes, and opens a reply as a draft. The sources are artificial and nothing opens outside the app.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;

use ide_mac_sources::choice::Reach;
use ide_mac_sources::stand_in;
use ide_mac_sources::wire::MessageApp;
use ide_mac_sources_app::window::{Chooser, Part};
use ide_ui_mac_sources::probe as page;
use ide_ui_settings::probe::{MAC_SOURCES_TAB, page_view, select_page};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSAppearance, NSAppearanceCustomization,
    NSAppearanceNameDarkAqua, NSButton, NSPopUpButton, NSSwitch, NSView,
};
use splat_i18n::t;

use super::connectors::{find, pictures, press, sheet, texts_of};
use super::helpers::{self, answer_alert_saying, no_alert, wait_until};
use super::settings_general::act;
use super::{check, drawn_snapshot, finish, give_up, snapshot};
use crate::window::app;

const SCENARIO: &str = "mac-sources";
/// Chats of the artificial WhatsApp.
const RELEASED: &str = "Bernd Krause";
const KEPT_OUT: &str = "Therapie Dr. Lang";

/// The program's window over the same artificial files that the self-test's server reads.
type Window = Retained<Chooser>;

pub(crate) fn run() {
    helpers::open_project(SCENARIO, "mac-sources-project", &[("notes.txt", "Notes\n")], |_| {
        let Some(mtm) = MainThreadMarker::new() else { return };
        ide_ui_settings::show_mac_sources(app().settings(), mtm);
        select_page(MAC_SOURCES_TAB);
        wait_until(
            || is_on(sel!(ideSourcesUse:)) == Some(false),
            |off| {
                check(
                    "nothing is read before the user sets it up",
                    off && !says(t("Nachrichten")),
                    said(),
                );
                pictures("mac-sources-off");
                turn(sel!(ideSourcesUse:), true);
                wait_until(|| says(t("Kein Chat freigegeben")), set_up);
            },
        );
    });
}

fn shown() -> Option<Retained<NSView>> {
    page_view(MAC_SOURCES_TAB)
}

fn said() -> String {
    format!("{:?}", texts_of(shown()))
}

fn says(words: &str) -> bool {
    texts_of(shown()).iter().any(|text| text.contains(words))
}

fn is_on(action: objc2::runtime::Sel) -> Option<bool> {
    let switch = find(shown(), action, "")?.downcast::<NSSwitch>().ok()?;
    Some(switch.state() != 0)
}

fn turn(action: objc2::runtime::Sel, on: bool) {
    let switch = find(shown(), action, "").and_then(|control| control.downcast::<NSSwitch>().ok());
    if let Some(switch) = switch {
        switch.setState(isize::from(on));
        act(&switch);
    }
}

fn set_up(read: bool) {
    let warns = says("die nicht zugestimmt haben");
    check(
        "every source says how it stands, and the page says whom messages go to before one is released",
        read && warns && says(t("Erlaubt")) && says(t("Noch nicht erlaubt")),
        said(),
    );
    check(
        "the hub's automations read nothing by themselves",
        is_on(sel!(ideSourcesDates:)) == Some(false) && is_on(sel!(ideSourcesMessages:)) == Some(false),
        "",
    );
    pictures("mac-sources");
    press(shown(), sel!(ideSourcesStep:), t("Erinnerungen"));
    wait_until(
        || says(t("In den Systemeinstellungen nicht erlaubt")),
        |denied| {
            check("a right the user denied says where to give it", denied, said());
            pictures("mac-sources-denied");
            press(shown(), sel!(ideSourcesStep:), t("Erinnerungen"));
            let opened = crate::probe::opened_outside(&app());
            check(
                "the button opens that page of System Settings",
                opened
                    .last()
                    .is_some_and(|address| address.ends_with("?Privacy_Reminders")),
                format!("{opened:?}"),
            );
            choose();
        },
    );
}

fn artificial() -> PathBuf {
    ide_core::paths::data_dir().join("mac-sources")
}

fn choose() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let desk = match stand_in::desk(&artificial(), Box::new(|| {})) {
        Ok(desk) => Arc::new(desk),
        Err(error) => return super::give_up_saying(SCENARIO, "the chats are made up", error.to_string()),
    };
    let chooser = Chooser::new(mtm, Arc::clone(&desk));
    chooser.show();
    chooser.turn_to(Part::Chats(MessageApp::WhatsApp));
    let probe = chooser.clone();
    wait_until(
        move || tick(&probe, RELEASED).is_some(),
        move |listed| {
            let greyed = tick(&chooser, RELEASED).is_some_and(|tick| !tick.isEnabled());
            check(
                "the window lists the chats, none of them released",
                listed && greyed,
                "",
            );
            window_pictures(&chooser, "mac-sources-chats");
            extend(&chooser, 2);
            let probe = chooser.clone();
            let refused = answer_alert_saying(t("Alle Chats freigeben?").to_owned(), NSAlertSecondButtonReturn);
            wait_until(
                move || refused.get() && no_alert() && extent(&probe) == Some(0),
                move |kept| {
                    let nothing = desk.choice().is_ok_and(|choice| choice.whatsapp == Reach::Nothing);
                    check(
                        "releasing every chat asks first, and Cancel releases none",
                        kept && nothing,
                        "",
                    );
                    release(chooser, desk);
                },
            );
        },
    );
}

fn content(chooser: &Window) -> Option<Retained<NSView>> {
    chooser.window().contentView()
}

fn menu(chooser: &Window) -> Option<Retained<NSPopUpButton>> {
    find(content(chooser), sel!(ideSourcesExtent:), "")?.downcast().ok()
}

fn extent(chooser: &Window) -> Option<isize> {
    menu(chooser).map(|menu| menu.indexOfSelectedItem())
}

fn extend(chooser: &Window, place: isize) {
    if let Some(menu) = menu(chooser) {
        menu.selectItemAtIndex(place);
        act(&menu);
    }
}

/// The tick before the chat `name`.
fn tick(chooser: &Window, name: &str) -> Option<Retained<NSButton>> {
    let mut found = Vec::new();
    super::settings_general::controls(&*content(chooser)?, &mut found);
    let mut ticks = found
        .into_iter()
        .filter_map(|control| control.downcast::<NSButton>().ok());
    ticks.find(|tick| tick.title().to_string() == name)
}

fn click(chooser: &Window, name: &str) {
    if let Some(tick) = tick(chooser, name) {
        tick.setState(1 - tick.state());
        act(&tick);
    }
}

fn window_pictures(chooser: &Window, name: &str) {
    let window = chooser.window();
    snapshot(window, name);
    // SAFETY: The appearance's name is a constant AppKit defines for the life of the process.
    let dark = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua });
    window.setAppearance(dark.as_deref());
    snapshot(window, &format!("{name}-dark"));
    window.setAppearance(None);
}

fn release(chooser: Window, desk: Arc<ide_mac_sources::desk::Desk>) {
    extend(&chooser, 1);
    let probe = chooser.clone();
    // The list draws its cells anew only with the next layout; until then the greyed ones answer.
    wait_until(
        move || tick(&probe, RELEASED).is_some_and(|tick| tick.isEnabled()),
        move |_| release_one(chooser, desk),
    );
}

fn release_one(chooser: Window, desk: Arc<ide_mac_sources::desk::Desk>) {
    click(&chooser, RELEASED);
    let probe = chooser.clone();
    let state = move |name| tick(&probe, name).map(|tick| tick.state());
    wait_until(
        move || state(RELEASED) == Some(1) && state(KEPT_OUT) == Some(0),
        move |shown| {
            let only = desk
                .choice()
                .is_ok_and(|choice| matches!(choice.whatsapp, Reach::Only { chats } if chats.len() == 1));
            check("a tick releases that chat and no other", only && shown, "");
            release_all(chooser);
        },
    );
}

fn release_all(chooser: Window) {
    window_pictures(&chooser, "mac-sources-chats-one");
    extend(&chooser, 2);
    let probe = chooser.clone();
    let agreed = answer_alert_saying(t("Alle Chats freigeben?").to_owned(), NSAlertFirstButtonReturn);
    wait_until(
        move || agreed.get() && no_alert() && extent(&probe) == Some(2),
        move |all| {
            click(&chooser, KEPT_OUT);
            check("every chat is released once the user agreed", all, "");
            window_pictures(&chooser, "mac-sources-chats-all");
            chooser.turn_to(Part::Log);
            snapshot(chooser.window(), "mac-sources-log");
            chooser.window().orderOut(None);
            press(shown(), sel!(ideSourcesChoose:), "");
            wait_until(|| says(t("Alle Chats außer einem freigegeben")), automations);
        },
    );
}

fn automations(follows: bool) {
    check(
        "the page says how many chats are released, and names none",
        follows && !says(KEPT_OUT),
        said(),
    );
    turn(sel!(ideSourcesDates:), true);
    let reach = || Some(page::sources(&*shown()?)?.automations);
    wait_until(
        move || reach().is_some_and(|reach| reach.calendar),
        move |on| {
            let alone = reach().is_some_and(|reach| !reach.messages);
            check(
                "the calendar for the automations is no leave for the messages",
                on && alone,
                "",
            );
            pictures("mac-sources-released");
            draft();
        },
    );
}

fn draft() {
    press(shown(), sel!(ideSourcesDraft:), RELEASED);
    let Some(shown_sheet) = sheet() else {
        return give_up(SCENARIO, "a draft shows in a sheet");
    };
    let texts = texts_of(shown_sheet.contentView());
    check(
        "the sheet says that a model wrote it",
        texts.iter().any(|text| text == t("Von KI geschrieben")),
        format!("{texts:?}"),
    );
    drawn_snapshot(&shown_sheet, "mac-sources-draft");
    page::write_draft(&shown_sheet, "Gern & bis dann");
    press(shown_sheet.contentView(), sel!(ideDraftOpen:), "");
    let opened = crate::probe::opened_outside(&app());
    check(
        "it opens in WhatsApp as the user left it",
        opened.last().map(String::as_str) == Some("whatsapp://send?phone=491719876543&text=Gern%20%26%20bis%20dann"),
        format!("{opened:?}"),
    );
    wait_until(
        || sheet().is_none() && !says(t("Entwürfe")),
        |gone| {
            check("an opened draft leaves the page", gone, said());
            lock_out();
        },
    );
}

/// The files as macOS leaves them to a program without full disk access.
fn lock_out() {
    let file = artificial().join("ChatStorage.sqlite");
    if let Err(error) = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)) {
        return super::give_up_saying(SCENARIO, "the artificial chats are locked", error.to_string());
    }
    press(shown(), sel!(ideSourcesChoose:), "");
    wait_until(
        || says(t("Festplattenvollzugriff fehlt")),
        |missing| {
            check(
                "without full disk access the page says so, and the calendar stays readable",
                missing && says(t("Erlaubt")),
                said(),
            );
            pictures("mac-sources-no-disk");
            press(shown(), sel!(ideSourcesDisk:), "");
            let opened = crate::probe::opened_outside(&app());
            check(
                "the button opens the page of full disk access",
                opened
                    .last()
                    .is_some_and(|address| address.ends_with("?Privacy_AllFiles")),
                format!("{opened:?}"),
            );
            finish(SCENARIO);
        },
    );
}
