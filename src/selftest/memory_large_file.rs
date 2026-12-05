//! The `memory-large-file` scenario (E235): how much the app's physical footprint grows with a text file of 100 MB in
//! an editor tab, once its first screen is drawn and once it is scrolled to its end, and that such a file opens
//! read-only, uncoloured and with its notice.

use std::cell::RefCell;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ide_core::system::physical_footprint;
use objc2::rc::Retained;
use objc2_foundation::NSRange;
use splat_i18n::t;

use super::{check, finish, give_up, give_up_saying, helpers};
use crate::editor::{self, EditorTextView};

const NAME: &str = "memory-large-file";
const PROJECT: &str = "memory-large-file-project";
const FILE: &str = "large.txt";
const BYTES: usize = 100 << 20;
const MIB: f64 = 1024.0 * 1024.0;
/// The growth from which a large file is to open read-only instead (E235).
const BOUND: f64 = 400.0;
/// How long writing, reading and laying out 100 MB may take in a debug build on a busy Mac.
const SLOW: Duration = Duration::from_secs(180);

type Readings = Rc<RefCell<Vec<(&'static str, f64)>>>;

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

/// Writes the large file a line at a time on a thread of its own, so the app never holds its text before it opens it.
fn write_large(path: &Path) -> std::io::Result<()> {
    let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
    let (mut written, mut n) = (0, 0usize);
    while written < BYTES {
        let line = format!("line {n:>9}: the quick brown fox jumps over the lazy dog, again and again and again\n");
        out.write_all(line.as_bytes())?;
        written += line.len();
        n += 1;
    }
    out.flush()
}

pub(super) fn run() {
    let root = match helpers::make_project(PROJECT, &[("README.md", "# Large\n")]) {
        Ok(root) => root,
        Err(error) => return give_up_saying(NAME, "the scenario's folder is made", error.to_string()),
    };
    let done = Arc::new(AtomicBool::new(false));
    let written = Arc::new(std::sync::Mutex::new(None));
    {
        let (done, written, path) = (Arc::clone(&done), Arc::clone(&written), root.join(FILE));
        std::thread::spawn(move || {
            let result = write_large(&path).map_err(|e| e.to_string());
            if let Ok(mut slot) = written.lock() {
                *slot = Some(result);
            }
            done.store(true, Ordering::SeqCst);
        });
    }
    helpers::wait_within(
        SLOW,
        move || done.load(Ordering::SeqCst),
        move |_| match written.lock().ok().and_then(|mut slot| slot.take()) {
            Some(Ok(())) => helpers::open_project(NAME, PROJECT, &[], |_| settled(baseline)),
            Some(Err(error)) => give_up_saying(NAME, "the large file is written", error),
            None => give_up(NAME, "the large file is written"),
        },
    );
}

/// Runs `then` once every window drew what the step changed and the freed pages went back, which `ide_core::memory`
/// otherwise does two seconds after a release.
fn settled(then: impl FnOnce() + 'static) {
    helpers::wait_windows_drawn(move || {
        ide_core::memory::give_back_now();
        then();
    });
}

fn baseline() {
    let readings = Readings::default();
    read(&readings, "before");
    let path = root().join(FILE);
    let probe = path.clone();
    helpers::wait_for_within(
        SLOW,
        move || {
            let controller = helpers::window_of(&root())?;
            editor::editor_for(&controller, &probe).or_else(|| {
                controller.open_file(&probe);
                editor::editor_for(&controller, &probe)
            })
        },
        move |view| {
            let Some(view) = view else {
                return give_up(NAME, "the large file opens in an editor");
            };
            if let Some(window) = view.window() {
                window.displayIfNeeded();
            }
            crate::util::after_frame(move || {
                read(&readings, "first screen");
                check_mode(&view);
                settled(move || {
                    read(&readings, "first screen, settled");
                    to_end(&view, readings);
                });
            });
        },
    );
}

/// The file is past `ide_document::LARGE_FILE_BYTES`, so it is read-only, uncoloured and says so above its text.
fn check_mode(view: &EditorTextView) {
    let notice = t(
        "Diese Datei ist sehr groß und deshalb schreibgeschützt geöffnet, ohne Syntaxhervorhebung, Einklappen und Sprachserver.",
    );
    let (large, read_only, language) = {
        let document = view.document();
        (document.is_large(), document.read_only(), document.language())
    };
    let bar = editor::conflict_bar(view);
    check(
        "a 100 MB text file opens read-only, without colours and with a notice above it (E235)",
        large
            && read_only == Some(ide_document::ReadOnly::Large)
            && !view.isEditable()
            && language.is_none()
            && bar
                .as_ref()
                .is_some_and(|(message, buttons)| message == notice && buttons.is_empty()),
        format!(
            "large: {large}, read-only: {read_only:?}, editable: {}, language: {language:?}, bar: {bar:?}",
            view.isEditable()
        ),
    );
}

fn to_end(view: &Retained<EditorTextView>, readings: Readings) {
    let (lines, end) = {
        let document = view.document();
        (document.text().line_count(), document.text().len_utf16())
    };
    view.setSelectedRange(NSRange::new(end, 0));
    view.scrollRangeToVisible(NSRange::new(end, 0));
    if let Some(window) = view.window() {
        window.displayIfNeeded();
    }
    let probe = view.clone();
    helpers::wait_within(
        SLOW,
        move || editor::visible_line_range(&probe).end + 2 >= lines,
        move |shown| {
            settled(move || {
                read(&readings, "scrolled to the end");
                report(&readings.borrow(), shown, lines);
                finish(NAME);
            });
        },
    );
}

fn report(readings: &[(&'static str, f64)], shown: bool, lines: usize) {
    let before = readings.first().map_or(0.0, |(_, mib)| *mib);
    let growth = |what: &str| {
        readings
            .iter()
            .find(|(step, _)| *step == what)
            .map_or(0.0, |(_, mib)| mib - before)
    };
    let (first, end) = (growth("first screen"), growth("scrolled to the end"));
    let peak = readings.iter().map(|(_, mib)| mib - before).fold(0.0, f64::max);
    let told: Vec<String> = readings.iter().map(|(what, mib)| format!("{what} {mib:.0}")).collect();
    check(
        "the app's footprint is read before and after a 100 MB file opens and scrolls to its end",
        shown && readings.len() == 4 && readings.iter().all(|(_, mib)| *mib > 0.0),
        format!("{lines} lines, end shown: {shown}; MiB: {}", told.join(", ")),
    );
    if super::snappy::timed_run() {
        ide_core::perf::value("memory: a 100 MB text file, first screen", "MB", true, first);
        ide_core::perf::value("memory: a 100 MB text file, scrolled to the end", "MB", true, end);
        check(
            "a 100 MB text file grows the footprint by less than 400 MB (E235)",
            peak < BOUND,
            format!("first screen +{first:.0} MiB, scrolled to the end +{end:.0} MiB, peak +{peak:.0} MiB"),
        );
    }
}

fn read(readings: &Readings, what: &'static str) {
    let bytes = physical_footprint(std::process::id()).unwrap_or_default();
    readings.borrow_mut().push((what, bytes as f64 / MIB));
}
