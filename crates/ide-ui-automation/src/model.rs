//! An automation as the panel's row words it and as its tab edits it (E593).

use ide_automations::wire::ListedAutomation;
use ide_automations::{
    Automation, LONGEST_RUN, MOST_ISSUES, Moment, Need, Outcome, Report, Run, Schedule, Weekday, Work, report,
};
use splat_i18n::{t, tf};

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
pub fn schedule(schedule: &Schedule, words: &Words) -> String {
    match schedule {
        Schedule::Minutes { count } => tf("Alle {} Minuten", &[&count.to_string()]),
        Schedule::Day { at, days: on } if on.is_empty() || on.len() == Weekday::ALL.len() => {
            tf("Täglich um {}", &[&clock(*at)])
        }
        Schedule::Day { at, days: on } => {
            let named = Weekday::ALL.iter().zip(words.days).filter(|(day, _)| on.contains(day));
            let named: Vec<&str> = named.map(|(_, name)| name.as_str()).collect();
            tf("{} um {}", &[&named.join(", "), &clock(*at)])
        }
        Schedule::Month { day, at } => tf("Monatlich am {}. um {}", &[&day.to_string(), &clock(*at)]),
        Schedule::Once { time } => tf("Einmal am {}", &[&(words.time)(*time)]),
        Schedule::Unknown => t("Zeitplan einer neueren Version").to_owned(),
    }
}

/// How a run ended, in a word.
pub fn outcome(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Running => t("Läuft"),
        Outcome::Done => t("Fertig"),
        Outcome::Failed | Outcome::Unknown => t("Fehlgeschlagen"),
        Outcome::Skipped => t("Nicht gestartet"),
    }
}

/// How long `run` took, once it ended.
pub fn took(run: &Run) -> Option<String> {
    let seconds = run.ended?.saturating_sub(run.started);
    Some(match seconds {
        0..60 => tf("{} s", &[&seconds.to_string()]),
        _ => tf("{} min", &[&(seconds / 60).to_string()]),
    })
}

/// How `run` went, with the reason of one that failed.
pub fn went(run: &Run, words: &Words) -> String {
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

/// How `entry` stands, `paused` while the server holds every schedule.
pub fn detail(entry: &ListedAutomation, paused: bool, words: &Words) -> String {
    if entry.gave_up {
        return t("Nach drei Fehlläufen ausgeschaltet").to_owned();
    }
    if let Some(run) = entry.last.as_ref().filter(|run| run.is_running()) {
        return went(run, words);
    }
    match entry.next.filter(|_| entry.automation.on) {
        Some(_) if paused => t("Pausiert").to_owned(),
        Some(next) => tf("Nächster Lauf: {}", &[&(words.time)(next)]),
        None => t("Aus").to_owned(),
    }
}

/// What stands under the name of `entry` in the narrow panel, whose clock says that a time alone is the next one.
pub fn short(entry: &ListedAutomation, paused: bool, words: &Words) -> String {
    let next = match entry.next {
        Some(next) if entry.automation.on && !entry.gave_up && !paused => (words.time)(next),
        _ => detail(entry, paused, words),
    };
    match &entry.last {
        Some(run) if run.is_running() => went(run, words),
        Some(run) if !entry.gave_up => format!("{} · {next}", outcome(run.outcome)),
        _ => next,
    }
}

/// What `run` wants of the user, for the inbox.
pub fn wants(run: &Run) -> String {
    let last_line = || run.output.lines().rfind(|line| !line.trim().is_empty()).map(str::trim);
    match run.need {
        Some(Need::Question) => t("Wartet auf deine Antwort").to_owned(),
        Some(Need::Acceptance) if run.outcome == Outcome::Failed => {
            format!("{} · {}", t("Änderungen warten auf deine Abnahme"), t("Fehlgeschlagen"))
        }
        Some(Need::Acceptance) => t("Änderungen warten auf deine Abnahme").to_owned(),
        Some(Need::Failure) => last_line().map_or_else(|| t("Fehlgeschlagen").to_owned(), str::to_owned),
        Some(Need::Finding | Need::Unknown) | None => match report(&run.output) {
            Report::Finding(what) => what,
            Report::Nothing | Report::Missing => t("Der Lauf ist zu Ende, ohne ein Ergebnis zu melden.").to_owned(),
        },
    }
}

/// A run as the tab's history titles it: when it began, how it ended and how long it took.
pub fn heading(run: &Run, words: &Words) -> String {
    let mut parts = vec![(words.time)(run.started), outcome(run.outcome).to_owned()];
    parts.extend(took(run));
    parts.join(" · ")
}

/// The kinds of work the tab offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Prompt,
    Script,
    Order,
    Issues,
}

impl Kind {
    /// The kinds a server offers, those that make orders only where it has a Software Factory.
    pub fn offered(orders: bool) -> &'static [Kind] {
        const ALL: [Kind; 4] = [Kind::Prompt, Kind::Script, Kind::Order, Kind::Issues];
        if orders { &ALL } else { &[Kind::Prompt, Kind::Script] }
    }

    pub fn words(self) -> &'static str {
        match self {
            Kind::Prompt => t("Prompt an einen Agenten"),
            Kind::Script => t("Skript"),
            Kind::Order => t("Auftrag der Software Factory"),
            Kind::Issues => t("Freigegebene Issues umsetzen"),
        }
    }

    /// What the tab says under the text of this work.
    pub fn note(self) -> &'static str {
        match self {
            Kind::Prompt => t(
                "Geht in einem neuen Tab des Arbeitsbereichs an den Agenten. Hat er etwas zu melden, steht es im Panel unter „Wartet auf dich“.",
            ),
            Kind::Script => t(
                "Läuft im Ordner des Arbeitsbereichs mit der Umgebung der Login-Shell. Ohne eine erste Zeile wie #!/usr/bin/env python3 führt es sh aus.",
            ),
            Kind::Order => t(
                "Das Ziel des Auftrags. Er arbeitet in einem eigenen Worktree und wartet am Ende auf deine Abnahme. Solange er offen ist, entsteht kein weiterer.",
            ),
            Kind::Issues => t(
                "Nimmt Issues, die ein Maintainer zur Umsetzung freigegeben hat, die älteste Freigabe zuerst. Jedes wird ein Einzelauftrag, der am Ende auf deine Abnahme wartet.",
            ),
        }
    }

    /// Whether the user writes a text for it.
    pub fn has_text(self) -> bool {
        self != Kind::Issues
    }
}

/// The kinds of schedule the tab offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Every {
    Minutes,
    Day,
    Month,
    Once,
}

impl Every {
    pub const ALL: [Every; 4] = [Every::Day, Every::Month, Every::Minutes, Every::Once];

    pub fn words(self) -> &'static str {
        match self {
            Every::Minutes => t("In festem Abstand"),
            Every::Day => t("An Wochentagen"),
            Every::Month => t("Monatlich"),
            Every::Once => t("Einmal"),
        }
    }
}

/// An automation as its tab shows it, with what every kind of work and schedule keeps while the user switches
/// between them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub id: String,
    pub on: bool,
    pub name: String,
    pub workspace: String,
    pub kind: Kind,
    pub agent: String,
    pub mode: Option<String>,
    pub again_at_limit: bool,
    pub text: String,
    /// What an order's result must meet, one per line.
    pub criteria: String,
    /// An order goes the full way with planner and reviewer.
    pub full: bool,
    /// The most issues one run takes.
    pub issues: u32,
    pub every: Every,
    /// The minutes between two runs, as typed.
    pub minutes: String,
    pub at: Moment,
    pub days: Vec<Weekday>,
    pub day: u8,
    /// The single time, in seconds since 1970.
    pub time: u64,
    /// The minutes a run may take, as typed; empty for the most.
    pub most: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Name,
    Text,
    Minutes,
    Days,
    Time,
    Duration,
}

impl Draft {
    /// A new automation under `id` in `workspace`, whose prompts go to `agent`; `time` is offered for a single run.
    pub fn new(id: String, workspace: String, agent: String, time: u64) -> Draft {
        Draft {
            id,
            on: true,
            name: String::new(),
            workspace,
            kind: Kind::Prompt,
            agent,
            mode: None,
            again_at_limit: false,
            text: String::new(),
            criteria: String::new(),
            full: false,
            issues: 1,
            every: Every::Day,
            minutes: "60".to_owned(),
            at: Moment::of(8, 0),
            days: Weekday::ALL.to_vec(),
            day: 1,
            time,
            most: String::new(),
        }
    }

    /// `automation` to edit, `agent` being the one of a script turned into a prompt and `time` the one offered for a
    /// single run; none for one of a newer version.
    pub fn of(automation: &Automation, agent: String, time: u64) -> Option<Draft> {
        let mut draft = Draft {
            on: automation.on,
            name: automation.name.clone(),
            text: automation.work.text().to_owned(),
            most: automation
                .most_minutes
                .map(|minutes| minutes.to_string())
                .unwrap_or_default(),
            ..Draft::new(automation.id.clone(), automation.workspace.clone(), agent, time)
        };
        match &automation.work {
            Work::Script { again_at_limit, .. } => {
                draft.kind = Kind::Script;
                draft.again_at_limit = *again_at_limit;
            }
            Work::Order { criteria, full, .. } => {
                draft.kind = Kind::Order;
                draft.criteria.clone_from(criteria);
                draft.full = *full;
            }
            Work::Issues { most } => {
                draft.kind = Kind::Issues;
                draft.issues = (*most).clamp(1, MOST_ISSUES);
            }
            Work::Prompt { agent, mode, .. } => {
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
            Schedule::Once { time } => {
                draft.every = Every::Once;
                draft.time = *time;
            }
            Schedule::Unknown => return None,
        }
        Some(draft)
    }

    /// The automation the tab's values make, or what is missing.
    pub fn automation(&self) -> Result<Automation, &'static str> {
        self.checked().map_err(|(_, message)| message)
    }

    pub(crate) fn checked(&self) -> Result<Automation, (Field, &'static str)> {
        if self.name.trim().is_empty() {
            return Err((Field::Name, t("Die Automation braucht einen Namen.")));
        }
        if self.kind.has_text() && self.text.trim().is_empty() {
            return Err((Field::Text, t("Es fehlt noch, was laufen soll.")));
        }
        let schedule = match self.every {
            Every::Minutes => Schedule::Minutes {
                count: (self.minutes.trim().parse())
                    .map_err(|_| (Field::Minutes, t("Der Abstand ist eine ganze Zahl von Minuten.")))?,
            },
            Every::Day if self.days.is_empty() => return Err((Field::Days, t("Wähle mindestens einen Wochentag."))),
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
            Every::Once => Schedule::Once { time: self.time },
        };
        if !schedule.is_valid() {
            return Err(if self.every == Every::Minutes {
                (Field::Minutes, t("Gib einen Abstand von 1 bis 44640 Minuten ein."))
            } else {
                (Field::Time, t("Diesen Zeitplan gibt es nicht."))
            });
        }
        let most_minutes = match self.most.trim() {
            _ if matches!(self.kind, Kind::Order | Kind::Issues) => None,
            "" => None,
            typed => Some(
                (typed.parse().ok())
                    .filter(|minutes| (1..=LONGEST_RUN).contains(minutes))
                    .ok_or((
                        Field::Duration,
                        t("Ein Lauf darf zwischen 1 Minute und 12 Stunden dauern."),
                    ))?,
            ),
        };
        let text = self.text.clone();
        let work = match self.kind {
            Kind::Prompt => Work::Prompt {
                agent: self.agent.clone(),
                text,
                mode: self.mode.clone().filter(|_| self.has_modes()),
            },
            Kind::Script => Work::Script {
                text,
                again_at_limit: self.again_at_limit,
            },
            Kind::Order => Work::Order {
                text,
                criteria: self.criteria.trim().to_owned(),
                full: self.full,
            },
            Kind::Issues => Work::Issues { most: self.issues },
        };
        Ok(Automation {
            id: self.id.clone(),
            name: self.name.trim().to_owned(),
            workspace: self.workspace.clone(),
            work,
            schedule,
            on: self.on,
            most_minutes,
        })
    }

    /// Whether the tab knows the modes of the chosen agent before it runs.
    pub fn has_modes(&self) -> bool {
        self.kind == Kind::Prompt && self.agent == "claude"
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
            kind: Kind::Script,
            ..Draft::new("a-1".into(), "w".into(), "claude".into(), 77)
        }
    }

    #[test]
    fn every_schedule_reads_as_a_sentence() {
        let days = days();
        let words = Words {
            time: &time,
            days: &days,
        };
        let at = Moment::of(8, 5);
        let read = |of: Schedule| schedule(&of, &words);
        assert_eq!(read(Schedule::Minutes { count: 15 }), "Alle 15 Minuten");
        assert_eq!(read(Schedule::Day { at, days: Vec::new() }), "Täglich um 08:05");
        let some = Schedule::Day {
            at,
            days: vec![Weekday(3), Weekday(1)],
        };
        assert_eq!(read(some), "Mo, Mi um 08:05");
        assert_eq!(read(Schedule::Month { day: 3, at }), "Monatlich am 3. um 08:05");
        assert_eq!(read(Schedule::Once { time: 9 }), "Einmal am t9");
        assert_eq!((zone(120), zone(-210)), ("UTC+02:00".into(), "UTC-03:30".into()));
    }

    #[test]
    fn a_row_says_what_comes_next_or_why_nothing_does() {
        let days = days();
        let words = Words {
            time: &time,
            days: &days,
        };
        let failed = Run::started(1).ended(2, Outcome::Failed, "one\nno disk\n\n".into());
        assert_eq!(went(&failed, &words), "Zuletzt t2: Fehlgeschlagen – no disk");
        assert_eq!(
            took(&Run::started(1).ended(200, Outcome::Done, String::new())),
            Some("3 min".into())
        );
        let mut entry = ListedAutomation {
            automation: draft().automation().unwrap(),
            next: Some(9),
            last: Some(failed),
            gave_up: false,
            needs: Vec::new(),
        };
        assert_eq!(detail(&entry, false, &words), "Nächster Lauf: t9");
        assert_eq!(detail(&entry, true, &words), "Pausiert");
        assert_eq!(short(&entry, false, &words), "Fehlgeschlagen · t9");
        entry.last = Some(Run::started(4));
        assert_eq!(detail(&entry, false, &words), "Läuft seit t4");
        entry.last = None;
        entry.automation.on = false;
        assert_eq!(detail(&entry, false, &words), "Aus");
        entry.gave_up = true;
        assert_eq!(detail(&entry, false, &words), "Nach drei Fehlläufen ausgeschaltet");
    }

    #[test]
    fn the_inbox_says_what_a_run_wants() {
        let run = |need, output: &str| Run {
            need: Some(need),
            ..Run::started(1).ended(62, Outcome::Done, output.into())
        };
        assert_eq!(wants(&run(Need::Finding, "Looked.\nRESULT: Two leaks.")), "Two leaks.");
        assert_eq!(wants(&run(Need::Failure, "one\nno disk\n")), "no disk");
        assert_eq!(wants(&run(Need::Failure, "")), "Fehlgeschlagen");
        let mixed = Run {
            outcome: Outcome::Failed,
            ..run(Need::Acceptance, "failed")
        };
        assert_eq!(wants(&mixed), "Änderungen warten auf deine Abnahme · Fehlgeschlagen");
        assert!(wants(&run(Need::Finding, "done")).contains("ohne ein Ergebnis"));
        let days = days();
        let words = Words {
            time: &time,
            days: &days,
        };
        assert_eq!(heading(&run(Need::Finding, ""), &words), "t1 · Fertig · 1 min");
        assert_eq!(Kind::offered(false).len(), 2);
    }

    #[test]
    fn a_draft_makes_the_automation_it_was_read_from() {
        let script = Draft {
            again_at_limit: true,
            days: vec![Weekday(2)],
            most: " 30 ".into(),
            ..draft()
        };
        let prompt = Draft {
            kind: Kind::Prompt,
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
        let once = Draft {
            every: Every::Once,
            time: 99,
            ..draft()
        };
        let order = Draft {
            kind: Kind::Order,
            criteria: "It builds.".into(),
            full: true,
            ..draft()
        };
        let issues = Draft {
            kind: Kind::Issues,
            text: String::new(),
            issues: 3,
            ..draft()
        };
        for made in [script, prompt, often, once, order, issues, draft()].map(|draft| draft.automation().unwrap()) {
            assert_eq!(made.name, "Nightly");
            let again = Draft::of(&made, "claude".into(), 77).unwrap();
            assert_eq!(again.automation(), Ok(made));
        }
        let unknown = Automation {
            schedule: Schedule::Unknown,
            ..draft().automation().unwrap()
        };
        assert_eq!(Draft::of(&unknown, "claude".into(), 77), None);
    }

    #[test]
    fn validation_targets_only_visible_fields() {
        let mut d = draft();
        d.most = "0".into();
        assert_eq!(d.checked().unwrap_err().0, Field::Duration);
        d.kind = Kind::Order;
        assert_eq!(d.checked().unwrap().most_minutes, None);
        d.every = Every::Minutes;
        d.minutes = "0".into();
        assert_eq!(d.checked().unwrap_err().0, Field::Minutes);
        d.name.clear();
        assert_eq!(d.checked().unwrap_err().0, Field::Name);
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
            Draft {
                most: "0".into(),
                ..draft()
            },
            Draft {
                most: "721".into(),
                ..draft()
            },
        ];
        let why = missing.iter().filter(|draft| draft.automation().is_err()).count();
        assert_eq!(why, missing.len());
        let elsewhere = Draft {
            kind: Kind::Prompt,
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
