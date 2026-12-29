//! The central workspace's own automations as their tab words and edits them (docs/phase-43.md, E631).

use ide_automations::wire::ListedAutomation;
use ide_automations::{Automation, Brief, LONGEST_REMINDER, Moment, Run, Schedule, Source, Weekday, Work};
use ide_ui_automation::draft::Every;
use ide_ui_automation::model::{self as words, Words};
use splat_i18n::{t, tf};

const HOUR: u64 = 3600;

/// The kind of `work` in a word.
fn kind(work: &Work) -> &'static str {
    match work {
        Work::Reminder { .. } => t("Erinnerung"),
        Work::Brief(_) => t("Bericht"),
        _ => t("Automation"),
    }
}

/// The run of `entry` whose result the user has not seen.
pub(super) fn unseen(entry: &ListedAutomation) -> Option<&Run> {
    entry.needs.first()
}

pub(super) fn is_reminder(entry: &ListedAutomation) -> bool {
    matches!(entry.automation.work, Work::Reminder { .. })
}

/// What stands under the name of `entry`, one of the central workspace's own.
pub(super) fn below(entry: &ListedAutomation, how: &Words) -> String {
    let automation = &entry.automation;
    let state = match unseen(entry) {
        Some(run) if is_reminder(entry) => tf("Fällig seit {}", &[&(how.time)(run.started)]),
        Some(_) => t("Neues Ergebnis").to_owned(),
        None => words::detail(entry, false, how),
    };
    // The next run of a single time says when it is.
    let is_single = matches!(automation.schedule, Schedule::Once { .. });
    let when = (!is_single || entry.next.is_none()).then(|| words::schedule(&automation.schedule, how));
    let last = entry.last.as_ref().filter(|run| !run.is_running());
    let last = last.map(|run| words::went(run, how)).filter(|_| !is_reminder(entry));
    let first: Vec<String> = [Some(kind(&automation.work).to_owned()), when, Some(state)]
        .into_iter()
        .flatten()
        .collect();
    [Some(first.join(" · ")), last]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n")
}

/// What stands under the name of `entry`, an automation of a project whose schedules are `paused`.
pub(super) fn below_in_project(entry: &ListedAutomation, paused: bool, how: &Words) -> String {
    let when = words::schedule(&entry.automation.schedule, how);
    let first = format!("{when} · {}", words::detail(entry, paused, how));
    match entry.last.as_ref().filter(|run| !run.is_running()) {
        Some(run) => format!("{first}\n{}", words::went(run, how)),
        None => first,
    }
}

/// What `automation` reads and when, for a proposal the user has not agreed to.
pub(super) fn proposes(automation: &Automation, how: &Words) -> String {
    let when = words::schedule(&automation.schedule, how);
    let first = format!("{} · {when}", kind(&automation.work));
    match &automation.work {
        Work::Brief(brief) => format!("{first}\n{}", tf("Liest: {}", &[&reads(brief)])),
        _ => first,
    }
}

fn reads(brief: &Brief) -> String {
    let sources = match brief.sources.len() {
        0 => None,
        1 => Some(t("eine Quelle").to_owned()),
        many => Some(tf("{} Quellen", &[&many.to_string()])),
    };
    let own = [
        (brief.projects, t("Projekte")),
        (brief.calendar, t("Kalender und Erinnerungen")),
        (brief.messages, t("Chats")),
    ];
    let own = own.into_iter().filter(|(on, _)| *on).map(|(_, name)| name.to_owned());
    own.chain(sources).collect::<Vec<_>>().join(", ")
}

/// A field of the sheet, to point the user at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    Name,
    Text,
    Reads,
    Minutes,
    Days,
    Time,
}

/// One of the own automations as its sheet edits it, with what every schedule keeps while the user switches between
/// them.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PlanDraft {
    id: String,
    pub on: bool,
    pub name: String,
    pub text: String,
    /// What a report reads; none for a reminder.
    pub brief: Option<Brief>,
    most_minutes: Option<u32>,
    pub every: Every,
    /// The minutes between two runs, as typed.
    pub minutes: String,
    pub at: Moment,
    pub days: Vec<Weekday>,
    pub day: u8,
    /// The single time, in seconds since 1970.
    pub time: u64,
}

impl PlanDraft {
    /// A new reminder with the id `id`, an hour after `now`.
    pub(super) fn reminder(id: String, now: u64) -> PlanDraft {
        PlanDraft {
            id,
            on: true,
            name: String::new(),
            text: String::new(),
            brief: None,
            most_minutes: None,
            every: Every::Once,
            minutes: "60".to_owned(),
            at: Moment::of(9, 0),
            days: Weekday::ALL.to_vec(),
            day: 1,
            time: (now / HOUR + 1) * HOUR,
        }
    }

    /// `automation` to be changed; none for one of a newer version, of which the sheet would lose something.
    pub(super) fn of(automation: &Automation, now: u64) -> Option<PlanDraft> {
        let (text, brief) = match &automation.work {
            Work::Reminder { text, .. } => (text.clone(), None),
            Work::Brief(brief) => (brief.text.clone(), Some(brief.clone())),
            _ => return None,
        };
        let mut draft = PlanDraft {
            on: automation.on,
            name: automation.name.clone(),
            text,
            brief,
            most_minutes: automation.most_minutes,
            ..PlanDraft::reminder(automation.id.clone(), now)
        };
        match &automation.schedule {
            Schedule::Minutes { count } => {
                draft.every = Every::Minutes;
                draft.minutes = count.to_string();
            }
            Schedule::Day { at, days } => {
                draft.every = Every::Day;
                draft.at = *at;
                if !days.is_empty() {
                    draft.days.clone_from(days);
                }
            }
            Schedule::Month { day, at } => {
                draft.every = Every::Month;
                (draft.day, draft.at) = (*day, *at);
            }
            Schedule::Once { time } => {
                draft.every = Every::Once;
                draft.time = *time;
            }
            Schedule::Unknown => return None,
        }
        Some(draft)
    }

    pub(super) fn sources(&self) -> &[Source] {
        self.brief.as_ref().map_or(&[], |brief| &brief.sources)
    }

    pub(super) fn remove_source(&mut self, at: usize) {
        if let Some(brief) = self.brief.as_mut().filter(|brief| at < brief.sources.len()) {
            brief.sources.remove(at);
        }
    }

    /// The automation the fields make at `now`, or which of them is wrong and why.
    pub(super) fn automation(&self, now: u64) -> Result<Automation, (Field, String)> {
        let said = |field, why: &str| Err((field, why.to_owned()));
        let text = self.text.trim();
        // A reminder is called what it says until the user names it.
        let first = text.lines().next().unwrap_or_default();
        let name = match self.name.trim() {
            "" if self.brief.is_none() => first.chars().take(60).collect(),
            name => name.to_owned(),
        };
        if text.is_empty() {
            return match self.brief {
                Some(_) => said(Field::Text, t("Es fehlt noch, was der Bericht zusammenfassen soll.")),
                None => said(Field::Text, t("Es fehlt noch, woran du erinnert werden willst.")),
            };
        }
        if name.is_empty() {
            return said(Field::Name, t("Die Automation braucht einen Namen."));
        }
        let work = if let Some(brief) = &self.brief {
            Work::Brief(Brief {
                text: text.to_owned(),
                ..brief.clone()
            })
        } else {
            if text.len() > LONGEST_REMINDER {
                return said(Field::Text, t("Der Text der Erinnerung ist zu lang."));
            }
            Work::Reminder {
                text: text.to_owned(),
                private: false,
            }
        };
        let schedule = self.schedule(now)?;
        if !work.is_valid() {
            return said(
                Field::Reads,
                t("Wähle mindestens eines aus, das der Bericht lesen soll."),
            );
        }
        Ok(Automation {
            id: self.id.clone(),
            name,
            // The server puts its own there.
            workspace: String::new(),
            work,
            schedule,
            on: self.on,
            most_minutes: self.most_minutes,
        })
    }

    fn schedule(&self, now: u64) -> Result<Schedule, (Field, String)> {
        let said = |field, why: &str| Err((field, why.to_owned()));
        let schedule = match self.every {
            Every::Minutes => match self.minutes.trim().parse() {
                Ok(count) => Schedule::Minutes { count },
                Err(_) => return said(Field::Minutes, t("Der Abstand ist eine ganze Zahl von Minuten.")),
            },
            Every::Day if self.days.is_empty() => {
                return said(Field::Days, t("Wähle mindestens einen Wochentag."));
            }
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
            Every::Once if self.on && self.time <= now => {
                return said(Field::Time, t("Dieser Zeitpunkt ist schon vorbei."));
            }
            Every::Once => Schedule::Once { time: self.time },
        };
        if schedule.is_valid() {
            Ok(schedule)
        } else {
            said(Field::Minutes, t("Gib einen Abstand von 1 bis 44640 Minuten ein."))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_000_000;

    fn reminder() -> PlanDraft {
        PlanDraft {
            text: " Call back\nabout the offer ".into(),
            ..PlanDraft::reminder("r".into(), NOW)
        }
    }

    fn report() -> Automation {
        Automation {
            id: "morning".into(),
            name: "Morning".into(),
            workspace: "c".into(),
            work: Work::Brief(Brief {
                text: "Sum up".into(),
                projects: true,
                sources: vec![Source {
                    connection: "mail".into(),
                    action: "list".into(),
                    arguments: serde_json::Map::new(),
                    news: false,
                }],
                ..Brief::default()
            }),
            schedule: Schedule::Day {
                at: Moment::of(8, 0),
                days: vec![Weekday(1), Weekday(2)],
            },
            on: false,
            most_minutes: Some(5),
        }
    }

    fn listed(automation: Automation) -> ListedAutomation {
        ListedAutomation {
            automation,
            next: None,
            last: None,
            gave_up: false,
            needs: Vec::new(),
            waits: false,
            mark: None,
        }
    }

    fn with_words<R>(read: impl FnOnce(&Words) -> R) -> R {
        let days = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"].map(str::to_owned);
        read(&Words {
            time: &|time| format!("t{time}"),
            days: &days,
        })
    }

    #[test]
    fn a_report_comes_back_as_it_was_read() {
        for schedule in [
            Schedule::Minutes { count: 5 },
            Schedule::Month {
                day: 31,
                at: Moment::of(7, 5),
            },
            Schedule::Day {
                at: Moment::of(7, 5),
                days: Vec::new(),
            },
            report().schedule,
        ] {
            let report = Automation { schedule, ..report() };
            let made = PlanDraft::of(&report, NOW).unwrap().automation(NOW).unwrap();
            assert_eq!(
                made,
                Automation {
                    workspace: String::new(),
                    ..report
                }
            );
        }
        let newer = Automation {
            schedule: Schedule::Unknown,
            ..report()
        };
        assert_eq!(PlanDraft::of(&newer, NOW), None);
    }

    #[test]
    fn a_report_reads_something() {
        let mut draft = PlanDraft::of(&report(), NOW).unwrap();
        draft.brief.as_mut().unwrap().projects = false;
        assert!(draft.automation(NOW).is_ok(), "the source is left");
        draft.remove_source(3);
        draft.remove_source(0);
        assert_eq!(draft.automation(NOW).unwrap_err().0, Field::Reads);
    }

    #[test]
    fn a_reminder_is_called_what_it_says_and_lies_ahead() {
        let made = reminder().automation(NOW).unwrap();
        assert_eq!(
            (made.name.as_str(), made.work.text()),
            ("Call back", "Call back\nabout the offer")
        );
        assert!(matches!(made.schedule, Schedule::Once { time } if time > NOW && time % HOUR == 0));
        let field = |draft: PlanDraft| draft.automation(NOW).unwrap_err().0;
        assert_eq!(
            field(PlanDraft {
                time: NOW,
                ..reminder()
            }),
            Field::Time
        );
        assert_eq!(
            field(PlanDraft {
                text: " ".into(),
                ..reminder()
            }),
            Field::Text
        );
        assert_eq!(
            field(PlanDraft {
                text: "a".repeat(LONGEST_REMINDER + 1),
                ..reminder()
            }),
            Field::Text
        );
        assert_eq!(
            field(PlanDraft {
                every: Every::Day,
                days: Vec::new(),
                ..reminder()
            }),
            Field::Days
        );
        for minutes in ["", "0", "x"] {
            let often = PlanDraft {
                every: Every::Minutes,
                minutes: minutes.into(),
                ..reminder()
            };
            assert_eq!(field(often), Field::Minutes);
        }
    }

    #[test]
    fn a_single_time_is_said_once_and_a_due_reminder_says_so() {
        let mut entry = listed(reminder().automation(NOW).unwrap());
        entry.next = Some(7);
        let said = with_words(|words| below(&entry, words));
        assert_eq!(said.matches("t7").count(), 1, "{said}");
        entry.next = None;
        entry.needs = vec![Run::started(9)];
        assert!(with_words(|words| below(&entry, words)).contains("t9"));
    }

    #[test]
    fn a_proposal_says_what_it_reads() {
        let said = with_words(|words| proposes(&report(), words));
        assert!(
            said.contains(t("Projekte")) && said.contains(t("eine Quelle")),
            "{said}"
        );
    }
}
