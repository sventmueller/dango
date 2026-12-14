//! Input and background side by side (E331): what each background source got through alone and during each kind of
//! input under load, beside that input's time to picture and missed ticks, and what the updates that wait for input
//! went through; every source has to move during every kind of input, as the updates may wait but never starve.

use std::rc::Rc;
use std::time::Duration;

use ide_core::defer::Stats;

use super::{Mark, Phase, Run, check, mark, pace, record_value};

/// How long the background runs alone, without input, for the rates it reaches by itself.
const ALONE: Duration = Duration::from_secs(3);

/// What the background sources got through per second.
#[derive(Debug, Clone, Copy)]
pub(super) struct Rates {
    lines: f64,
    kilobytes: f64,
    sets: f64,
}

impl Rates {
    /// From `from` to `to`.
    fn between(from: Mark, to: Mark) -> Rates {
        let seconds = to.at.duration_since(from.at).as_secs_f64().max(f64::EPSILON);
        Rates {
            lines: to.line.saturating_sub(from.line) as f64 / seconds,
            kilobytes: to.answer.saturating_sub(from.answer) as f64 / 1024.0 / seconds,
            sets: to.applied.saturating_sub(from.applied) as f64 / seconds,
        }
    }

    fn moved(self) -> bool {
        self.lines > 0.0 && self.kilobytes > 0.0 && self.sets > 0.0
    }

    fn record(self, what: &str) {
        record_value(&format!("load: {what}, terminal output"), "lines/s", false, self.lines);
        record_value(
            &format!("load: {what}, AI answer streamed"),
            "KB/s",
            false,
            self.kilobytes,
        );
        record_value(
            &format!("load: {what}, diagnostics applied"),
            "sets/s",
            false,
            self.sets,
        );
    }
}

impl std::fmt::Display for Rates {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "terminal {:.0} lines/s, answer {:.1} KB/s, diagnostics {:.1} sets/s",
            self.lines, self.kilobytes, self.sets
        )
    }
}

/// One kind of input under load: its figures, and what the background and the waiting updates did meanwhile.
pub(super) struct Section {
    what: &'static str,
    input: String,
    rates: Rates,
    deferred: Stats,
}

/// Measures the background alone for `ALONE`, then calls `then`.
pub(super) fn alone(run: Rc<Run>, then: impl FnOnce(Rc<Run>) + 'static) {
    let from = mark(&run);
    pace(ALONE, move || {
        let rates = Rates::between(from, mark(&run));
        rates.record("background alone");
        run.together.alone.set(Some(rates));
        then(run);
    });
}

/// A kind of input begins: what the background stands at now.
pub(super) fn begin(run: &Run) {
    run.together.from.set(Some((mark(run), deferred(run))));
}

/// The kind of input `what` of `phase` ended: under load, what the background got through meanwhile is kept beside
/// the input's figures, and the next kind begins.
pub(super) fn end(run: &Run, phase: Phase, what: &'static str) {
    let input = run.together.input.take();
    if phase == Phase::Loaded
        && let Some((from, stats)) = run.together.from.get()
    {
        let rates = Rates::between(from, mark(run));
        rates.record(&format!("{what} under load"));
        let now = deferred(run);
        run.together.sections.borrow_mut().push(Section {
            what,
            input,
            rates,
            deferred: Stats {
                run: now.run.saturating_sub(stats.run),
                replaced: now.replaced.saturating_sub(stats.replaced),
                yielded: now.yielded.saturating_sub(stats.yielded),
                longest: now.longest,
            },
        });
    }
    begin(run);
}

/// Reports every kind of input under load beside the background's rates alone and meanwhile.
pub(super) fn report(run: &Run) {
    let sections = run.together.sections.borrow();
    let alone = run.together.alone.get();
    let longest = deferred(run).longest;
    record_value(
        "load: under load, longest wait of an update for input",
        "ms",
        true,
        longest.as_secs_f64() * 1000.0,
    );
    let told: Vec<String> = sections
        .iter()
        .map(|section| {
            format!(
                "{}: {}; {}; {} updates run, {} replaced by a newer one, {} turns yielded to input",
                section.what,
                section.input,
                section.rates,
                section.deferred.run,
                section.deferred.replaced,
                section.deferred.yielded
            )
        })
        .collect();
    check(
        "snappy-load: under load input goes first and every background source keeps moving during every input",
        sections.len() == 3 && sections.iter().all(|section| section.rates.moved()),
        format!(
            "alone {}; {}; the longest an update waited {} ms",
            alone.map_or_else(|| "unread".to_string(), |rates| rates.to_string()),
            told.join("; "),
            longest.as_millis()
        ),
    );
}

fn deferred(run: &Run) -> Stats {
    run.controller()
        .map(|controller| controller.context().deferred().stats())
        .unwrap_or_default()
}
