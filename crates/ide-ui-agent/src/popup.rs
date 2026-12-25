//! What the menus and questions of the agent tabs share: showing a menu below its button, the tag of an item, a line of
//! text asked for, and the pasteboard.

use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::style::BODY;
use ide_ui_common::util::ns;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSFont, NSMenu, NSPasteboard, NSView};
use objc2_foundation::NSPoint;
use splat_i18n::t;

pub(crate) fn pop_up(menu: &NSMenu, view: &NSView) {
    let below = NSPoint::new(0.0, view.frame().size.height + 4.0);
    menu.popUpMenuPositioningItem_atLocation_inView(None, below, Some(view));
}

pub(crate) fn copy_text(text: &str) {
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    pasteboard.setString_forType(
        &ns(text),
        ide_ui_common::constant!(objc2_app_kit::NSPasteboardTypeString),
    );
}

/// The tag of a menu item that stands for the `n`th thing offered.
pub(crate) fn index_tag(n: usize) -> isize {
    isize::try_from(n).unwrap_or(-1)
}

/// Asks for a line of text, typed at the size `points`; `None` when the user cancels or leaves it empty.
pub(crate) fn ask_text(mtm: MainThreadMarker, title: &str, current: &str, points: f64) -> Option<String> {
    let field = objc2_app_kit::NSTextField::textFieldWithString(&ns(current), mtm);
    field.setFont(Some(&NSFont::systemFontOfSize(points)));
    let scale = points / BODY;
    field.setFrame(objc2_foundation::NSRect::new(
        NSPoint::new(0.0, 0.0),
        objc2_foundation::NSSize::new(300.0 * scale, 24.0 * scale),
    ));
    let answer = Alert::new(mtm, title)
        .button(t("OK"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .accessory(&field)
        .focus(&field)
        .run_modal();
    if !first(answer) {
        return None;
    }
    let text = field.stringValue().to_string().trim().to_string();
    (!text.is_empty()).then_some(text)
}
