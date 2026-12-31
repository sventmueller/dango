//! The automations of a server with when each is due next and how it last ran, kept in a file or on a [`Shelf`].

mod shelf;

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use splat_i18n::t;

use crate::wire::{AutomationList, ListedAutomation, RunList};
use crate::{Automation, LONGEST_RUN, LOOKS_APART, Need, Outcome, Run, RunOrder, Schedule, Sent, SentStep};

use shelf::Place;
pub use shelf::Shelf;

/// How many automations a server keeps.
const MOST: usize = 200;

/// How many characters of a run's output are kept.
const OUTPUT: usize = 16 * 1024;

/// How many characters of it the list shows.
const GLIMPSE: usize = 400;

/// How many runs of an automation are kept whole, whatever their age.
const RUNS: usize = 30;

/// How many there are at the most with the earlier ones, of which one that went well keeps only the end of its output.
const EARLIER: usize = 200;

/// How long the earlier ones are kept, in seconds.
const KEPT_FOR: u64 = 31 * 24 * 60 * 60;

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
    /// When to find out what its source has by now, which then counts as known; none once that is done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    begins: Option<u64>,
    /// Where shelves written before `Stored::Book::agreed` hold it.
    #[serde(default, skip_serializing)]
    agreed: Option<String>,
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
        #[serde(default)]
        agreed: Marks,
    },
}

/// The marks of what the user agreed to, by automation.
pub type Marks = BTreeMap<String, String>;

#[derive(Serialize)]
struct Written<'a> {
    paused: bool,
    automations: &'a [Kept],
    /// Only on a shelf, as any program of the user can change a plain file.
    #[serde(skip_serializing_if = "Option::is_none")]
    agreed: Option<&'a Marks>,
}

/// Why an automation was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotSet {
    Unnamed,
    /// It has no script, prompt or goal, or one that is too long or of a newer version.
    Work,
    Schedule,
    /// It would look for something new more often than [`LOOKS_APART`] allows.
    TooOften,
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
            NotSet::TooOften => t("Nach Neuem sieht eine Automation höchstens alle fünf Minuten."),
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

    /// Ended by the user before it was done; no failure either.
    pub fn stopped(why: impl Into<String>) -> Ending {
        Ending::of(Outcome::Stopped, why, None)
    }
}

/// The automations of a server.
#[derive(Default)]
pub struct Book {
    place: Place,
    kept: Vec<Kept>,
    paused: bool,
    agreed: Marks,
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
    pub fn open_reporting(file: PathBuf, now: u64, disabled: impl FnMut(&str, &str)) -> std::io::Result<Book> {
        Self::open_in(Place::File(file), now, disabled)
    }

    /// The automations `shelf` keeps, opened like those of a file.
    pub fn on_shelf(shelf: Box<dyn Shelf>, now: u64, disabled: impl FnMut(&str, &str)) -> std::io::Result<Book> {
        Self::open_in(Place::Shelf(shelf), now, disabled)
    }

    fn open_in(place: Place, now: u64, mut disabled: impl FnMut(&str, &str)) -> std::io::Result<Book> {
        let mut stopped = Vec::new();
        let (paused, mut kept, mut agreed) = match place.read()? {
            Some(Stored::List(kept)) => (false, kept, Marks::new()),
            Some(Stored::Book {
                paused,
                automations,
                agreed,
            }) => (paused, automations, agreed),
            None => (false, Vec::new(), Marks::new()),
        };
        for kept in &mut kept {
            if let Some(mark) = kept.agreed.take() {
                agreed.entry(kept.automation.id.clone()).or_insert(mark);
            }
        }
        if !place.keeps_marks() {
            agreed.clear();
        }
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
                let unclear = run.steps.iter().any(|step| step.sent == Sent::Unclear);
                run.need = Some(if unclear { Need::Unclear } else { Need::Failure });
                recovered = true;
            }
            if interrupted && kept.count(Outcome::Failed, Some(Need::Failure)) {
                stopped.push((kept.automation.id.clone(), kept.automation.name.clone()));
            }
        }
        let book = Book {
            place,
            kept,
            paused,
            agreed,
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
        self.place.write(&Written {
            paused: self.paused,
            automations: &self.kept,
            agreed: self.place.keeps_marks().then_some(&self.agreed),
        })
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
            waits: kept.automation.work.needs_consent() && !self.agreed.contains_key(&kept.automation.id),
            mark: None,
        };
        AutomationList {
            offset,
            automations: self.kept.iter().map(entry).collect(),
            agents: Vec::new(),
            paused: self.paused,
            orders: false,
            sessions: false,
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
        let too_often = matches!(automation.schedule, Schedule::Minutes { count } if count < LOOKS_APART);
        if automation.watches() && too_often {
            return Err(NotSet::TooOften);
        }
        if (automation.most_minutes).is_some_and(|minutes| !(1..=LONGEST_RUN).contains(&minutes)) {
            return Err(NotSet::Duration);
        }
        let due = automation.on.then(|| automation.schedule.next(now)).flatten();
        if automation.on && due.is_none() {
            return Err(NotSet::Past);
        }
        let full = self.kept.len() >= MOST;
        if self.get(&automation.id) != Some(&automation) {
            self.agreed.remove(&automation.id);
        }
        match self.find(&automation.id) {
            Some(kept) => {
                let same = kept.automation.schedule == automation.schedule && kept.automation.on == automation.on;
                if !same {
                    kept.due = due;
                }
                kept.failed = 0;
                if kept.automation != automation {
                    kept.begins = None;
                }
                kept.automation = automation;
            }
            None if full => return Err(NotSet::TooMany),
            None => self.kept.push(Kept {
                automation,
                due,
                last: None,
                runs: Vec::new(),
                failed: 0,
                begins: None,
                agreed: None,
            }),
        }
        self.save();
        Ok(())
    }

    /// Keeps that the user agreed to `id` as `mark` stands for it; one that waits for something new looks from `now` on.
    pub fn agree(&mut self, id: &str, mark: String, now: u64) {
        if self.get(id).is_some() {
            self.agreed.insert(id.to_owned(), mark);
            self.look_soon(id, now);
            self.save();
        }
    }

    /// Forgets the agreement to `id`, as something it uses is no longer what the user saw.
    pub fn disagree(&mut self, id: &str) {
        if self.agreed.remove(id).is_some() {
            self.save();
        }
    }

    /// The mark of what the user agreed to of `id`.
    pub fn agreed(&self, id: &str) -> Option<&str> {
        self.agreed.get(id).map(String::as_str)
    }

    /// The marks of all the user agreed to, for whoever keeps those of a book in a plain file.
    pub fn marks(&self) -> &Marks {
        &self.agreed
    }

    /// Takes up the `marks` kept elsewhere since before the book was opened.
    pub fn remember(&mut self, marks: Marks) {
        for (id, mark) in marks {
            if self.get(&id).is_some() {
                self.agreed.entry(id).or_insert(mark);
            }
        }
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
            kept.begins = None;
            self.look_soon(id, now);
            self.save();
        }
        Ok(true)
    }

    pub fn remove(&mut self, id: &str) {
        self.kept.retain(|kept| kept.automation.id != id);
        self.agreed.remove(id);
        self.save();
    }

    pub fn get(&self, id: &str) -> Option<&Automation> {
        let kept = self.kept.iter().find(|kept| kept.automation.id == id)?;
        Some(&kept.automation)
    }

    pub fn name(&self, id: &str) -> Option<String> {
        let kept = self.kept.iter().find(|kept| kept.automation.id == id)?;
        Some(kept.automation.name.clone())
    }

    /// When there is something to do next; while every schedule is held, only to find out what a source has by now.
    pub fn next(&self) -> Option<u64> {
        let begins = self.kept.iter().filter(|kept| self.is_agreed(kept));
        let begins = begins.filter_map(|kept| kept.begins).min();
        if self.paused {
            return begins;
        }
        self.kept.iter().filter_map(|kept| kept.due).chain(begins).min()
    }

    fn is_agreed(&self, kept: &Kept) -> bool {
        self.agreed.contains_key(&kept.automation.id)
    }

    /// The automations whose source has to be asked at `now` for what it has already, whatever their schedule says;
    /// each again later until [`Self::has_begun`].
    pub fn take_beginnings(&mut self, now: u64) -> Vec<Automation> {
        let agreed = &self.agreed;
        let is_due = |kept: &&mut Kept| {
            agreed.contains_key(&kept.automation.id) && kept.begins.is_some_and(|begins| begins <= now)
        };
        let mut found = Vec::new();
        for kept in self.kept.iter_mut().filter(is_due) {
            kept.begins = Some(now + u64::from(LOOKS_APART) * 60);
            found.push(kept.automation.clone());
        }
        found
    }

    /// What the source of `automation` had already is known now.
    pub fn has_begun(&mut self, automation: &Automation) {
        if let Some(kept) = (self.find(&automation.id)).filter(|kept| kept.automation == *automation) {
            kept.begins = None;
            self.save();
        }
    }

    /// Has one that waits for something new find out soon what is there now, which counts as known from then on. Only one
    /// that looks every few minutes does so by its schedule, as a look may start a run.
    fn look_soon(&mut self, id: &str, now: u64) {
        let (paused, agreed) = (self.paused, self.agreed.contains_key(id));
        let Some(kept) = self.find(id) else { return };
        if !agreed || !kept.automation.on || !kept.automation.watches() {
            return;
        }
        if matches!(kept.automation.schedule, Schedule::Minutes { .. }) && !paused {
            kept.due = Some(now);
        } else {
            kept.begins = Some(now);
        }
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
            .filter(|kept| !kept.automation.watches() && kept.due.is_some_and(|due| due <= now))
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

    /// The automations that look for something new at `now`, each again after it; one that runs or waits for the user's
    /// agreement does not look.
    pub fn take_looks(&mut self, now: u64) -> Vec<Automation> {
        let mut looks = Vec::new();
        if self.paused {
            return looks;
        }
        let is_due = |kept: &&mut Kept| kept.automation.watches() && kept.due.is_some_and(|due| due <= now);
        let mut moved = false;
        for kept in self.kept.iter_mut().filter(is_due) {
            moved = true;
            kept.due = kept.automation.schedule.next(now);
            kept.automation.on = kept.due.is_some();
            if self.agreed.contains_key(&kept.automation.id) && !kept.runs.last().is_some_and(Run::is_running) {
                looks.push(kept.automation.clone());
            }
        }
        if moved {
            self.save();
        }
        looks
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

    /// The run of `id` that began at `started` is a trial.
    pub fn is_trial(&mut self, id: &str, started: u64) {
        if let Some(run) = self.running(id, started) {
            run.trial = true;
            self.save();
        }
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

    /// Keeps step `at` of the run of `id` that began at `started`; false where that is not on the disk, so nothing may be
    /// sent yet.
    pub fn sent(&mut self, id: &str, started: u64, (at, step): (usize, SentStep)) -> bool {
        let Some(run) = self.running(id, started) else {
            return false;
        };
        match run.steps.get_mut(at) {
            Some(kept) => *kept = step,
            None => run.steps.push(step),
        }
        self.write().is_ok()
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
        run.held = outcome == Outcome::Skipped && need.is_none();
        let gave_up = self.find(id).is_some_and(|kept| {
            let gave_up = kept.count(outcome, need);
            kept.wait_longer(now);
            gave_up
        });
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
        self.forget_earlier(now);
        Some((self.automation.clone(), before))
    }

    fn forget_earlier(&mut self, now: u64) {
        self.runs.drain(..self.runs.len().saturating_sub(EARLIER));
        let earlier = self.runs.len().saturating_sub(RUNS);
        let old = (self.runs.iter().take(earlier))
            .take_while(|run| run.started.saturating_add(KEPT_FOR) < now)
            .count();
        self.runs.drain(..old);
        for run in self.runs.iter_mut().take(earlier - old).filter(|run| !run.fails()) {
            if run.output.len() > GLIMPSE {
                run.output = tail(&run.output, GLIMPSE).to_owned();
            }
        }
    }

    /// Puts the next look off after a failure, or a service that is down for minutes would use up every attempt.
    fn wait_longer(&mut self, now: u64) {
        let wait = match self.failed {
            0 => return,
            1 => 3600,
            _ => 6 * 3600,
        };
        if self.automation.watches() {
            self.due = self.due.map(|due| due.max(now.saturating_add(wait)));
        }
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
            self.begins = None;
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
mod tests;
