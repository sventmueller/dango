//! The `snappy-typing` scenario (E230): keys typed into 10 000 lines of Rust and a Rust file of 10 MB, each timed from
//! the moment the window takes the key event until the run loop committed the frame that shows its edit, the moment
//! `src/window/ticks.rs` counts a tick from; a JavaScript file that is one minified line of 1 MB opens read-only
//! instead (E235), as no typing there could keep up.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
use objc2_foundation::{NSPoint, NSRange};
use splat_i18n::t;

use super::snappy::{budget, measure, record};
use super::{check, finish, give_up, helpers};
use crate::editor::EditorTextView;
use crate::selftest::helpers::editors;
use crate::util::ns;

const SCENARIO: &str = "snappy-typing";
const PROJECT: &str = "snappy-typing-project";
/// The keys typed into each file.
const KEYS: usize = 200;
/// The pause between two keys, a fast typist's.
const GAP: Duration = Duration::from_millis(40);
/// How long a file may take to open and colour before its keys start anyway.
const OPENED: Duration = Duration::from_secs(90);

/// A file typed into, and the names of its measurements.
struct Fixture {
    file: &'static str,
    text: fn() -> String,
    /// Whether Return is among its keys; the minified line stays one line.
    newline: bool,
    median: &'static str,
    p99: &'static str,
    held: &'static str,
}

const FIXTURES: [Fixture; 2] = [
    Fixture {
        file: "ten_thousand.rs",
        text: ten_thousand_lines,
        newline: true,
        median: "typing: a key until its frame in 10 000 lines of Rust, median",
        p99: "typing: a key until its frame in 10 000 lines of Rust, p99",
        held: "typing in 10 000 lines of Rust never holds up input",
    },
    Fixture {
        file: "ten_megabytes.rs",
        text: ten_megabytes,
        newline: false,
        median: "typing: a key until its frame in 10 MB of Rust, median",
        p99: "typing: a key until its frame in 10 MB of Rust, p99",
        held: "typing in 10 MB of Rust never holds up input",
    },
];

pub(super) fn ten_thousand_lines() -> String {
    (0..10_000)
        .map(|n| format!("    let value_{n} = compute({n}, \"name {n}\"); // {n}\n"))
        .collect()
}

fn ten_megabytes() -> String {
    let mut text = String::with_capacity(10 << 20);
    let mut n = 0;
    while text.len() < 10 << 20 {
        text.push_str(&format!("    let value_{n} = compute({n}, \"name {n}\"); // {n}\n"));
        n += 1;
    }
    text
}

/// The file of one minified line, which opens read-only.
const MINIFIED: &str = "minified.js";

fn minified_line() -> String {
    let mut text = String::with_capacity(1 << 20);
    let mut n = 0;
    while text.len() < 1 << 20 {
        text.push_str(&format!("var a{n}=function(b){{return b*{n}+\"s{n}\"}};"));
        n += 1;
    }
    text
}

/// The place keys go to: the middle of the text, a few columns into its line; the texts are ASCII, so a byte is a
/// UTF-16 code unit.
pub(super) fn caret_in(text: &str) -> usize {
    let middle = text.len() / 2;
    match text[..middle].rfind('\n') {
        Some(newline) => newline + 1 + 8,
        None => middle,
    }
}

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

pub(crate) fn run() {
    let texts: Vec<String> = FIXTURES.iter().map(|f| (f.text)()).collect();
    let minified = minified_line();
    let mut files: Vec<(&str, &str)> = FIXTURES.iter().zip(&texts).map(|(f, t)| (f.file, t.as_str())).collect();
    files.push((MINIFIED, &minified));
    let carets: Vec<usize> = texts.iter().map(|t| caret_in(t)).collect();
    helpers::open_project(SCENARIO, PROJECT, &files, move |_| open(Rc::new(carets), 0));
}

/// Opens the `n`th file and types into it once it is coloured and settled.
fn open(carets: Rc<Vec<usize>>, n: usize) {
    if let Some(fixture) = FIXTURES.get(n) {
        return open_fixture(fixture, carets, n);
    }
    long_line();
}

/// The minified line opens read-only, uncoloured and with its notice, so that no key waits on its layout.
fn long_line() {
    helpers::wait_for_editor(&root(), &root().join(MINIFIED), move |view| {
        let Some(view) = view else {
            return give_up(SCENARIO, "the minified file opens");
        };
        let notice = t(
            "Diese Datei hat sehr lange Zeilen und ist deshalb schreibgeschützt geöffnet, ohne Syntaxhervorhebung, Einklappen und Sprachserver.",
        );
        let (read_only, language) = (view.document().read_only(), view.document().language());
        let bar = ide_ui_editor::probe::conflict_bar(&view);
        check(
            "a minified line of 1 MB opens read-only, without colours and with a notice above it (E235)",
            read_only == Some(ide_document::ReadOnly::LongLines)
                && !view.isEditable()
                && language.is_none()
                && bar.as_ref().is_some_and(|(message, _)| *message == notice),
            format!(
                "read-only: {read_only:?}, editable: {}, language: {language:?}, bar: {bar:?}",
                view.isEditable()
            ),
        );
        // The typed files would otherwise ask whether to save them when the app quits.
        let _ = ide_ui_editor::probe::save_all(&editors());
        finish(SCENARIO);
    });
}

fn open_fixture(fixture: &Fixture, carets: Rc<Vec<usize>>, n: usize) {
    let path = root().join(fixture.file);
    helpers::wait_for_editor(&root(), &path, move |view| {
        let Some(view) = view else {
            return give_up(SCENARIO, "the file to type into opens");
        };
        let probe = view.clone();
        helpers::wait_within(
            OPENED,
            move || probe.document().is_highlighted() && ide_ui_editor::probe::colours_painted(&probe),
            move |_| match view.window() {
                Some(window) => helpers::wait_drawn(&window, move || start(&view, carets, n)),
                None => give_up(SCENARIO, "the editor is in a window"),
            },
        );
    });
}

/// What the keys typed into one file came to.
#[derive(Default)]
struct Typed {
    samples: Vec<Duration>,
    /// Keys that changed nothing in the text, which then did not reach the editor.
    lost: usize,
}

fn start(view: &Retained<EditorTextView>, carets: Rc<Vec<usize>>, n: usize) {
    let Some(window) = view.window() else {
        return give_up(SCENARIO, "the editor is in a window");
    };
    let at = carets.get(n).copied().unwrap_or(0);
    window.makeFirstResponder(Some(view));
    view.setSelectedRange(NSRange::new(at, 0));
    view.scrollRangeToVisible(NSRange::new(at, 0));
    window.displayIfNeeded();
    let typed = Rc::new(RefCell::new(Typed::default()));
    let view = view.clone();
    helpers::wait_drawn(&window, move || {
        measure();
        key(view, carets, n, 0, typed);
    });
}

/// The key event of the `k`th key: mostly letters, a Backspace every eighth and, where the file takes it, a Return
/// every twentieth.
pub(super) fn key_event(window_number: isize, k: usize, newline: bool) -> Option<Retained<NSEvent>> {
    const LETTERS: [(&str, u16); 6] = [
        ("e", 0x0e),
        ("t", 0x11),
        ("a", 0x00),
        ("o", 0x1f),
        ("i", 0x22),
        ("n", 0x2d),
    ];
    let (characters, code) = if k % 8 == 7 {
        ("\u{7f}", 0x33)
    } else if newline && k % 20 == 19 {
        ("\r", 0x24)
    } else {
        LETTERS[k % LETTERS.len()]
    };
    NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::KeyDown,
        NSPoint::ZERO,
        NSEventModifierFlags::empty(),
        0.0,
        window_number,
        None,
        &ns(characters),
        &ns(characters),
        false,
        code,
    )
}

/// Types the `k`th key into the `n`th file through its window, as the keyboard does, and times it until the frame
/// that shows it is committed. Each key is sent from a dispatch block, never from the observer of the frame before:
/// a change made there would wait for the run loop's next wake-up to be drawn.
fn key(view: Retained<EditorTextView>, carets: Rc<Vec<usize>>, n: usize, k: usize, typed: Rc<RefCell<Typed>>) {
    if k < KEYS {
        return press(view, carets, n, k, typed);
    }
    report(&view, carets, n, &typed.borrow());
}

fn press(view: Retained<EditorTextView>, carets: Rc<Vec<usize>>, n: usize, k: usize, typed: Rc<RefCell<Typed>>) {
    let Some(window) = view.window() else {
        return give_up(SCENARIO, "the editor is in a window");
    };
    let Some(event) = key_event(window.windowNumber(), k, FIXTURES[n].newline) else {
        return give_up(SCENARIO, "AppKit makes the key event");
    };
    let before = view.document().text().len_utf16();
    let start = Instant::now();
    window.sendEvent(&event);
    if view.document().text().len_utf16() == before {
        typed.borrow_mut().lost += 1;
    }
    crate::util::after_frame(move || {
        typed.borrow_mut().samples.push(start.elapsed());
        // The keys come at a fast typist's pace, which the measurement is about.
        helpers::after(GAP, move || key(view, carets, n, k + 1, typed));
    });
}

fn report(view: &EditorTextView, carets: Rc<Vec<usize>>, n: usize, typed: &Typed) {
    let fixture = &FIXTURES[n];
    let mut sorted = typed.samples.clone();
    sorted.sort();
    let median = sorted.get(sorted.len() / 2).copied().unwrap_or_default();
    // The two slowest of 200 keys may miss the frame, as a stall of the system does now and then.
    let p99 = sorted
        .get((sorted.len() * 99).div_ceil(100).saturating_sub(1))
        .copied()
        .unwrap_or_default();
    let slowest = sorted.last().copied().unwrap_or_default();
    record(fixture.median, &[median]);
    record(fixture.p99, &[p99]);
    check(
        fixture.median,
        typed.lost == 0 && sorted.len() == KEYS && median < budget(),
        format!(
            "{} of {KEYS} keys timed, {} changed nothing; median {} ms, bound {} ms",
            sorted.len(),
            typed.lost,
            millis(median),
            budget().as_millis()
        ),
    );
    check(
        fixture.p99,
        p99 < budget(),
        format!(
            "p99 {} ms, slowest {} ms, bound {} ms",
            millis(p99),
            millis(slowest),
            budget().as_millis()
        ),
    );
    super::snappy::measured(fixture.held, fixture.file);
    let path = view.document().path().map(Path::to_path_buf);
    if let Some(path) = path {
        ide_ui_editor::probe::give_up_on(&editors(), &path);
    }
    open(carets, n + 1);
}

fn millis(duration: Duration) -> String {
    format!("{:.1}", duration.as_secs_f64() * 1000.0)
}
