//! What a server on another machine keeps for the user, its automations and accounts, as their window words it, and an
//! automation as its sheet edits it (E574, E575).

use ide_accounts::wire as accounts;
use ide_automations::wire::ListedAutomation;
use ide_automations::{Automation, Moment, Outcome, Run, Schedule, Weekday, Work};
use splat_i18n::{t, tf};

/// What the window asks of the server.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    Accounts(accounts::Call),
    Automations(ide_automations::wire::Call),
}

/// What the server answers.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Accounts(accounts::AccountList),
    Added(accounts::Added),
    Automations(ide_automations::wire::AutomationList),
    Run(Run),
}

/// What a server offers to keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Offers {
    pub accounts: bool,
    pub automations: bool,
}

impl Offers {
    pub fn any(self) -> bool {
        self.accounts || self.automations
    }
}

/// A workspace of the server an automation can run in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub id: String,
    pub name: String,
}

/// How a time and the days of the week read for the user.
pub struct Words<'a> {
    /// Seconds since 1970 as a time on this Mac.
    pub time: &'a dyn Fn(u64) -> String,
    /// The days' short names, Monday first.
    pub days: &'a [String],
}

/// `offset` minutes ahead of UTC, such as `UTC+02:00`.
pub fn zone(offset: i32) -> String {
    let sign = if offset < 0 { '-' } else { '+' };
    let minutes = offset.unsigned_abs();
    format!("UTC{sign}{:02}:{:02}", minutes / 60, minutes % 60)
}

fn clock(at: Moment) -> String {
    format!("{:02}:{:02}", at.hour(), at.minute())
}

/// When `schedule` is due, in the server's time.
pub fn schedule(schedule: &Schedule, days: &[String]) -> String {
    match schedule {
        Schedule::Minutes { count } => tf("Alle {} Minuten", &[&count.to_string()]),
        Schedule::Day { at, days: on } if on.is_empty() || on.len() == Weekday::ALL.len() => {
            tf("Täglich um {}", &[&clock(*at)])
        }
        Schedule::Day { at, days: on } => {
            let named = Weekday::ALL.iter().zip(days).filter(|(day, _)| on.contains(day));
            let named: Vec<&str> = named.map(|(_, name)| name.as_str()).collect();
            tf("{} um {}", &[&named.join(", "), &clock(*at)])
        }
        Schedule::Month { day, at } => tf("Monatlich am {}. um {}", &[&day.to_string(), &clock(*at)]),
        Schedule::Unknown => t("Zeitplan einer neueren Version").to_owned(),
    }
}

/// How `run` went, with the reason of one that failed.
fn went(run: &Run, words: &Words) -> String {
    let outcome = match run.outcome {
        Outcome::Running => return tf("Läuft seit {}", &[&(words.time)(run.started)]),
        Outcome::Done => t("Fertig"),
        Outcome::Failed | Outcome::Unknown => t("Fehlgeschlagen"),
        Outcome::Skipped => t("Nicht gestartet"),
    };
    let last = tf(
        "Zuletzt {}: {}",
        &[&(words.time)(run.ended.unwrap_or(run.started)), outcome],
    );
    let why = run.output.lines().rfind(|line| !line.trim().is_empty());
    match why.filter(|_| run.outcome != Outcome::Done) {
        Some(why) => format!("{last} – {}", why.trim()),
        None => last,
    }
}

/// What stands under the name of `entry` in the overview.
pub fn detail(entry: &ListedAutomation, places: &[Place], words: &Words) -> String {
    let automation = &entry.automation;
    let place = places.iter().find(|place| place.id == automation.workspace);
    let place = place.map_or(t("Arbeitsbereich entfernt"), |place| &place.name);
    let kind = match automation.work {
        Work::Script { .. } => t("Skript"),
        Work::Prompt { .. } => t("Prompt"),
        Work::Unknown => t("Einer neueren Version"),
    };
    let mut lines = vec![format!(
        "{kind} · {place} · {}",
        schedule(&automation.schedule, words.days)
    )];
    if let Some(next) = entry.next.filter(|_| automation.on) {
        lines.push(tf("Nächster Lauf: {}", &[&(words.time)(next)]));
    }
    lines.extend(entry.last.as_ref().map(|run| went(run, words)));
    lines.join("\n")
}

/// What stands under the name of `account`, `active` being the one new sessions run with.
pub fn account_detail(account: &accounts::ListedAccount, active: bool, words: &Words) -> Option<String> {
    let waits = account
        .waits_until
        .map(|until| tf("Limit erreicht bis {}", &[&(words.time)(until)]));
    let active = active.then(|| t("Neue Sitzungen arbeiten damit").to_owned());
    let lines: Vec<String> = active.into_iter().chain(waits).collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// The kinds of schedule the sheet offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Every {
    Minutes,
    Day,
    Month,
}

impl Every {
    pub const ALL: [Every; 3] = [Every::Day, Every::Month, Every::Minutes];

    pub fn words(self) -> &'static str {
        match self {
            Every::Minutes => t("In festem Abstand"),
            Every::Day => t("An Wochentagen"),
            Every::Month => t("Monatlich"),
        }
    }
}

/// An automation as its sheet shows it, with what every kind of work and schedule keeps while the user switches
/// between them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub id: String,
    pub on: bool,
    pub name: String,
    pub workspace: String,
    pub prompts: bool,
    pub agent: String,
    pub mode: Option<String>,
    pub again_at_limit: bool,
    pub text: String,
    pub every: Every,
    /// The minutes between two runs, as typed.
    pub minutes: String,
    pub at: Moment,
    pub days: Vec<Weekday>,
    pub day: u8,
}

impl Draft {
    /// A new automation under `id` in `workspace`, whose prompts go to `agent`.
    pub fn new(id: String, workspace: String, agent: String) -> Draft {
        Draft {
            id,
            on: true,
            name: String::new(),
            workspace,
            prompts: false,
            agent,
            mode: None,
            again_at_limit: false,
            text: String::new(),
            every: Every::Day,
            minutes: "60".to_owned(),
            at: Moment::of(8, 0),
            days: Weekday::ALL.to_vec(),
            day: 1,
        }
    }

    /// `automation` to edit, `agent` being the one of a script turned into a prompt; none for one of a newer version.
    pub fn of(automation: &Automation, agent: String) -> Option<Draft> {
        let mut draft = Draft {
            on: automation.on,
            name: automation.name.clone(),
            text: automation.work.text().to_owned(),
            ..Draft::new(automation.id.clone(), automation.workspace.clone(), agent)
        };
        match &automation.work {
            Work::Script { again_at_limit, .. } => draft.again_at_limit = *again_at_limit,
            Work::Prompt { agent, mode, .. } => {
                draft.prompts = true;
                draft.agent.clone_from(agent);
                draft.mode.clone_from(mode);
            }
            Work::Unknown => return None,
        }
        match &automation.schedule {
            Schedule::Minutes { count } => {
                draft.every = Every::Minutes;
                draft.minutes = count.to_string();
            }
            Schedule::Day { at, days } => {
                draft.at = *at;
                if !days.is_empty() {
                    draft.days.clone_from(days);
                }
            }
            Schedule::Month { day, at } => {
                draft.every = Every::Month;
                draft.day = *day;
                draft.at = *at;
            }
            Schedule::Unknown => return None,
        }
        Some(draft)
    }

    /// The automation the sheet's values make, or what is missing.
    pub fn automation(&self) -> Result<Automation, &'static str> {
        if self.name.trim().is_empty() {
            return Err(t("Die Automation braucht einen Namen."));
        }
        if self.text.trim().is_empty() {
            return Err(t("Das Skript oder der Prompt fehlt oder ist zu lang."));
        }
        let schedule = match self.every {
            Every::Minutes => Schedule::Minutes {
                count: (self.minutes.trim().parse()).map_err(|_| t("Der Abstand ist eine ganze Zahl von Minuten."))?,
            },
            Every::Day if self.days.is_empty() => return Err(t("Wähle mindestens einen Wochentag.")),
            Every::Day => Schedule::Day {
                at: self.at,
                days: if self.days.len() == Weekday::ALL.len() {
                    Vec::new()
                } else {
                    self.days.clone()
                },
            },
            Every::Month => Schedule::Month {
                day: self.day,
                at: self.at,
            },
        };
        if !schedule.is_valid() {
            return Err(t("Diesen Zeitplan gibt es nicht."));
        }
        let text = self.text.clone();
        let work = if self.prompts {
            Work::Prompt {
                agent: self.agent.clone(),
                text,
                mode: self.mode.clone().filter(|_| self.has_modes()),
            }
        } else {
            Work::Script {
                text,
                again_at_limit: self.again_at_limit,
            }
        };
        Ok(Automation {
            id: self.id.clone(),
            name: self.name.trim().to_owned(),
            workspace: self.workspace.clone(),
            work,
            schedule,
            on: self.on,
        })
    }

    /// Whether the sheet knows the modes of the chosen agent before it runs.
    pub fn has_modes(&self) -> bool {
        self.prompts && self.agent == "claude"
    }
}

/// The modes a prompt to Claude can run in, id and name.
pub fn modes() -> Vec<(String, String)> {
    ide_session::modes::claude("", false)
        .into_iter()
        .map(|mode| (mode.id, mode.label))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn days() -> Vec<String> {
        ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"].map(str::to_owned).to_vec()
    }

    fn time(seconds: u64) -> String {
        format!("t{seconds}")
    }

    fn draft() -> Draft {
        Draft {
            name: " Nightly ".into(),
            text: "make".into(),
            ..Draft::new("a-1".into(), "w".into(), "claude".into())
        }
    }

    #[test]
    fn every_schedule_reads_as_a_sentence() {
        let at = Moment::of(8, 5);
        assert_eq!(schedule(&Schedule::Minutes { count: 15 }, &days()), "Alle 15 Minuten");
        let all = Schedule::Day { at, days: Vec::new() };
        assert_eq!(schedule(&all, &days()), "Täglich um 08:05");
        let some = Schedule::Day {
            at,
            days: vec![Weekday(3), Weekday(1)],
        };
        assert_eq!(schedule(&some, &days()), "Mo, Mi um 08:05");
        assert_eq!(
            schedule(&Schedule::Month { day: 3, at }, &days()),
            "Monatlich am 3. um 08:05"
        );
        assert_eq!((zone(120), zone(-210)), ("UTC+02:00".into(), "UTC-03:30".into()));
    }

    #[test]
    fn the_overview_says_when_it_runs_and_why_it_failed() {
        let words = Words {
            time: &time,
            days: &days(),
        };
        let failed = Run::started(1).ended(2, Outcome::Failed, "one\nno disk\n\n".into());
        let mut entry = ListedAutomation {
            automation: draft().automation().unwrap(),
            next: Some(9),
            last: Some(failed),
        };
        let places = [Place {
            id: "w".into(),
            name: "dango".into(),
        }];
        assert_eq!(
            detail(&entry, &places, &words),
            "Skript · dango · Täglich um 08:00\nNächster Lauf: t9\nZuletzt t2: Fehlgeschlagen – no disk"
        );
        entry.automation.on = false;
        entry.last = Some(Run::started(4));
        assert_eq!(
            detail(&entry, &[], &words),
            "Skript · Arbeitsbereich entfernt · Täglich um 08:00\nLäuft seit t4"
        );
        entry.last = Some(Run::started(4).ended(5, Outcome::Done, "said".into()));
        assert!(
            detail(&entry, &[], &words).ends_with("Zuletzt t5: Fertig"),
            "what went well needs no words"
        );
    }

    #[test]
    fn an_account_says_whether_it_works_or_waits() {
        let words = Words { time: &time, days: &[] };
        let mut account = accounts::ListedAccount::default();
        assert_eq!(account_detail(&account, false, &words), None);
        account.waits_until = Some(7);
        assert_eq!(
            account_detail(&account, true, &words).as_deref(),
            Some("Neue Sitzungen arbeiten damit\nLimit erreicht bis t7")
        );
    }

    #[test]
    fn a_draft_makes_the_automation_it_was_read_from() {
        let agent = || "claude".to_owned();
        let script = Draft {
            again_at_limit: true,
            days: vec![Weekday(2)],
            ..draft()
        };
        let prompt = Draft {
            prompts: true,
            mode: Some("plan".into()),
            every: Every::Month,
            day: 31,
            ..draft()
        };
        let often = Draft {
            every: Every::Minutes,
            minutes: " 5 ".into(),
            on: false,
            ..draft()
        };
        for made in [script, prompt, often, draft()].map(|draft| draft.automation().unwrap()) {
            assert_eq!(made.name, "Nightly");
            let again = Draft::of(&made, agent()).unwrap();
            assert_eq!(again.automation(), Ok(made));
        }
        let unknown = Automation {
            schedule: Schedule::Unknown,
            ..draft().automation().unwrap()
        };
        assert_eq!(Draft::of(&unknown, agent()), None);
    }

    #[test]
    fn a_draft_says_what_is_missing() {
        let missing = [
            Draft {
                name: " ".into(),
                ..draft()
            },
            Draft {
                text: "\n".into(),
                ..draft()
            },
            Draft {
                days: Vec::new(),
                ..draft()
            },
            Draft {
                every: Every::Minutes,
                minutes: "often".into(),
                ..draft()
            },
            Draft {
                every: Every::Minutes,
                minutes: "0".into(),
                ..draft()
            },
        ];
        let why: Vec<&str> = missing.iter().filter_map(|draft| draft.automation().err()).collect();
        assert_eq!(why.len(), missing.len());
        let elsewhere = Draft {
            prompts: true,
            agent: "codex".into(),
            mode: Some("plan".into()),
            ..draft()
        };
        assert!(matches!(
            elsewhere.automation().unwrap().work,
            Work::Prompt { mode: None, .. }
        ));
    }
}
