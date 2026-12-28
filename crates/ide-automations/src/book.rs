//! The automations of a server with when each is due next and how it last ran, kept in a file.

use std::path::PathBuf;

use ide_core::atomic_write;
use serde::{Deserialize, Serialize};
use splat_i18n::t;

use crate::wire::{AutomationList, ListedAutomation, RunList};
use crate::{Automation, LONGEST_RUN, Need, Outcome, Run, RunOrder, Schedule};

/// How many automations a server keeps.
const MOST: usize = 200;

/// How many characters of a run's output are kept.
const OUTPUT: usize = 16 * 1024;

/// How many characters of it the list shows.
const GLIMPSE: usize = 400;

/// How many runs of an automation are kept.
const RUNS: usize = 30;

/// After how many failed runs in a row an automation is switched off.
const GIVES_UP: u32 = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Kept {
    automation: Automation,
    /// When it is due, in seconds since 1970; one missed while the server was down is due at once.
    due: Option<u64>,
    /// The only run files written before 1.0.62 hold.
    #[serde(default, skip_serializing)]
    last: Option<Run>,
    /// Its runs, the latest last.
    #[serde(default)]
    runs: Vec<Run>,
    /// How many runs in a row failed since it was last set or switched on.
    #[serde(default)]
    failed: u32,
}

/// What the file holds.
#[derive(Deserialize)]
#[serde(untagged)]
enum Stored {
    /// Written before 1.0.62.
    List(Vec<Kept>),
    Book {
        paused: bool,
        automations: Vec<Kept>,
    },
}

#[derive(Serialize)]
struct Written<'a> {
    paused: bool,
    automations: &'a [Kept],
}

/// Why an automation was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotSet {
    Unnamed,
    /// It has no script, prompt or goal, or one that is too long or of a newer version.
    Work,
    Schedule,
    /// Its single time has passed.
    Past,
    /// No run may take that long, or none could run at all.
    Duration,
    TooMany,
}

impl NotSet {
    pub fn words(self) -> &'static str {
        match self {
            NotSet::Unnamed => t("Die Automation braucht einen Namen."),
            NotSet::Work => t("Das Skript oder der Prompt fehlt oder ist zu lang."),
            NotSet::Schedule => t("Diesen Zeitplan gibt es nicht."),
            NotSet::Past => t("Dieser Termin liegt in der Vergangenheit."),
            NotSet::Duration => t("Ein Lauf darf zwischen 1 Minute und 12 Stunden dauern."),
            NotSet::TooMany => t("Auf dem Server sind schon zu viele Automationen."),
        }
    }
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ending {
    pub outcome: Outcome,
    pub output: String,
    pub need: Option<Need>,
}

impl Ending {
    fn of(outcome: Outcome, output: impl Into<String>, need: Option<Need>) -> Ending {
        Ending {
            outcome,
            output: output.into(),
            need,
        }
    }

    pub fn done(output: impl Into<String>) -> Ending {
        Ending::of(Outcome::Done, output, None)
    }

    /// Done, with something for the user to know.
    pub fn found(output: impl Into<String>) -> Ending {
        Ending::of(Outcome::Done, output, Some(Need::Finding))
    }

    pub fn failed(why: impl Into<String>) -> Ending {
        Ending::of(Outcome::Failed, why, Some(Need::Failure))
    }

    /// Not started for `why`, which the user has to change.
    pub fn skipped(why: impl Into<String>) -> Ending {
        Ending::of(Outcome::Skipped, why, Some(Need::Failure))
    }

    /// Not started for `why`, which passes by itself or already waits for the user elsewhere; no failure.
    pub fn held(why: impl Into<String>) -> Ending {
        Ending::of(Outcome::Skipped, why, None)
    }
}

/// The automations of a server.
#[derive(Default)]
pub struct Book {
    file: Option<PathBuf>,
    kept: Vec<Kept>,
    paused: bool,
}

/// The last `most` characters of `text`, from a whole line where there is one.
fn tail(text: &str, most: usize) -> &str {
    let Some((at, _)) = text.char_indices().rev().nth(most) else {
        return text;
    };
    let end = text.get(at..).unwrap_or_default();
    end.split_once('\n').map_or(end, |(_, whole)| whole)
}

impl Book {
    /// The automations `file` keeps, which takes every change from now on; a run the server's end cut off failed, but
    /// one whose orders the Software Factory takes up again goes on.
    pub fn open(file: PathBuf, now: u64) -> std::io::Result<Book> {
        Self::open_reporting(file, now, |_, _| {})
    }

    /// Reports each automation disabled during recovery once the recovered file is durable.
    pub fn open_reporting(file: PathBuf, now: u64, mut disabled: impl FnMut(&str, &str)) -> std::io::Result<Book> {
        let mut stopped = Vec::new();
        let (paused, mut kept) = match atomic_write::read_json(&file)? {
            Some(Stored::List(kept)) => (false, kept),
            Some(Stored::Book { paused, automations }) => (paused, automations),
            None => (false, Vec::new()),
        };
        let mut recovered = false;
        for kept in &mut kept {
            kept.runs.extend(kept.last.take());
            let interrupted = kept
                .runs
                .last()
                .is_some_and(|run| run.is_running() && run.orders.is_empty());
            let cut_off = |run: &&mut Run| run.is_running() && run.orders.is_empty();
            for run in kept.runs.iter_mut().filter(cut_off) {
                let why = t("Der Server wurde währenddessen beendet.").to_owned();
                *run = run.clone().ended(now, Outcome::Failed, why);
                run.need = Some(Need::Failure);
                recovered = true;
            }
            if interrupted && kept.count(Outcome::Failed, Some(Need::Failure)) {
                stopped.push((kept.automation.id.clone(), kept.automation.name.clone()));
            }
        }
        let book = Book {
            file: Some(file),
            kept,
            paused,
        };
        if recovered {
            book.write()?;
        }
        for (id, name) in stopped {
            disabled(&id, &name);
        }
        Ok(book)
    }

    fn write(&self) -> std::io::Result<()> {
        let Some(file) = &self.file else { return Ok(()) };
        atomic_write::write_json(
            file,
            &Written {
                paused: self.paused,
                automations: &self.kept,
            },
        )
    }

    fn save(&self) {
        if let Err(why) = self.write() {
            ide_core::diag::report("keeping the automations", why);
        }
    }

    fn find(&mut self, id: &str) -> Option<&mut Kept> {
        self.kept.iter_mut().find(|kept| kept.automation.id == id)
    }

    /// Whether an automation of `workspace` takes issues, switched on or not.
    pub fn takes_issues(&self, workspace: &str) -> bool {
        (self.kept.iter().map(|kept| &kept.automation)).any(|automation| {
            automation.workspace == workspace && matches!(automation.work, crate::Work::Issues { .. })
        })
    }

    /// The automations as a client lists them, `offset` minutes ahead of UTC.
    pub fn listed(&self, offset: i32) -> AutomationList {
        let entry = |kept: &Kept| ListedAutomation {
            automation: kept.automation.clone(),
            next: kept.due,
            last: kept.runs.last().map(glimpse),
            gave_up: !kept.automation.on && kept.failed >= GIVES_UP,
            needs: (kept.runs.iter().rev())
                .filter(|run| run.need.is_some())
                .map(glimpse)
                .collect(),
        };
        AutomationList {
            offset,
            automations: self.kept.iter().map(entry).collect(),
            agents: Vec::new(),
            paused: self.paused,
            orders: false,
        }
    }

    /// The kept runs of `id`, the latest first.
    pub fn runs(&self, id: &str) -> Option<RunList> {
        let kept = self.kept.iter().find(|kept| kept.automation.id == id)?;
        Some(RunList {
            runs: kept.runs.iter().rev().map(glimpse).collect(),
        })
    }

    /// The run of `id` that began at `started`, with all that was kept of its output.
    pub fn run(&self, id: &str, started: u64) -> Option<&Run> {
        let kept = self.kept.iter().find(|kept| kept.automation.id == id)?;
        kept.runs.iter().rfind(|run| run.started == started)
    }

    /// Holds every schedule, or goes on: what came due meanwhile waits for its next time, but a single time is made up.
    pub fn pause(&mut self, on: bool, now: u64) {
        if self.paused == on {
            return;
        }
        self.paused = on;
        if !on {
            for kept in &mut self.kept {
                let single = matches!(kept.automation.schedule, Schedule::Once { .. });
                if !single && kept.due.is_some_and(|due| due <= now) {
                    kept.due = kept.automation.schedule.next(now);
                }
            }
        }
        self.save();
    }

    /// The last run of `id` with all that was kept of its output.
    pub fn last(&self, id: &str) -> Option<&Run> {
        (self.kept.iter())
            .find(|kept| kept.automation.id == id)
            .and_then(|kept| kept.runs.last())
    }

    /// Takes `automation`, in place of the one with its id; one that is on is due from `now` on.
    pub fn set(&mut self, mut automation: Automation, now: u64) -> Result<(), NotSet> {
        automation.name = automation.name.trim().to_owned();
        // The id also names the folder of its script.
        let names_a_folder = automation.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        if automation.name.is_empty() || automation.id.is_empty() || !names_a_folder {
            return Err(NotSet::Unnamed);
        }
        if !automation.work.is_valid() {
            return Err(NotSet::Work);
        }
        if !automation.schedule.is_valid() {
            return Err(NotSet::Schedule);
        }
        if (automation.most_minutes).is_some_and(|minutes| !(1..=LONGEST_RUN).contains(&minutes)) {
            return Err(NotSet::Duration);
        }
        let due = automation.on.then(|| automation.schedule.next(now)).flatten();
        if automation.on && due.is_none() {
            return Err(NotSet::Past);
        }
        let full = self.kept.len() >= MOST;
        match self.find(&automation.id) {
            Some(kept) => {
                let same = kept.automation.schedule == automation.schedule && kept.automation.on == automation.on;
                if !same {
                    kept.due = due;
                }
                kept.failed = 0;
                kept.automation = automation;
            }
            None if full => return Err(NotSet::TooMany),
            None => self.kept.push(Kept {
                automation,
                due,
                last: None,
                runs: Vec::new(),
                failed: 0,
            }),
        }
        self.save();
        Ok(())
    }

    /// Switches `id` on, due from `now` on, or off; false where there is none.
    pub fn switch(&mut self, id: &str, on: bool, now: u64) -> Result<bool, NotSet> {
        let Some(kept) = self.find(id) else { return Ok(false) };
        if kept.automation.on != on {
            let due = on.then(|| kept.automation.schedule.next(now)).flatten();
            if on && due.is_none() {
                return Err(NotSet::Past);
            }
            kept.automation.on = on;
            kept.failed = 0;
            kept.due = due;
            self.save();
        }
        Ok(true)
    }

    pub fn remove(&mut self, id: &str) {
        self.kept.retain(|kept| kept.automation.id != id);
        self.save();
    }

    pub fn name(&self, id: &str) -> Option<String> {
        let kept = self.kept.iter().find(|kept| kept.automation.id == id)?;
        Some(kept.automation.name.clone())
    }

    /// When the next one is due; none while every schedule is held.
    pub fn next(&self) -> Option<u64> {
        if self.paused {
            return None;
        }
        self.kept.iter().filter_map(|kept| kept.due).min()
    }

    /// The automations due at `now`, each running from now on and due again after it; one whose last run still works
    /// waits for its next time.
    pub fn take_due(&mut self, now: u64) -> Vec<(Automation, Option<Run>)> {
        let mut begun = Vec::new();
        if self.paused {
            return begun;
        }
        let mut moved = false;
        for kept in self
            .kept
            .iter_mut()
            .filter(|kept| kept.due.is_some_and(|due| due <= now))
        {
            moved = true;
            kept.due = kept.automation.schedule.next(now);
            kept.automation.on = kept.due.is_some();
            begun.extend(kept.begin(now));
        }
        if moved {
            self.save();
        }
        begun
    }

    /// Has `id` run from `now` on, with its run before; none where there is none or it still runs.
    pub fn begin(&mut self, id: &str, now: u64) -> Option<(Automation, Option<Run>)> {
        let begun = self.find(id)?.begin(now)?;
        self.save();
        Some(begun)
    }

    /// The run of `id` that began at `started`, while it runs.
    fn running(&mut self, id: &str, started: u64) -> Option<&mut Run> {
        (self.find(id)?.runs.last_mut()).filter(|run| run.is_running() && run.started == started)
    }

    /// The agent of the run of `id` that began at `started` works in `tab`.
    pub fn works_in(&mut self, id: &str, started: u64, tab: &str) {
        if let Some(run) = self.running(id, started) {
            run.tab = Some(tab.to_owned());
            self.save();
        }
    }

    /// The run of `id` that began at `started` made `orders`.
    pub fn made(&mut self, id: &str, started: u64, orders: Vec<RunOrder>) {
        if let Some(run) = self.running(id, started) {
            run.orders = orders;
            self.save();
        }
    }

    /// The runs whose orders are not settled: the automation, its workspace and the run.
    pub fn with_orders(&self) -> Vec<(String, String, Run)> {
        let open = |run: &&Run| !run.orders.is_empty() && (run.is_running() || run.need == Some(Need::Acceptance));
        (self.kept.iter())
            .flat_map(|kept| {
                let runs = kept.runs.iter().filter(open);
                runs.map(|run| {
                    (
                        kept.automation.id.clone(),
                        kept.automation.workspace.clone(),
                        run.clone(),
                    )
                })
            })
            .collect()
    }

    /// After acceptance, surface a failed sibling even if the user deleted its order in the meantime.
    /// Only a new failure of the latest run may change the consecutive failure count.
    pub fn settle_orders(&mut self, id: &str, started: u64, failure: Option<String>) -> bool {
        let Some(kept) = self.find(id) else { return false };
        let latest = kept.runs.last().is_some_and(|run| run.started == started);
        let Some(run) = kept
            .runs
            .iter_mut()
            .rfind(|run| run.started == started && run.need == Some(Need::Acceptance))
        else {
            return false;
        };
        let new_failure = failure.is_some() && run.outcome != Outcome::Failed;
        if let Some(reason) = failure {
            run.outcome = Outcome::Failed;
            run.output = tail(&reason, OUTPUT).to_owned();
        }
        run.need = (run.outcome == Outcome::Failed).then_some(Need::Failure);
        let disabled = latest && new_failure && kept.count(Outcome::Failed, Some(Need::Failure));
        self.save();
        disabled
    }

    /// The run of `id` that began at `started` wants `need` of the user now, or nothing.
    pub fn wants(&mut self, id: &str, started: u64, need: Option<Need>) {
        let run = (self.find(id)).and_then(|kept| kept.runs.iter_mut().rfind(|run| run.started == started));
        if let Some(run) = run.filter(|run| run.need != need) {
            run.need = need;
            self.save();
        }
    }

    /// The run of `id` that began at `started` ended at `now`; whether it was one failure too many, which switched the
    /// automation off.
    pub fn end(&mut self, id: &str, (started, now): (u64, u64), ending: Ending) -> bool {
        let Some(run) = self.running(id, started) else {
            return false;
        };
        let (outcome, need) = (ending.outcome, ending.need);
        *run = run.clone().ended(now, outcome, tail(&ending.output, OUTPUT).to_owned());
        run.need = need;
        let gave_up = self.find(id).is_some_and(|kept| kept.count(outcome, need));
        self.save();
        gave_up
    }
}

impl Kept {
    fn begin(&mut self, now: u64) -> Option<(Automation, Option<Run>)> {
        if self.runs.last().is_some_and(Run::is_running) {
            return None;
        }
        let before = self.runs.last().cloned();
        self.runs.push(Run::started(now));
        let old = self.runs.len().saturating_sub(RUNS);
        self.runs.drain(..old);
        Some((self.automation.clone(), before))
    }

    /// Counts how the last run ended; whether it was one failure too many, which switches the automation off. A
    /// failure before a run that worked, or before another failure, no longer waits for the user.
    fn count(&mut self, outcome: Outcome, need: Option<Need>) -> bool {
        let fails = outcome == Outcome::Failed || need == Some(Need::Failure);
        if outcome != Outcome::Done && !fails {
            return false;
        }
        let earlier = self.runs.len().saturating_sub(1);
        for run in self.runs.iter_mut().take(earlier) {
            run.need = run.need.filter(|need| *need != Need::Failure);
        }
        if !fails {
            self.failed = 0;
            return false;
        }
        self.failed = self.failed.saturating_add(1);
        let gives_up = self.automation.on && self.failed >= GIVES_UP;
        if gives_up {
            self.automation.on = false;
            self.due = None;
        }
        gives_up
    }
}

fn glimpse(run: &Run) -> Run {
    Run {
        output: tail(&run.output, GLIMPSE).to_owned(),
        ..run.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Work;

    fn automation(id: &str) -> Automation {
        Automation {
            id: id.into(),
            name: "Backup".into(),
            workspace: "w1".into(),
            work: Work::Script {
                text: "true".into(),
                again_at_limit: false,
            },
            schedule: Schedule::Minutes { count: 10 },
            on: true,
            most_minutes: None,
        }
    }

    #[test]
    fn interrupted_runs_count_once_across_restarts() {
        let dir = ide_core::testing::Scratch::new("automation-interruptions");
        let file = dir.path().join("book.json");
        let mut book = Book::open(file.clone(), 0).unwrap();
        book.set(automation("a"), 0).unwrap();
        for n in 1..=3 {
            book.begin("a", n).unwrap();
            let mut notices = Vec::new();
            book = Book::open_reporting(file.clone(), n + 1, |id, _| notices.push(id.to_owned())).unwrap();
            assert_eq!(notices.len(), usize::from(n == 3));
            assert_eq!(book.last("a").unwrap().ended, Some(n + 1));
            book = Book::open(file.clone(), n + 2).unwrap();
            assert_eq!(u64::from(book.kept[0].failed), n);
            assert_eq!(book.next().is_none(), n == 3);
            assert_eq!(book.listed(0).automations[0].needs.len(), 1);
        }
    }

    #[test]
    fn one_that_is_due_runs_once_and_is_due_again_later() {
        let mut book = Book::default();
        book.set(automation("a"), 1000).unwrap();
        assert_eq!(book.next(), Some(1600));
        assert!(book.take_due(1599).is_empty());
        assert_eq!(book.take_due(1600).len(), 1);
        assert_eq!(book.next(), Some(2200));
        assert!(book.take_due(2200).is_empty(), "the last run still works");
        assert_eq!(book.next(), Some(2800));
        assert!(book.begin("a", 2300).is_none());
        book.end("a", (1600, 2400), Ending::done("ok"));
        assert_eq!(
            book.last("a").map(|run| (run.outcome, run.ended)),
            Some((Outcome::Done, Some(2400)))
        );
        let (_, before) = book.begin("a", 2500).unwrap();
        assert_eq!(before.map(|run| run.output), Some("ok".into()));
        book.end("a", (1600, 2600), Ending::failed("an earlier run"));
        assert!(book.last("a").unwrap().is_running());
    }

    #[test]
    fn a_time_missed_while_the_server_was_down_is_made_up_once_and_a_cut_off_run_failed() {
        let dir = ide_core::testing::Scratch::new("automations-book");
        let file = dir.path().join("automations.json");
        let mut book = Book::open(file.clone(), 1000).unwrap();
        book.set(automation("a"), 1000).unwrap();
        book.set(automation("b"), 1000).unwrap();
        assert_eq!(book.switch("b", false, 1100), Ok(true));
        assert_eq!(book.switch("c", false, 1100), Ok(false));
        book.take_due(1600);
        let mut book = Book::open(file, 90_000).unwrap();
        assert_eq!(book.last("a").map(|run| run.outcome), Some(Outcome::Failed));
        assert_eq!(
            book.take_due(90_000).len(),
            1,
            "not one for each missed time, nor one that is off"
        );
        assert_eq!(book.next(), Some(90_600));
        book.remove("a");
        assert_eq!(book.listed(60).automations.len(), 1);
    }

    #[test]
    fn a_change_of_the_text_keeps_when_it_is_due_and_nonsense_is_refused() {
        let mut book = Book::default();
        book.set(automation("a"), 1000).unwrap();
        let mut renamed = automation("a");
        renamed.name = " Nightly ".into();
        book.set(renamed, 1500).unwrap();
        let listed = book.listed(0);
        assert_eq!(listed.automations[0].next, Some(1600));
        assert_eq!(listed.automations[0].automation.name, "Nightly");
        let changed = |change: fn(&mut Automation)| {
            let mut automation = automation("a");
            change(&mut automation);
            automation
        };
        let unnamed = changed(|a| a.name = " ".into());
        assert_eq!(book.set(unnamed, 1500), Err(NotSet::Unnamed));
        assert_eq!(book.set(changed(|a| a.id = "../x".into()), 1500), Err(NotSet::Unnamed));
        assert_eq!(book.set(changed(|a| a.work = Work::Unknown), 1500), Err(NotSet::Work));
        let never = changed(|a| a.schedule = Schedule::Unknown);
        assert_eq!(book.set(never, 1500), Err(NotSet::Schedule));
    }

    #[test]
    fn a_single_time_runs_once_and_switches_itself_off() {
        let mut book = Book::default();
        let once = |time| Automation {
            schedule: Schedule::Once { time },
            ..automation("a")
        };
        assert_eq!(book.set(once(900), 1000), Err(NotSet::Past));
        book.set(once(2000), 1000).unwrap();
        book.pause(true, 1500);
        assert_eq!((book.next(), book.take_due(2100).len()), (None, 0));
        book.pause(false, 2200);
        assert_eq!(book.take_due(2200).len(), 1, "made up after the pause");
        assert!(!book.listed(0).automations[0].automation.on);
        assert_eq!(book.switch("a", true, 2300), Err(NotSet::Past));
    }

    #[test]
    fn one_that_keeps_failing_is_switched_off_until_the_user_switches_it_on() {
        let mut book = Book::default();
        book.set(automation("a"), 1000).unwrap();
        let mut run = |now, ending| {
            book.begin("a", now).unwrap();
            book.end("a", (now, now + 1), ending)
        };
        assert!(!run(1100, Ending::failed("")) && !run(1200, Ending::failed("")));
        assert!(!run(1300, Ending::done("")), "counts from the start again");
        assert!(!run(1400, Ending::failed("")) && !run(1410, Ending::skipped("")));
        assert!(!run(1415, Ending::held("")), "its order still waits");
        assert!(run(1420, Ending::failed("")));
        assert!(book.listed(0).automations[0].gave_up);
        assert_eq!(book.next(), None);
        assert_eq!(book.switch("a", true, 1500), Ok(true));
        assert!(!book.listed(0).automations[0].gave_up);
    }

    #[test]
    fn the_inbox_holds_what_a_run_wants_until_it_is_seen_or_settled() {
        let mut book = Book::default();
        book.set(automation("a"), 1000).unwrap();
        let mut run = |now, ending| {
            book.begin("a", now).unwrap();
            book.end("a", (now, now + 1), ending);
        };
        run(1100, Ending::failed("first"));
        run(1200, Ending::failed("second"));
        run(1300, Ending::found("a stale branch"));
        run(1400, Ending::done("nothing"));
        let needs = |book: &Book| -> Vec<(u64, Option<Need>)> {
            let needs = &book.listed(0).automations[0].needs;
            needs.iter().map(|run| (run.started, run.need)).collect()
        };
        assert_eq!(
            needs(&book),
            [(1300, Some(Need::Finding))],
            "what works now failed before"
        );
        book.wants("a", 1300, None);
        assert!(needs(&book).is_empty());
    }

    #[test]
    fn mixed_results_count_once_and_keep_the_error_after_acceptance() {
        let mut book = Book::default();
        book.set(automation("a"), 0).unwrap();
        for n in 1..=3 {
            book.begin("a", n).unwrap();
            let mut end = Ending::failed("failure");
            end.need = Some(Need::Acceptance);
            book.end("a", (n, n + 1), end);
            assert!(!book.settle_orders("a", n, Some("failure".into())));
            assert_eq!(book.last("a").unwrap().need, Some(Need::Failure));
            assert_eq!(u64::from(book.kept[0].failed), n);
            assert_eq!(book.next().is_none(), n == 3);
        }
    }

    #[test]
    fn a_run_with_orders_goes_on_after_the_server_ended() {
        let dir = ide_core::testing::Scratch::new("automations-orders");
        let file = dir.path().join("automations.json");
        let mut book = Book::open(file.clone(), 1000).unwrap();
        let work = Work::Issues { most: 2 };
        book.set(
            Automation {
                work,
                ..automation("a")
            },
            1000,
        )
        .unwrap();
        book.begin("a", 1100).unwrap();
        let order = RunOrder {
            id: "o1".into(),
            title: "Fix it".into(),
        };
        book.made("a", 1100, vec![order]);
        let mut book = Book::open(file, 1200).unwrap();
        assert!(book.last("a").unwrap().is_running());
        assert_eq!(book.with_orders().len(), 1);
        let accepts = Ending {
            need: Some(Need::Acceptance),
            ..Ending::done("")
        };
        book.end("a", (1100, 1300), accepts);
        assert_eq!(book.with_orders().len(), 1, "the user has not accepted it yet");
        book.wants("a", 1100, None);
        assert!(book.with_orders().is_empty());
        let too_many = Work::Issues { most: 21 };
        let too_many = Automation {
            work: too_many,
            ..automation("a")
        };
        assert_eq!(book.set(too_many, 1400), Err(NotSet::Work));
    }

    #[test]
    fn the_latest_runs_are_kept_and_an_older_file_is_read() {
        let dir = ide_core::testing::Scratch::new("automations-older");
        let file = dir.path().join("automations.json");
        let older = serde_json::json!([{
            "automation": automation("a"), "due": 5000,
            "last": Run::started(900).ended(950, Outcome::Done, "said".into()),
        }]);
        std::fs::write(&file, older.to_string()).unwrap();
        let mut book = Book::open(file.clone(), 1000).unwrap();
        assert_eq!(book.run("a", 900).map(|run| run.output.as_str()), Some("said"));
        for now in 1000..1040 {
            book.begin("a", now).unwrap();
            book.end("a", (now, now), Ending::done(""));
        }
        book.pause(true, 1100);
        let book = Book::open(file, 1200).unwrap();
        let runs = book.runs("a").unwrap().runs;
        assert_eq!((runs.len(), runs[0].started), (RUNS, 1039));
        assert!(book.listed(0).paused);
    }

    #[test]
    fn the_end_of_an_output_starts_at_a_whole_line() {
        assert_eq!(tail("one\ntwo\nthree", 8), "three");
        assert_eq!(tail("short", 8), "short");
        assert_eq!(tail("äöüäöü", 3), "üäöü");
    }
}
