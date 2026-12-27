//! The automations of a server with when each is due next and how it last ran, kept in a file.

use std::path::PathBuf;

use ide_core::atomic_write;
use serde::{Deserialize, Serialize};
use splat_i18n::t;

use crate::wire::{AutomationList, ListedAutomation};
use crate::{Automation, LONGEST, Outcome, Run};

/// How many automations a server keeps.
const MOST: usize = 200;

/// How many characters of a run's output are kept.
const OUTPUT: usize = 16 * 1024;

/// How many characters of it the list shows.
const GLIMPSE: usize = 400;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Kept {
    automation: Automation,
    /// When it is due, in seconds since 1970; one missed while the server was down is due at once.
    due: Option<u64>,
    last: Option<Run>,
}

/// Why an automation was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotSet {
    Unnamed,
    /// It has no script or prompt, or one that is too long or of a newer version.
    Work,
    Schedule,
    TooMany,
}

impl NotSet {
    pub fn words(self) -> &'static str {
        match self {
            NotSet::Unnamed => t("Die Automation braucht einen Namen."),
            NotSet::Work => t("Das Skript oder der Prompt fehlt oder ist zu lang."),
            NotSet::Schedule => t("Diesen Zeitplan gibt es nicht."),
            NotSet::TooMany => t("Auf dem Server sind schon zu viele Automationen."),
        }
    }
}

/// The automations of a server.
#[derive(Default)]
pub struct Book {
    file: Option<PathBuf>,
    kept: Vec<Kept>,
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
    /// The automations `file` keeps, which takes every change from now on; a run the server's end cut off failed.
    pub fn open(file: PathBuf, now: u64) -> std::io::Result<Book> {
        let mut kept: Vec<Kept> = atomic_write::read_json(&file)?.unwrap_or_default();
        for last in kept.iter_mut().filter_map(|kept| kept.last.as_mut()) {
            if last.is_running() {
                let why = t("Der Server wurde währenddessen beendet.").to_owned();
                *last = last.clone().ended(now, Outcome::Failed, why);
            }
        }
        Ok(Book { file: Some(file), kept })
    }

    fn save(&self) {
        if let Some(file) = &self.file
            && let Err(why) = atomic_write::write_json(file, &self.kept)
        {
            ide_core::diag::report("keeping the automations", why);
        }
    }

    fn find(&mut self, id: &str) -> Option<&mut Kept> {
        self.kept.iter_mut().find(|kept| kept.automation.id == id)
    }

    /// The automations as a client lists them, `offset` minutes ahead of UTC.
    pub fn listed(&self, offset: i32) -> AutomationList {
        let entry = |kept: &Kept| ListedAutomation {
            automation: kept.automation.clone(),
            next: kept.due,
            last: kept.last.clone().map(|mut run| {
                run.output = tail(&run.output, GLIMPSE).to_owned();
                run
            }),
        };
        AutomationList {
            offset,
            automations: self.kept.iter().map(entry).collect(),
            agents: Vec::new(),
        }
    }

    /// The last run of `id` with all that was kept of its output.
    pub fn last(&self, id: &str) -> Option<&Run> {
        (self.kept.iter())
            .find(|kept| kept.automation.id == id)
            .and_then(|kept| kept.last.as_ref())
    }

    /// Takes `automation`, in place of the one with its id; one that is on is due from `now` on.
    pub fn set(&mut self, mut automation: Automation, now: u64) -> Result<(), NotSet> {
        automation.name = automation.name.trim().to_owned();
        // The id also names the folder of its script.
        let names_a_folder = automation.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        if automation.name.is_empty() || automation.id.is_empty() || !names_a_folder {
            return Err(NotSet::Unnamed);
        }
        let text = automation.work.text();
        if text.trim().is_empty() || text.len() > LONGEST {
            return Err(NotSet::Work);
        }
        if !automation.schedule.is_valid() {
            return Err(NotSet::Schedule);
        }
        let due = automation.on.then(|| automation.schedule.next(now)).flatten();
        let full = self.kept.len() >= MOST;
        match self.find(&automation.id) {
            Some(kept) => {
                let same = kept.automation.schedule == automation.schedule && kept.automation.on == automation.on;
                if !same {
                    kept.due = due;
                }
                kept.automation = automation;
            }
            None if full => return Err(NotSet::TooMany),
            None => self.kept.push(Kept {
                automation,
                due,
                last: None,
            }),
        }
        self.save();
        Ok(())
    }

    /// Switches `id` on, due from `now` on, or off; false where there is none.
    pub fn switch(&mut self, id: &str, on: bool, now: u64) -> bool {
        let Some(kept) = self.find(id) else { return false };
        if kept.automation.on != on {
            kept.automation.on = on;
            kept.due = on.then(|| kept.automation.schedule.next(now)).flatten();
            self.save();
        }
        true
    }

    pub fn remove(&mut self, id: &str) {
        self.kept.retain(|kept| kept.automation.id != id);
        self.save();
    }

    /// When the next one is due.
    pub fn next(&self) -> Option<u64> {
        self.kept.iter().filter_map(|kept| kept.due).min()
    }

    /// The automations due at `now`, each running from now on and due again after it; one whose last run still works
    /// waits for its next time.
    pub fn take_due(&mut self, now: u64) -> Vec<(Automation, Option<Run>)> {
        let mut begun = Vec::new();
        let mut moved = false;
        for kept in self
            .kept
            .iter_mut()
            .filter(|kept| kept.due.is_some_and(|due| due <= now))
        {
            moved = true;
            kept.due = kept.automation.schedule.next(now);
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
        (self.find(id)?.last.as_mut()).filter(|run| run.is_running() && run.started == started)
    }

    /// The agent of the run of `id` that began at `started` works in `tab`.
    pub fn works_in(&mut self, id: &str, started: u64, tab: &str) {
        if let Some(run) = self.running(id, started) {
            run.tab = Some(tab.to_owned());
            self.save();
        }
    }

    /// The run of `id` that began at `started` ended at `now`.
    pub fn end(&mut self, id: &str, (started, now): (u64, u64), outcome: Outcome, output: &str) {
        if let Some(run) = self.running(id, started) {
            *run = run.clone().ended(now, outcome, tail(output, OUTPUT).to_owned());
            self.save();
        }
    }
}

impl Kept {
    fn begin(&mut self, now: u64) -> Option<(Automation, Option<Run>)> {
        if self.last.as_ref().is_some_and(Run::is_running) {
            return None;
        }
        let before = self.last.replace(Run::started(now));
        Some((self.automation.clone(), before))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Schedule, Work};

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
        book.end("a", (1600, 2400), Outcome::Done, "ok");
        assert_eq!(
            book.last("a").map(|run| (run.outcome, run.ended)),
            Some((Outcome::Done, Some(2400)))
        );
        let (_, before) = book.begin("a", 2500).unwrap();
        assert_eq!(before.map(|run| run.output), Some("ok".into()));
        book.end("a", (1600, 2600), Outcome::Failed, "an earlier run");
        assert!(book.last("a").unwrap().is_running());
    }

    #[test]
    fn a_time_missed_while_the_server_was_down_is_made_up_once_and_a_cut_off_run_failed() {
        let dir = ide_core::testing::Scratch::new("automations-book");
        let file = dir.path().join("automations.json");
        let mut book = Book::open(file.clone(), 1000).unwrap();
        book.set(automation("a"), 1000).unwrap();
        book.set(automation("b"), 1000).unwrap();
        assert!(book.switch("b", false, 1100) && !book.switch("c", false, 1100));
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
    fn the_end_of_an_output_starts_at_a_whole_line() {
        assert_eq!(tail("one\ntwo\nthree", 8), "three");
        assert_eq!(tail("short", 8), "short");
        assert_eq!(tail("äöüäöü", 3), "üäöü");
    }
}
