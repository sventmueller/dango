//! The palette Tapa's command palette and quick open stand on, over the folder's window: finding entries by title or
//! hidden words, the arrows and Return, Escape, a second open closing it, a pressed row, and the grouped results of a
//! background search, also when Return comes before them; after it the scenario ends.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use ide_core::Cancel;
use ide_ui_terminal::palette::{self, Entry, Group, ResultIcon};
use ide_ui_terminal::probe::state;
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{msg_send, sel};
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString, NSTextView, NSView, NSWindow};
use objc2_foundation::NSString;

use super::super::{check, helpers};
use super::{Run, end, find_view, pasted_text, stop};
use crate::util::constant;

/// The flat palette's entries: title, hidden words, shortcut and tag.
const ENTRIES: [(&str, &str, &str, usize); 3] = [
    ("Tapa-Palette eins", "first", "⌘1", 11),
    ("Tapa-Palette zwei", "second", "", 12),
    ("Tapa-Palette drei", "third", "", 13),
];

fn entries() -> Vec<Entry> {
    ENTRIES
        .iter()
        .map(|&(title, hidden, shortcut, tag)| entry(title, hidden, shortcut, tag))
        .collect()
}

fn entry(title: &str, hidden: &str, shortcut: &str, tag: usize) -> Entry {
    Entry {
        title: title.into(),
        hidden: hidden.into(),
        shortcut: shortcut.into(),
        tag,
    }
}

/// What a flat palette's entry runs: its tag goes on the pasteboard, where the check finds it.
fn chosen(tag: usize) {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    board.setString_forType(
        &NSString::from_str(&format!("tapa-palette-{tag}")),
        constant!(NSPasteboardTypeString),
    );
}

fn window_of(run: &Run) -> Option<Retained<NSWindow>> {
    ide_ui_terminal::probe::view(run.id)?.window()
}

/// Sends `command` to the field editor that has the keyboard in `window`, as the arrows, Return and Escape do.
fn editor_command(window: &NSWindow, command: Sel) -> bool {
    let Some(editor) = window
        .firstResponder()
        .and_then(|responder| responder.downcast::<NSTextView>().ok())
    else {
        return false;
    };
    // SAFETY: `doCommandBySelector:` takes a selector of the text system's commands.
    let () = unsafe { msg_send![&*editor, doCommandBySelector: command] };
    true
}

/// Calls `then` with whether the pasteboard says the entry tagged `tag` ran and the palette closed, within a second.
fn after_run(tag: usize, then: impl FnOnce(bool) + 'static) {
    let wanted = format!("tapa-palette-{tag}");
    helpers::wait_within(
        Duration::from_secs(2),
        move || !palette::is_open(&state()) && pasted_text().as_deref() == Some(wanted.as_str()),
        then,
    );
}

/// The palette finds an entry by its title and by its hidden words; ↓ and Return run the second entry, and the
/// keyboard goes back to the terminal.
pub(super) fn flat(run: Run) {
    let Some(window) = window_of(&run) else {
        return stop(&run, "the terminal is open");
    };
    palette::open(&state(), &window, entries(), chosen);
    let opened = palette::is_open(&state());
    let by_title = ide_ui_terminal::probe::palette::drive("zwei", false);
    let by_hidden = ide_ui_terminal::probe::palette::drive("third", false);
    let all = ide_ui_terminal::probe::palette::drive("", false);
    let moved = editor_command(&window, sel!(moveDown:)) && editor_command(&window, sel!(insertNewline:));
    after_run(12, move |ran| {
        palette::close(&state());
        let back = window_of(&run)
            .and_then(|window| window.firstResponder())
            .zip(ide_ui_terminal::probe::view(run.id))
            .is_some_and(|(responder, view)| {
                let responder: &objc2::runtime::AnyObject = &responder;
                let view: &objc2::runtime::AnyObject = &view;
                std::ptr::eq(responder, view)
            });
        check(
            "the palette finds an entry by its title or its hidden words, ↓ and Return run the next one and the \
             keyboard goes back to the terminal",
            opened
                && by_title.first().map(String::as_str) == Some("Tapa-Palette zwei")
                && by_hidden == ["Tapa-Palette drei"]
                && all.len() == ENTRIES.len()
                && moved
                && ran
                && back,
            format!("{by_title:?}, {by_hidden:?}, {all:?}; moved {moved}, ran {ran}, keyboard back {back}"),
        );
        closing(run);
    });
}

/// Escape closes the palette, as opening it again does; a press on a row runs its entry.
fn closing(run: Run) {
    let Some(window) = window_of(&run) else {
        return stop(&run, "the terminal is open");
    };
    palette::open(&state(), &window, entries(), chosen);
    palette::open(&state(), &window, entries(), chosen);
    let reopened_closes = !palette::is_open(&state());
    palette::open(&state(), &window, entries(), chosen);
    let escaped = editor_command(&window, sel!(cancelOperation:)) && !palette::is_open(&state());
    palette::open(&state(), &window, entries(), chosen);
    ide_ui_terminal::probe::palette::drive("drei", false);
    let row = window.contentView().and_then(|content| {
        find_view(&content, &|view: &NSView| {
            view.class().name().to_bytes() == b"TermPaletteRow" && !view.isHidden()
        })
    });
    let pressed = row.is_some_and(|row| {
        // SAFETY: The palette's rows answer the accessibility press, which runs their entry and returns a BOOL.
        unsafe { msg_send![&*row, accessibilityPerformPress] }
    });
    after_run(13, move |ran| {
        palette::close(&state());
        check(
            "Escape closes the palette, as opening it again does, and pressing a row runs its entry",
            reopened_closes && escaped && pressed && ran,
            format!("reopened closes {reopened_closes}, escaped {escaped}, pressed {pressed}, ran {ran}"),
        );
        grouped(run);
    });
}

/// The grouped results of a search: files and folders under their headings.
fn groups() -> Vec<Group> {
    vec![
        Group {
            title: Some("Dateien".into()),
            entries: vec![entry("src/main.rs", "", "", 21), entry("src/model.rs", "", "", 22)],
        },
        Group {
            title: Some("Ordner".into()),
            entries: vec![entry("src/macros", "", "folder", 23)],
        },
    ]
}

fn icon() -> ResultIcon {
    Rc::new(|_| ide_ui_common::util::symbol_at("doc", "", 14.0))
}

/// What a grouped palette's result runs: its tag goes into `picked`.
fn picking(picked: &Rc<Cell<Option<usize>>>) -> Rc<dyn Fn(usize)> {
    let picked = Rc::clone(picked);
    Rc::new(move |tag| picked.set(Some(tag)))
}

/// A grouped palette asks its search for each query and anew when the index changes, shows the results it hands
/// back under their headings, and ↓ and Return run the second; closing it cancels the search.
fn grouped(run: Run) {
    let Some(window) = window_of(&run) else {
        return stop(&run, "the terminal is open");
    };
    let cancel = Cancel::new();
    let asked: Rc<RefCell<Vec<String>>> = Rc::default();
    let search: Rc<dyn Fn(String)> = {
        let asked = Rc::clone(&asked);
        Rc::new(move |query| asked.borrow_mut().push(query))
    };
    palette::open_grouped(&state(), &window, "Dateien suchen", cancel.clone(), search);
    let waiting = ide_ui_terminal::probe::palette::drive("smr", false);
    let picked = Rc::new(Cell::new(None));
    palette::show_grouped(&state(), &cancel, "smr", groups(), false, picking(&picked), icon());
    let found = ide_ui_terminal::probe::palette::drive("smr", false);
    palette::refresh_grouped(&state(), &cancel);
    let moved = editor_command(&window, sel!(moveDown:)) && editor_command(&window, sel!(insertNewline:));
    let ran = Rc::clone(&picked);
    helpers::wait_within(
        Duration::from_secs(2),
        move || ran.get() == Some(22),
        move |ran| {
            palette::close(&state());
            let asked = asked.borrow().clone();
            check(
                "a grouped palette asks its search for each query and anew when the index changes, shows the results \
                 it hands back, runs the second with ↓ and Return and cancels the search as it closes",
                waiting.is_empty()
                    && found == ["src/main.rs", "src/model.rs", "src/macros"]
                    && asked == ["", "smr", "smr", "smr"]
                    && moved
                    && ran
                    && cancel.is_cancelled(),
                format!(
                    "{waiting:?} then {found:?}; asked {asked:?}; moved {moved}, ran {:?}",
                    picked.get()
                ),
            );
            chosen_when_ready(run);
        },
    );
}

/// Return before the results arrive runs the first of them once they do.
fn chosen_when_ready(run: Run) {
    let Some(window) = window_of(&run) else {
        return stop(&run, "the terminal is open");
    };
    let cancel = Cancel::new();
    palette::open_grouped(&state(), &window, "Dateien suchen", cancel.clone(), Rc::new(|_| {}));
    ide_ui_terminal::probe::palette::drive("zz-later", false);
    let early = editor_command(&window, sel!(insertNewline:));
    let waited = palette::is_open(&state());
    let picked = Rc::new(Cell::new(None));
    let later = vec![Group {
        title: None,
        entries: vec![entry("later/zz.rs", "", "", 31)],
    }];
    palette::show_grouped(&state(), &cancel, "zz-later", later, false, picking(&picked), icon());
    let ran = Rc::clone(&picked);
    helpers::wait_within(
        Duration::from_secs(2),
        move || ran.get() == Some(31),
        move |ran| {
            palette::close(&state());
            check(
                "Return in a grouped palette before its results arrive runs the first of them once they do",
                early && waited && ran,
                format!("early {early}, still open {waited}, ran {:?}", picked.get()),
            );
            end(&run);
        },
    );
}
