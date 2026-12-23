//! The inputs `snappy-load` measures: keys typed into the editor, switches to a loaded tab and saves, each paced as a
//! person's input comes, with their main thread time, their time until the frame that shows them is committed and
//! their missed ticks.

use std::rc::Rc;
use std::time::{Duration, Instant};

use ide_core::testing::thread_time;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::NSApplication;
use objc2_foundation::NSRange;

use super::{Phase, Run, SCENARIO, pace};
use crate::editor::EditorTextView;
use crate::probe::TickReading;
use crate::selftest::{check, give_up, helpers, snappy, snappy_scroll, snappy_typing};

/// The keys typed in each phase.
const KEYS: usize = 200;
/// The pause between two keys, a fast typist's.
const GAP: Duration = Duration::from_millis(40);
/// The switches to a loaded tab in each phase, half of them back.
const SWITCHES: usize = 40;
/// The pause between two switches, as quick as a person presses ⌘⇧].
const SWITCH_GAP: Duration = Duration::from_millis(150);
/// The saves in each phase, each after a key.
const SAVES: usize = 10;
/// The pause between two saves.
const SAVE_GAP: Duration = Duration::from_millis(100);
/// How often a save is looked at until its file is written.
const SAVE_POLL: Duration = Duration::from_millis(1);
/// How long a save of the typed file may take before it counts as lost.
const SAVE_LIMIT: Duration = Duration::from_secs(10);

/// The code review's targets under load (E317), beside the budget of one frame of main thread time per step (E197):
/// main thread time of an ordinary edit, and the time from an input until the frame that shows it; `snappy-typing`
/// holds a key's slowest time to picture to the stricter 16 ms (E230).
const EDIT_P95: Duration = Duration::from_millis(5);
/// A key's median here alone and under load, above the 3 ms of other keys (E197): TextKit 2 shifts every cached
/// paragraph after the edit in 10 000 lines, AppKit's exception in docs/snappy.md.
const KEY_MEDIAN: Duration = Duration::from_micros(3500);
const LOADED_KEY_MEDIAN: Duration = Duration::from_micros(4500);
/// The longest step while saving under the background load, which may meet a burst of terminal output or an answer.
const SAVE_HELD: Duration = Duration::from_millis(20);
const PICTURE_P95: Duration = Duration::from_millis(16);
const PICTURE_P99: Duration = Duration::from_millis(33);
/// The review's target for a switch to a loaded tab, which docs/snappy.md's AppKit exception for native window tabs
/// outweighs: the switch is held to `snappy::appkit_budget()` and the target only reported.
const SWITCH_TARGET: Duration = Duration::from_millis(16);

/// One input: the main thread time of its step with drawing, and the time until its frame was committed.
#[derive(Clone, Copy)]
struct Sample {
    main: Duration,
    picture: Duration,
}

/// The names of the checks of a phase.
struct Names {
    typing_main: &'static str,
    typing_picture: &'static str,
    typing_held: &'static str,
    switching: &'static str,
    switching_held: &'static str,
    saving: &'static str,
    saving_held: &'static str,
}

const ALONE: Names = Names {
    typing_main: "snappy-load: a key alone takes at most 5 ms of the main thread at p95 and 3.5 ms at the median",
    typing_picture: "snappy-load: a key alone shows within 16 ms at p95 and 33 ms at p99",
    typing_held: "snappy-load: typing alone never holds up input",
    switching: "snappy-load: a switch to a loaded tab alone shows within AppKit's bound",
    switching_held: "snappy-load: switching to a loaded tab alone never holds up input beyond AppKit's bound",
    saving: "snappy-load: every save alone writes its file",
    saving_held: "snappy-load: saving alone never holds up input beyond 20 ms",
};

const LOADED: Names = Names {
    typing_main: "snappy-load: a key under load takes at most 5 ms of the main thread at p95 and 4.5 ms at the median",
    typing_picture: "snappy-load: a key under load shows within 16 ms at p95 and 33 ms at p99",
    typing_held: "snappy-load: typing under load never holds up input",
    switching: "snappy-load: a switch to a loaded tab under load shows within AppKit's bound",
    switching_held: "snappy-load: switching to a loaded tab under load never holds up input beyond AppKit's bound",
    saving: "snappy-load: every save under load writes its file",
    saving_held: "snappy-load: saving under load never holds up input beyond 20 ms",
};

fn names(phase: Phase) -> &'static Names {
    match phase {
        Phase::Alone => &ALONE,
        Phase::Loaded => &LOADED,
    }
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn sorted(samples: &[Sample], of: fn(&Sample) -> Duration) -> Vec<Duration> {
    let mut times: Vec<Duration> = samples.iter().map(of).collect();
    times.sort();
    times
}

/// Runs `step` with 0 to `count` - 1, a `gap` apart, each timed on the main thread until the windows drew it and until
/// the run loop committed its frame; then `then` with the samples.
fn act(count: usize, gap: Duration, step: Rc<dyn Fn(usize)>, then: Box<dyn FnOnce(Vec<Sample>)>) {
    next(0, count, gap, step, Vec::new(), then);
}

fn next(
    at: usize,
    count: usize,
    gap: Duration,
    step: Rc<dyn Fn(usize)>,
    mut samples: Vec<Sample>,
    then: Box<dyn FnOnce(Vec<Sample>)>,
) {
    if at == count {
        return then(samples);
    }
    let (cpu, started) = (thread_time(), Instant::now());
    step(at);
    display_windows();
    let main = thread_time().saturating_sub(cpu);
    crate::util::after_frame(move || {
        samples.push(Sample {
            main,
            picture: started.elapsed(),
        });
        pace(gap, move || next(at + 1, count, gap, step, samples, then));
    });
}

fn display_windows() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    for window in NSApplication::sharedApplication(mtm)
        .windows()
        .iter()
        .filter(|w| w.isVisible())
    {
        window.displayIfNeeded();
    }
}

fn ticks(run: &Run) -> TickReading {
    run.controller().map_or(TickReading::Unavailable, |controller| {
        crate::probe::take_ticks(&controller)
    })
}

/// Types `KEYS` keys into the middle of the typed file through its window, as the keyboard does.
pub(super) fn typing(run: Rc<Run>, phase: Phase, then: impl FnOnce() + 'static) {
    let (Some(controller), Some(view)) = (run.controller(), run.editor()) else {
        return give_up(SCENARIO, "the typed file is open");
    };
    controller.tabs().select(run.typed);
    let Some(window) = view.window() else {
        return give_up(SCENARIO, "the editor is in a window");
    };
    window.makeFirstResponder(Some(&view));
    view.setSelectedRange(NSRange::new(run.caret, 0));
    view.scrollRangeToVisible(NSRange::new(run.caret, 0));
    let drawn = window.clone();
    helpers::wait_drawn(&drawn, move || {
        snappy::measure();
        let _ = ticks(&run);
        let before = view.document().text().len_utf16();
        let marker = run.clone();
        let step = move |k: usize| {
            if let Some(controller) = marker.controller() {
                controller.mark_action();
            }
            if let Some(event) = snappy_typing::key_event(window.windowNumber(), k, true) {
                window.sendEvent(&event);
            }
        };
        act(
            KEYS,
            GAP,
            Rc::new(step),
            Box::new(move |samples| {
                let grew = view.document().text().len_utf16().saturating_sub(before);
                report_typing(&run, phase, &samples, grew);
                then();
            }),
        );
    });
}

fn report_typing(run: &Run, phase: Phase, samples: &[Sample], grew: usize) {
    let names = names(phase);
    let what = phase.what();
    let (main, picture) = (sorted(samples, |s| s.main), sorted(samples, |s| s.picture));
    let percentile = snappy_scroll::percentile;
    let (main50, main95) = (percentile(&main, 50), percentile(&main, 95));
    let (picture50, picture95, picture99) = (
        percentile(&picture, 50),
        percentile(&picture, 95),
        percentile(&picture, 99),
    );
    snappy::record(&format!("load: typing {what}, main thread"), &main);
    snappy::record(&format!("load: typing {what}, main thread p95"), &[main95]);
    snappy::record(&format!("load: typing {what}, key to picture"), &picture);
    snappy::record(&format!("load: typing {what}, key to picture p95"), &[picture95]);
    snappy::record(&format!("load: typing {what}, key to picture p99"), &[picture99]);
    let ticks = ticks(run);
    snappy_scroll::record_ticks(&format!("load: typing {what}"), ticks);
    run.said(format!(
        "key to picture p95 {:.1} ms, p99 {:.1} ms, main thread p95 {:.2} ms, {}",
        ms(picture95),
        ms(picture99),
        ms(main95),
        snappy_scroll::said(ticks)
    ));
    let timed = snappy::timed_run();
    let counted = samples.len() == KEYS && grew >= KEYS / 2;
    check(
        names.typing_main,
        counted
            && (!timed
                || (main95 <= EDIT_P95
                    && main50
                        < if phase == Phase::Loaded {
                            LOADED_KEY_MEDIAN
                        } else {
                            KEY_MEDIAN
                        })),
        format!(
            "{} keys, the text grew by {grew}; main thread median {:.2} ms{}, p95 {:.2} ms{}{}; {}",
            samples.len(),
            ms(main50),
            run.compared(phase, "typing main median", main50),
            ms(main95),
            run.compared(phase, "typing main p95", main95),
            if timed { "" } else { ", which only a timed run holds to" },
            snappy_scroll::said(ticks),
        ),
    );
    check(
        names.typing_picture,
        counted && (!timed || (picture95 <= PICTURE_P95 && picture99 <= PICTURE_P99)),
        format!(
            "key to picture median {:.1} ms{}, p95 {:.1} ms{}, p99 {:.1} ms{}",
            ms(picture50),
            run.compared(phase, "typing picture median", picture50),
            ms(picture95),
            run.compared(phase, "typing picture p95", picture95),
            ms(picture99),
            run.compared(phase, "typing picture p99", picture99),
        ),
    );
    snappy::measured(names.typing_held, &format!("typing {what}"));
}

/// Switches `SWITCHES` times between the window tab of the typed file and that of the other file, both loaded.
pub(super) fn switching(run: Rc<Run>, phase: Phase, then: impl FnOnce() + 'static) {
    snappy::measure();
    let _ = ticks(&run);
    let switcher = run.clone();
    let step = move |at: usize| {
        if let Some(controller) = switcher.controller() {
            let id = if at.is_multiple_of(2) {
                switcher.other
            } else {
                switcher.typed
            };
            controller.tabs().select(id);
        }
    };
    act(
        SWITCHES,
        SWITCH_GAP,
        Rc::new(step),
        Box::new(move |samples| {
            report_switching(&run, phase, &samples);
            then();
        }),
    );
}

fn report_switching(run: &Run, phase: Phase, samples: &[Sample]) {
    let names = names(phase);
    let what = phase.what();
    let (main, picture) = (sorted(samples, |s| s.main), sorted(samples, |s| s.picture));
    let percentile = snappy_scroll::percentile;
    let (main95, picture50, picture95) = (
        percentile(&main, 95),
        percentile(&picture, 50),
        percentile(&picture, 95),
    );
    snappy::record(&format!("load: switching to a loaded tab {what}, main thread"), &main);
    snappy::record(
        &format!("load: switching to a loaded tab {what}, main thread p95"),
        &[main95],
    );
    snappy::record(&format!("load: switching to a loaded tab {what}, to picture"), &picture);
    snappy::record(
        &format!("load: switching to a loaded tab {what}, to picture p95"),
        &[picture95],
    );
    let ticks = ticks(run);
    snappy_scroll::record_ticks(&format!("load: switching to a loaded tab {what}"), ticks);
    run.said(format!(
        "to picture p95 {:.1} ms, main thread p95 {:.1} ms, {}",
        ms(picture95),
        ms(main95),
        snappy_scroll::said(ticks)
    ));
    let bound = snappy::appkit_budget();
    let timed = snappy::timed_run();
    check(
        names.switching,
        samples.len() == SWITCHES && (!timed || picture95 < bound),
        format!(
            "{} switches; to picture median {:.1} ms{}, p95 {:.1} ms{} (bound {} ms, the review's target of {} ms {}); \
             main thread p95 {:.1} ms{}; {}",
            samples.len(),
            ms(picture50),
            run.compared(phase, "switch picture median", picture50),
            ms(picture95),
            run.compared(phase, "switch picture p95", picture95),
            bound.as_millis(),
            SWITCH_TARGET.as_millis(),
            if picture95 <= SWITCH_TARGET { "met" } else { "missed" },
            ms(main95),
            run.compared(phase, "switch main p95", main95),
            snappy_scroll::said(ticks),
        ),
    );
    snappy::measured_within(names.switching_held, &format!("switching {what}"), bound);
}

/// A save's main thread time for ⌘S and its time until the file is written, `None` for one that never was.
type Saved = (Duration, Option<Duration>);

/// Types a key into the typed file and saves it with ⌘S, `SAVES` times.
pub(super) fn saving(run: Rc<Run>, phase: Phase, then: impl FnOnce() + 'static) {
    let Some(controller) = run.controller() else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    controller.tabs().select(run.typed);
    snappy::measure();
    save(run, phase, Vec::new(), Box::new(then));
}

fn save(run: Rc<Run>, phase: Phase, mut saves: Vec<Saved>, then: Box<dyn FnOnce()>) {
    if saves.len() == SAVES {
        report_saving(&run, phase, &saves);
        return then();
    }
    let Some(view) = run.editor() else {
        return give_up(SCENARIO, "the typed file is open");
    };
    ide_ui_editor::probe::type_text(&view, "x");
    crate::util::after_frame(move || {
        let (cpu, started) = (thread_time(), Instant::now());
        // SAFETY: `ideSave:` is the editor's action for ⌘S, which takes an optional sender and returns nothing.
        let () = unsafe { msg_send![&*view, ideSave: None::<&AnyObject>] };
        let main = thread_time().saturating_sub(cpu);
        when_saved(view, started, move |written| {
            saves.push((main, written));
            pace(SAVE_GAP, move || save(run, phase, saves, then));
        });
    });
}

/// Calls `then` with the time since `started` once the save of `view` wrote its file, or with none after the limit.
fn when_saved(view: Retained<EditorTextView>, started: Instant, then: impl FnOnce(Option<Duration>) + 'static) {
    if !ide_ui_editor::probe::writing(&view) && !view.document().is_dirty() {
        return then(Some(started.elapsed()));
    }
    if started.elapsed() > SAVE_LIMIT {
        return then(None);
    }
    pace(SAVE_POLL, move || when_saved(view, started, then));
}

fn report_saving(run: &Run, phase: Phase, saves: &[Saved]) {
    let names = names(phase);
    let what = phase.what();
    let mut main: Vec<Duration> = saves.iter().map(|(main, _)| *main).collect();
    main.sort();
    let mut written: Vec<Duration> = saves.iter().filter_map(|(_, written)| *written).collect();
    written.sort();
    let percentile = snappy_scroll::percentile;
    let (main50, written50, written_max) = (
        percentile(&main, 50),
        percentile(&written, 50),
        percentile(&written, 100),
    );
    snappy::record(&format!("load: saving {what}, main thread"), &main);
    snappy::record(&format!("load: saving {what}, until written"), &written);
    run.said(format!(
        "⌘S main thread median {:.2} ms, until written median {:.1} ms, longest {:.1} ms",
        ms(main50),
        ms(written50),
        ms(written_max)
    ));
    check(
        names.saving,
        written.len() == SAVES,
        format!(
            "{} of {SAVES} saves written; ⌘S on the main thread median {:.2} ms{}, until written median {:.1} ms{}, \
             longest {:.1} ms",
            written.len(),
            ms(main50),
            run.compared(phase, "save main median", main50),
            ms(written50),
            run.compared(phase, "save written median", written50),
            ms(written_max),
        ),
    );
    snappy::measured_within(names.saving_held, &format!("saving {what}"), SAVE_HELD);
}
