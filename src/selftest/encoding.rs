//! The `encoding` scenario (E346): a Latin-1 file opens read-only with a bar that offers to open it in an encoding;
//! read again as ISO 8859-1 it shows its umlauts and takes typing, and a save writes it in Latin-1 again, byte for byte.
//! Chosen as UTF-16, which its bytes cannot be, the editor warns and keeps the text; "In UTF-8 umwandeln" of the
//! context menu then has the next save write it in UTF-8.

use std::path::PathBuf;
use std::rc::Rc;

use ide_document::Charset;
use objc2::rc::Retained;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{NSAlertFirstButtonReturn, NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSMenuItem};
use objc2_foundation::{NSPoint, NSRange};
use splat_i18n::{t, tf};

use super::helpers::{self, editor_in, text_of, type_at, wait_until};
use super::{check, finish, give_up, snapshot};
use crate::editor::EditorTextView;
use crate::util::ns;

const SCENARIO: &str = "encoding";
const PROJECT: &str = "encoding-project";
const FILE: &str = "gruesse.txt";
/// "Grüße" in ISO 8859-1.
const LATIN1: &[u8] = b"Gr\xFC\xDFe\n";
/// "äGrüße" in ISO 8859-1, after typing "ä" at the start.
const TYPED: &[u8] = b"\xE4Gr\xFC\xDFe\n";
/// The typed text, which the save after converting writes in UTF-8.
const CONVERTED: &str = "äGrüße\n";

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

fn editor_view() -> Option<Retained<EditorTextView>> {
    editor_in(&*helpers::window_of(&root())?, &root().join(FILE))
}

fn bar() -> Option<(String, Vec<String>)> {
    editor_view().and_then(|view| ide_ui_editor::probe::conflict_bar(&view))
}

fn disk() -> Vec<u8> {
    std::fs::read(root().join(FILE)).unwrap_or_default()
}

pub(crate) fn run() {
    let dir = match helpers::make_project(PROJECT, &[]) {
        Ok(dir) => dir,
        Err(error) => return super::give_up_saying(SCENARIO, "the scenario's folder is made", error.to_string()),
    };
    if let Err(error) = std::fs::write(dir.join(FILE), LATIN1) {
        return super::give_up_saying(SCENARIO, "the Latin-1 file is written", error.to_string());
    }
    let root = helpers::open_trusted(&dir);
    helpers::wait_for_editor(&root, &root.join(FILE), |view| {
        if view.is_none() {
            return give_up(SCENARIO, "the Latin-1 file opens in an editor");
        }
        wait_until(|| bar().is_some(), offered);
    });
}

/// The file opens read-only, and the bar offers to open it in an encoding.
fn offered(shown: bool) {
    let Some(view) = editor_view() else {
        return give_up(SCENARIO, "the Latin-1 file opens in an editor");
    };
    let bar = bar();
    check(
        "a file that is no UTF-8 opens read-only, with a bar that offers \"Mit Kodierung öffnen …\"",
        shown
            && view.document().read_only().is_some()
            && bar
                .as_ref()
                .is_some_and(|(_, buttons)| buttons.iter().any(|b| b == t("Mit Kodierung öffnen …"))),
        format!("{bar:?}"),
    );
    if let Some(window) = view.window() {
        snapshot(&window, "encoding-bar");
    }
    ide_ui_editor::probe::open_with_encoding(&view, Charset::Latin1);
    wait_until(
        || editor_view().is_some_and(|view| view.document().read_only().is_none() && text_of(&view) == "Grüße\n"),
        reread,
    );
}

/// Read as ISO 8859-1, the text shows its umlauts, takes typing and the bar is gone.
fn reread(ok: bool) {
    let Some(view) = editor_view() else {
        return give_up(SCENARIO, "the Latin-1 file opens in an editor");
    };
    check(
        "chosen as ISO 8859-1, the file shows \"Grüße\", takes typing and the bar goes",
        ok && bar().is_none() && ide_ui_editor::probe::encoding_label(&view) == Some(Charset::Latin1.label()),
        format!(
            "{:?}, {:?}, {:?}",
            text_of(&view),
            bar(),
            ide_ui_editor::probe::encoding_label(&view)
        ),
    );
    type_at(&view, NSRange::new(0, 0), "ä");
    let app = NSApplication::sharedApplication(view.mtm());
    // SAFETY: An action the editor answers, sent to it with no sender, as ⌘S sends it.
    unsafe { app.sendAction_to_from(objc2::sel!(ideSave:), Some(&*view), None) };
    wait_until(
        || disk() == TYPED && editor_view().is_some_and(|v| !v.document().is_dirty()),
        saved,
    );
}

/// The save writes the file in Latin-1 again.
fn saved(ok: bool) {
    let bytes = disk();
    check(
        "the save writes the typed text in ISO 8859-1, byte for byte",
        ok && bytes == TYPED,
        format!("{bytes:02X?}"),
    );
    mismatch();
}

/// Chosen as UTF-16, which its seven bytes cannot be, the file is not read again: a warning says so, and the editor
/// keeps its text in Latin-1.
fn mismatch() {
    let Some(view) = editor_view() else {
        return give_up(SCENARIO, "the Latin-1 file opens in an editor");
    };
    let answered = helpers::answer_alert_when_shown(None, NSAlertFirstButtonReturn);
    ide_ui_editor::probe::open_with_encoding(&view, Charset::Utf16Le);
    let seen = Rc::clone(&answered);
    let app = NSApplication::sharedApplication(view.mtm());
    wait_until(
        // While the warning still runs modal, the editor's window takes no action.
        move || seen.get() && app.modalWindow().is_none(),
        move |warned| {
            let Some(view) = editor_view() else {
                return give_up(SCENARIO, "the Latin-1 file opens in an editor");
            };
            check(
                "chosen in an encoding its bytes do not fit, the file warns and keeps its text and encoding",
                warned
                    && text_of(&view) == CONVERTED
                    && ide_ui_editor::probe::encoding_label(&view) == Some(Charset::Latin1.label()),
                format!(
                    "{warned}, {:?}, {:?}",
                    text_of(&view),
                    ide_ui_editor::probe::encoding_label(&view)
                ),
            );
            convert(&view);
        },
    );
}

fn context_item(view: &EditorTextView, title: &str) -> Option<Retained<NSMenuItem>> {
    let window = view.window()?;
    let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        NSEventType::RightMouseDown,
        view.convertPoint_toView(NSPoint::new(20.0, 20.0), None),
        NSEventModifierFlags::empty(),
        0.0,
        window.windowNumber(),
        None,
        0,
        1,
        1.0,
    )?;
    view.menuForEvent(&event)?.itemWithTitle(&ns(title))
}

/// "In UTF-8 umwandeln" of the context menu drops the chosen encoding and leaves the text unsaved; the save writes it
/// in UTF-8.
fn convert(view: &EditorTextView) {
    let item = context_item(view, &tf("In UTF-8 umwandeln (bisher {})", &[Charset::Latin1.label()]));
    check(
        "the context menu of a file read in a chosen encoding offers to convert it to UTF-8",
        item.as_ref()
            .is_some_and(|item| item.action() == Some(sel!(ideConvertToUtf8:))),
        format!("{:?}", item.as_ref().map(|item| item.title().to_string())),
    );
    let app = NSApplication::sharedApplication(view.mtm());
    // SAFETY: An action the editor answers, sent to it as the context menu's item sends it.
    unsafe { app.sendAction_to_from(sel!(ideConvertToUtf8:), Some(view), None) };
    check(
        "converting to UTF-8 drops the chosen encoding and leaves the text unsaved",
        view.document().is_dirty() && ide_ui_editor::probe::encoding_label(view).is_none(),
        format!("{:?}", ide_ui_editor::probe::encoding_label(view)),
    );
    // SAFETY: An action the editor answers, sent to it with no sender, as ⌘S sends it.
    unsafe { app.sendAction_to_from(sel!(ideSave:), Some(view), None) };
    wait_until(
        || disk() == CONVERTED.as_bytes() && editor_view().is_some_and(|v| !v.document().is_dirty()),
        converted,
    );
}

/// The save after converting writes the text in UTF-8.
fn converted(ok: bool) {
    let bytes = disk();
    check(
        "the save after converting writes the text in UTF-8",
        ok && bytes == CONVERTED.as_bytes(),
        format!("{bytes:02X?}"),
    );
    finish(SCENARIO);
}
