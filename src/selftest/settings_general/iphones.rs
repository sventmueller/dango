//! The question about an iPhone nobody on this Mac knows yet, and the one the user refused in the list of the
//! settings' Server page.

use objc2::rc::Retained;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{NSButton, NSControl, NSView, NSWindow};
use splat_i18n::{t, tf};

use super::{NAME, act, control_for, controls, tab_view, texts_in};
use crate::companion::grant;
use crate::selftest::helpers::wait_until;
use crate::selftest::{check, drawn_snapshot, finish, give_up, snapshot};

const SERVER_PAGE: isize = ide_ui_settings::probe::SERVER_TAB;
const IPHONE: &str = "iPhone von Kim";
const CODE: &str = "3F2A 91C0 0000 0000";

/// Asks about an iPhone on the settings window and refuses it.
pub(super) fn asks() {
    let Some(window) = ide_ui_settings::probe::window() else {
        return give_up(NAME, "the settings window is open");
    };
    ide_ui_settings::probe::select_page(SERVER_PAGE);
    crate::probe::ask_about_iphone(&crate::window::app(), window.mtm(), &window, IPHONE);
    let shown = window.clone();
    wait_until(
        move || button(&shown, t("Erlauben")).is_some_and(|allow| allow.isEnabled()),
        move |ready| asked(&window, ready),
    );
}

fn asked(window: &NSWindow, ready: bool) {
    let Some(sheet) = window.attachedSheet() else {
        return give_up(NAME, "the question about a new iPhone shows as a sheet");
    };
    let mut labels = Vec::new();
    if let Some(content) = sheet.contentView() {
        texts_in(&content, &mut labels);
    }
    let question = tf("Darf sich „{}“ mit deinen Servern verbinden?", &[IPHONE]);
    check(
        "the question about a new iPhone names it and shows its code",
        ready && labels.contains(&question) && labels.iter().any(|label| label.contains(CODE)),
        format!("{labels:?}"),
    );
    drawn_snapshot(&sheet, "iphone-question");
    let refuse = button(window, t("Nicht erlauben"));
    // An alert begun while the app is not active clears its button's key and keeps the default in the sheet.
    let default = sheet.defaultButtonCell().map(|cell| cell.title().to_string());
    check(
        "Return refuses a new iPhone",
        default.as_deref() == Some(t("Nicht erlauben")),
        format!("{default:?}"),
    );
    if let Some(refuse) = refuse {
        act(&refuse);
    }
    wait_until(listed, refused);
}

fn refused(shown: bool) {
    let mut labels = Vec::new();
    if let Some(view) = tab_view(SERVER_PAGE) {
        texts_in(&view, &mut labels);
    }
    check(
        "a refused iPhone is listed on the Server page with its code",
        shown && labels.iter().any(|label| label == IPHONE),
        format!("{labels:?}"),
    );
    let allow = tab_view(SERVER_PAGE).and_then(|view| control_for(&view, sel!(ideServerAllowDevice:)));
    if let Some(allow) = &allow {
        allow.scrollRectToVisible(allow.bounds());
    }
    if let Some(window) = ide_ui_settings::probe::window() {
        snapshot(&window, "settings-server-iphone-refused");
    }
    if let Some(allow) = allow {
        act(&allow);
    }
    wait_until(
        || !listed(),
        |gone| {
            check(
                "allowing the refused iPhone takes it off the list of refused ones",
                gone && grant::refused().is_empty(),
                format!("{:?}", grant::refused()),
            );
            finish(NAME);
        },
    );
}

/// Whether the Server page lists the refused iPhone, which it does once the server told its devices.
fn listed() -> bool {
    let mut labels = Vec::new();
    if let Some(view) = tab_view(SERVER_PAGE) {
        texts_in(&view, &mut labels);
    }
    labels.contains(&tf("Nicht erlaubt · Code {}", &[CODE]))
}

/// The button `title` of the sheet on `window`.
fn button(window: &NSWindow, title: &str) -> Option<Retained<NSButton>> {
    let content: Retained<NSView> = window.attachedSheet()?.contentView()?;
    let mut found: Vec<Retained<NSControl>> = Vec::new();
    controls(&content, &mut found);
    (found.into_iter())
        .filter_map(|control| control.downcast::<NSButton>().ok())
        .find(|button| button.title().to_string() == title)
}
