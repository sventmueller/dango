//! One answer of the central agent after the other (docs/phase-43.md, E624, E630): each is asked anew with what the
//! server keeps, so nothing depends on an agent's own session. At night it begins anew with a summary.

use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_central::prompt::{self, Before};
use ide_central::wire::{Operator, Said, Spent};
use ide_wire::{Refusal, refusal};
use splat_i18n::t;

use super::kept::{self, Halt, Run, during};
use super::operator::{self, Hears, Told};
use super::tools::CentralTools;
use super::{attached, gather, reading, work};
use crate::automation_book::now;
use crate::hub::Hub;
use crate::tools::for_central;

/// How often a client is told of more of an answer that is being written.
const SHOWN: Duration = Duration::from_millis(700);
/// How often what is too old is looked for, in seconds.
const PRUNE: u64 = 60 * 60;
/// How long after a summary that failed the next is tried, in seconds.
const AGAIN: u64 = 30 * 60;

/// Who answers, as far as somebody does now.
pub(super) fn chosen(hub: &Hub) -> Result<Option<Operator>, Refusal> {
    let is_on = hub.central().is_on();
    let operator = kept::with(hub, |kept| Ok(kept.sources.chosen().operator.clone()))?;
    Ok(operator.filter(|_| is_on))
}

/// Why nobody can answer now.
pub(super) fn is_ready(hub: &Hub) -> Result<(), Refusal> {
    if !hub.central().is_on() {
        return Err(Refusal::coded(refusal::FAILED, t("Die Zentrale ist ausgeschaltet.")));
    }
    let why = t("Wähle zuerst, welcher Agent mit welchem Modell in der Zentrale antwortet.");
    let operator = chosen(hub)?;
    (operator.map(drop)).ok_or_else(|| Refusal::coded(refusal::FAILED, why))
}

/// Has the agent answer what waits for it, unless it is at it.
pub(super) fn rouse(hub: &Arc<Hub>) {
    begin(hub, false);
}

fn begin(hub: &Arc<Hub>, anew: bool) {
    let hand = match hub.central().enter() {
        Ok(hand) => hand,
        Err(why) => return ide_core::diag::report("rousing the central agent", why.reason),
    };
    let _admitted = hub.enter();
    let name = chosen(hub).unwrap_or_else(|why| {
        ide_core::diag::report("who answers as the central agent", why.reason);
        None
    });
    let name = name.map_or_else(|| t("Eigener Agent").to_owned(), |operator| operator::name(&operator));
    let Some(run) = hub.central().talking.begin(name) else {
        return;
    };
    let of = Arc::clone(hub);
    ide_core::thread::detach_or_run("server-central-turn", move || {
        go(&of, &run, anew);
        drop(hand);
    });
}

/// Answers until nothing waits any more.
fn go(hub: &Arc<Hub>, run: &Run, anew: bool) {
    stir(hub);
    // Asked before the summary, so that what comes while that is written still gets its answer.
    if anew {
        match during(hub, run, |kept| Ok(kept.history.answered())) {
            Ok(answered) => begin_anew(hub, run, answered),
            Err(Halt::Failed(why)) => ide_core::diag::report("beginning the central conversation anew", why),
            Err(Halt::Stopped) => {}
        }
    }
    let mut heard = 0;
    while let Some(asked) = next(hub, run, heard) {
        heard = asked;
        match answer(hub, run, &mut heard) {
            Ok(()) => {}
            Err(Halt::Stopped) => break,
            Err(Halt::Failed(text)) => {
                let noted = during(hub, run, |kept| kept.history.add(Said::Notice { text }, now()));
                if let Err(Halt::Failed(why)) = noted {
                    ide_core::diag::report("noting why the central agent gave no answer", why);
                    break;
                }
            }
        }
        if matches!(kept::with(hub, |kept| Ok(kept.history.is_overdue(now()))), Ok(true)) {
            begin_anew(hub, run, heard);
        }
    }
    let mut running = hub.central().talking.running();
    if hub.central().talking.is_latest(run) {
        *running = None;
    }
    drop(running);
    stir(hub);
}

fn stir(hub: &Hub) {
    let stirred = kept::with(hub, |kept| {
        kept.history.stir();
        Ok(())
    });
    if let Err(why) = stirred {
        ide_core::diag::report("telling of the central agent", why.reason);
    }
}

/// What waits for an answer after the entry `heard`, the last one the agent had before it; ends the run where nothing
/// does, so that what is said right after begins the next.
fn next(hub: &Hub, run: &Run, heard: u64) -> Option<u64> {
    let mut running = hub.central().talking.running();
    let asked = during(hub, run, |kept| {
        let history = &kept.history;
        let last = history.last_asked().filter(|id| *id > heard);
        Ok(last.filter(|_| heard > 0 || history.is_unanswered()))
    });
    let asked = match asked {
        Ok(asked) => asked,
        Err(Halt::Stopped) => None,
        Err(Halt::Failed(why)) => {
            ide_core::diag::report("what waits for the central agent", why);
            None
        }
    };
    if asked.is_none() && hub.central().talking.is_latest(run) {
        *running = None;
    }
    asked
}

/// Writes what the model says into the conversation as it comes.
struct Writing<'a> {
    hub: &'a Hub,
    run: &'a Run,
    name: String,
    text: String,
    entry: Option<u64>,
    shown: Instant,
    /// Whether it said anything at all.
    spoke: bool,
}

impl Writing<'_> {
    fn said(&self, writes: bool) -> Said {
        Said::Agent {
            text: self.text.trim().to_owned(),
            agent: self.name.clone(),
            writes,
        }
    }

    /// Puts down all of the message it wrote.
    fn close(&mut self) -> Result<(), Halt> {
        let said = self.said(false);
        let is_empty = self.text.trim().is_empty();
        self.text.clear();
        let Some(id) = self.entry.take() else { return Ok(()) };
        if is_empty {
            return Ok(());
        }
        during(self.hub, self.run, |kept| kept.history.change(id, |kept| *kept = said)).map(drop)
    }
}

impl Hears for Writing<'_> {
    fn more(&mut self, text: &str) {
        self.text.push_str(text);
        if self.text.trim().is_empty() {
            return;
        }
        self.spoke = true;
        // Whether it goes on is asked where the message ends.
        match self.entry {
            None => {
                let said = self.said(true);
                self.entry = match during(self.hub, self.run, |kept| kept.history.add(said, now())) {
                    Ok(entry) => Some(entry),
                    Err(Halt::Stopped) => None,
                    Err(Halt::Failed(why)) => {
                        ide_core::diag::report("writing what the central agent says", why);
                        None
                    }
                };
                self.shown = Instant::now();
            }
            Some(id) if self.shown.elapsed() >= SHOWN => {
                let text = self.text.clone();
                drop(during(self.hub, self.run, |kept| {
                    kept.history.show(id, &text);
                    Ok(())
                }));
                self.shown = Instant::now();
            }
            Some(_) => {}
        }
    }

    fn ended(&mut self, spent: Spent) -> Result<(), Halt> {
        self.close()?;
        during(self.hub, self.run, |kept| kept.history.spend(spent))
    }
}

/// What the model is told, whose content it holds being noted first, and the last entry it is to answer with that.
fn told(hub: &Hub, run: &Run) -> Result<(Told, Option<u64>), Halt> {
    work::follow(hub);
    let overview = gather::overview(hub)?;
    let (overview, marks) = reading::overview_of(hub, &overview);
    let tasks = during(hub, run, |kept| {
        let entries = kept.history.before_it();
        let threads = entries.into_iter().filter_map(|entry| match entry.said {
            Said::Task(task) => Some(task.thread),
            _ => None,
        });
        Ok(threads.collect::<Vec<String>>())
    })?;
    let marks = marks.with(reading::marks_of(hub, tasks.iter().map(String::as_str)));
    let (system, entries, last) = during(hub, run, |kept| {
        kept.history.mark(marks.with(kept.memory.marks()))?;
        let before = Before {
            instructions: kept.memory.instructions(),
            notes: kept.memory.confirmed().collect(),
            summary: kept.history.summary(),
            overview: &overview,
            now: &for_central::moment(now()),
        };
        let history = &kept.history;
        Ok((prompt::system(&before), history.before_it(), history.last_asked()))
    })?;
    let talk = prompt::talk(&work::readable(hub, entries)?);
    Ok((Told { system, talk }, last))
}

/// Has the agent answer; `heard` is the last entry it had before it then.
fn answer(hub: &Arc<Hub>, run: &Run, heard: &mut u64) -> Result<(), Halt> {
    is_ready(hub)?;
    let operator = chosen(hub)?.ok_or(Halt::Stopped)?;
    let engine = operator::engine(hub, &operator)?;
    let (told, last) = told(hub, run)?;
    *heard = last.unwrap_or(*heard);
    let mut writing = Writing {
        hub,
        run,
        name: operator::name(&operator),
        text: String::new(),
        entry: None,
        shown: Instant::now(),
        spoke: false,
    };
    let tools = Arc::new(CentralTools::new(Arc::downgrade(hub), run.clone()));
    let done = engine.ask(&told, Some(tools), &run.cancel, &mut writing);
    let closed = writing.close();
    done.and(closed)?;
    if writing.spoke {
        return Ok(());
    }
    Err(Halt::Failed(t("Der Agent endete ohne Antwort.").to_owned()))
}

/// Keeps the words of a model for the server alone.
#[derive(Default)]
struct Summing {
    text: String,
    spent: Spent,
}

impl Hears for Summing {
    fn more(&mut self, text: &str) {
        self.text.push_str(text);
    }

    fn ended(&mut self, spent: Spent) -> Result<(), Halt> {
        self.spent.add(spent);
        Ok(())
    }
}

/// Begins the conversation anew inside, where the user still sees all of it. What was said after the entry `heard`
/// waits for its answer then. Where no summary comes it tries again later, and in the end goes on without: what is open
/// stands in the overview.
fn begin_anew(hub: &Hub, run: &Run, heard: u64) {
    let (summary, spent) = match sum_up(hub, run) {
        Ok(summed) => summed,
        Err(Halt::Stopped) => return,
        Err(Halt::Failed(why)) => {
            ide_core::diag::report("summing the central conversation up", why);
            let waits = during(hub, run, |kept| {
                kept.rests = now() + AGAIN;
                Ok(!kept.history.is_overdue(now()))
            });
            if waits.unwrap_or(true) {
                return;
            }
            Default::default()
        }
    };
    let begun = during(hub, run, |kept| {
        let notes = kept.memory.marks();
        (kept.history).begin((prompt::summary(&summary), notes), heard, now())?;
        kept.history.spend(spent)
    });
    if let Err(Halt::Failed(why)) = begun {
        ide_core::diag::report("beginning the central conversation anew", why);
    }
}

fn sum_up(hub: &Hub, run: &Run) -> Result<(String, Spent), Halt> {
    let Some(operator) = chosen(hub)? else {
        return Ok(Default::default());
    };
    let engine = operator::engine(hub, &operator)?;
    let (before, entries) = during(hub, run, |kept| {
        let summary = kept.history.summary();
        let before = if summary.is_empty() {
            String::new()
        } else {
            format!("# Your last summary\n\n{summary}\n\n")
        };
        Ok((before, kept.history.before_it()))
    })?;
    let told = Told {
        system: prompt::SUM_UP.to_owned(),
        talk: before + &prompt::told(&work::readable(hub, entries)?),
    };
    let mut summing = Summing::default();
    engine.ask(&told, None, &run.cancel, &mut summing)?;
    Ok((summing.text, summing.spent))
}

/// Looks whether a night passed, and drops what is older than the user keeps it; often called, and quick where there is
/// nothing to do.
pub(super) fn look(hub: &Arc<Hub>) {
    if !hub.central().is_active() {
        return;
    }
    let seconds = now();
    let looked = kept::where_any(hub, |kept| {
        if kept.pruned + PRUNE <= seconds {
            let days = kept.sources.chosen().days;
            kept.history.prune(days, seconds)?;
            if let Err(why) = attached::sweep(hub, kept) {
                ide_core::diag::report("dropping copies of attached files", why);
            }
            if let Err(why) = kept.memory.prune(seconds) {
                ide_core::diag::report("dropping old notes", super::memory::unkept(&why));
            }
            kept.pruned = seconds;
        }
        Ok(kept.history.is_due(seconds) && kept.rests <= seconds)
    });
    if looked == Some(true) {
        begin(hub, true);
    }
}

/// Begins anew as after a night.
#[cfg(test)]
pub(super) fn begin_for_test(hub: &Arc<Hub>) {
    begin(hub, true);
}
