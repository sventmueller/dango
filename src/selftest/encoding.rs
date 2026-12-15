//! The `encoding` scenario (E346): a Latin-1 file opens read-only with a bar that offers to open it in an encoding;
//! read again as ISO 8859-1 it shows its umlauts and takes typing, and a save writes it in Latin-1 again, byte for byte.

use std::path::PathBuf;

use ide_document::Charset;
use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::NSApplication;
use objc2_foundation::NSRange;
use splat_i18n::t;

use super::helpers::{self, text_of, type_at, wait_until};
use super::{check, finish, give_up, snapshot};
use crate::editor::{self, EditorTextView};

const SCENARIO: &str = "encoding";
const PROJECT: &str = "encoding-project";
const FILE: &str = "gruesse.txt";
/// "Grüße" in ISO 8859-1.
const LATIN1: &[u8] = b"Gr\xFC\xDFe\n";
/// "äGrüße" in ISO 8859-1, after typing "ä" at the start.
const TYPED: &[u8] = b"\xE4Gr\xFC\xDFe\n";

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

fn editor_view() -> Option<Retained<EditorTextView>> {
    editor::editor_for(&*helpers::window_of(&root())?, &root().join(FILE))
}

fn bar() -> Option<(String, Vec<String>)> {
    editor_view().and_then(|view| editor::conflict_bar(&view))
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
    editor::open_with_encoding(&view, Charset::Latin1);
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
        ok && bar().is_none() && editor::encoding_label(&view) == Some(Charset::Latin1.label()),
        format!("{:?}, {:?}, {:?}", text_of(&view), bar(), editor::encoding_label(&view)),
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
    finish(SCENARIO);
}
