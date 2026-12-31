//! An automation, its schedule and its runs as the Mac and the iPhone word them (E593).

use splat_i18n::{t, tf};

use crate::wire::ListedAutomation;
use crate::{Moment, Need, Outcome, Report, Run, Schedule, Sent, SentStep, Weekday, report};

/// How a time and the days of the week read for the user.
pub struct Words<'a> {
    /// Seconds since 1970 as a time on this device.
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

/// The kinds of schedule the user chooses from.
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

/// How a run ended, in a word.
pub fn outcome(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Running => t("Läuft"),
        Outcome::Done => t("Fertig"),
        Outcome::Failed | Outcome::Unknown => t("Fehlgeschlagen"),
        Outcome::Skipped => t("Nicht gestartet"),
        Outcome::Stopped => t("Abgebrochen"),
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

/// Why `run` failed or found something, in a line: what its agent reports, or the last line of its output.
pub fn why(run: &Run) -> Option<String> {
    match report(&run.output) {
        Report::Finding(said) | Report::Failed(said) if !said.is_empty() => Some(said),
        Report::Nothing => None,
        _ => {
            let last = run.output.lines().rfind(|line| !line.trim().is_empty())?;
            Some(last.trim().to_owned())
        }
    }
}

/// How `run` went, with the reason of one that failed.
pub fn went(run: &Run, words: &Words) -> String {
    if run.is_running() {
        return tf("Läuft seit {}", &[&(words.time)(run.started)]);
    }
    let last = tf(
        "Zuletzt {}: {}",
        &[&(words.time)(run.ended.unwrap_or(run.started)), outcome(run.outcome)],
    );
    match why(run).filter(|_| run.outcome != Outcome::Done) {
        Some(why) => format!("{last} – {why}"),
        None => last,
    }
}

/// How an automation stands that does nothing until the user agrees to it.
pub fn waits() -> &'static str {
    t("Wartet auf deine Bestätigung")
}

/// How `entry` stands, `paused` while the server holds every schedule.
pub fn detail(entry: &ListedAutomation, paused: bool, words: &Words) -> String {
    if entry.waits {
        return waits().to_owned();
    }
    if entry.gave_up {
        return t("Nach drei Fehlläufen ausgeschaltet").to_owned();
    }
    if let Some(run) = entry.last.as_ref().filter(|run| run.is_running()) {
        return went(run, words);
    }
    match entry.next.filter(|_| entry.automation.on) {
        Some(_) if paused => t("Pausiert").to_owned(),
        Some(next) if entry.automation.watches() => tf("Sieht wieder nach: {}", &[&(words.time)(next)]),
        Some(next) => tf("Nächster Lauf: {}", &[&(words.time)(next)]),
        None => t("Aus").to_owned(),
    }
}

/// What stands under the name of `entry` in the narrow panel, whose clock says that a time alone is the next one.
pub fn short(entry: &ListedAutomation, paused: bool, words: &Words) -> String {
    let next = match entry.next {
        Some(next) if entry.automation.on && !entry.gave_up && !entry.waits && !paused => (words.time)(next),
        _ => detail(entry, paused, words),
    };
    match &entry.last {
        Some(run) if run.is_running() => went(run, words),
        Some(run) if !entry.gave_up && !entry.waits => format!("{} · {next}", outcome(run.outcome)),
        _ => next,
    }
}

/// What `run` wants of the user, for the inbox.
pub fn wants(run: &Run) -> String {
    let elsewhere = run.orders.first().and_then(|order| order.server.as_ref());
    match run.need {
        Some(Need::Question) if let Some(server) = elsewhere => tf("Wartet auf {} auf dich", &[server]),
        Some(Need::Unclear) if let Some(server) = elsewhere => tf(
            "Ungeklärt, ob der Auftrag bei {} ankam. Er wird nicht wiederholt.",
            &[server],
        ),
        Some(Need::Question) => t("Wartet auf deine Antwort").to_owned(),
        Some(Need::Acceptance) if run.outcome == Outcome::Failed => {
            format!("{} · {}", t("Änderungen warten auf deine Abnahme"), t("Fehlgeschlagen"))
        }
        Some(Need::Acceptance) => t("Änderungen warten auf deine Abnahme").to_owned(),
        Some(Need::Failure) => why(run).unwrap_or_else(|| t("Fehlgeschlagen").to_owned()),
        Some(Need::SignIn) => t("Ein Dienst braucht eine neue Anmeldung").to_owned(),
        Some(Need::Unclear) => t("Unklar, ob ein Schritt ausgeführt wurde").to_owned(),
        Some(Need::Finding | Need::Unknown) | None => match report(&run.output) {
            Report::Finding(what) | Report::Failed(what) => what,
            Report::Nothing | Report::Missing => t("Der Lauf ist zu Ende, ohne ein Ergebnis zu melden.").to_owned(),
        },
    }
}

/// A run as the tab's history titles it: when it began, how it ended and how long it took.
pub fn heading(run: &Run, words: &Words) -> String {
    let mut parts = vec![(words.time)(run.started)];
    parts.extend(run.trial.then(|| t("Probelauf").to_owned()));
    parts.push(outcome(run.outcome).to_owned());
    parts.extend(took(run));
    parts.join(" · ")
}

/// How much of a text that was not sent stands in the history; the rest shows on its own.
const SHOWN: usize = 400;

/// What a trial would have sent with `step`, and whether that is more than the history shows.
pub fn would_send(step: &SentStep) -> Option<(&str, bool)> {
    let text = step.text.as_deref().filter(|_| step.sent == Sent::Shown)?.trim();
    match text.char_indices().nth(SHOWN) {
        Some((end, _)) => Some((text.get(..end)?.trim_end(), true)),
        None => Some((text, false)),
    }
}

/// Whether one of `runs` went well, so the user could see what the automation does.
pub fn tried(runs: &[Run]) -> bool {
    runs.iter().any(|run| run.outcome == Outcome::Done)
}

/// What became of a step of a run, and what the service said against it or a trial would have sent.
pub fn sent(step: &SentStep) -> String {
    let sent = match step.sent {
        Sent::Done => t("Gesendet"),
        Sent::Shown => t("Probelauf, nicht gesendet"),
        Sent::Failed => t("Nicht gesendet"),
        Sent::Unclear => t("Unklar, ob es ankam. Es wird nicht wiederholt."),
    };
    let why = step.why.as_deref().map(str::trim).filter(|why| !why.is_empty());
    let mut lines = vec![sent.to_owned()];
    lines.extend(why.map(str::to_owned));
    lines.extend(would_send(step).map(|(text, more)| if more { format!("{text} …") } else { text.to_owned() }));
    lines.join("\n")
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

    fn nightly() -> crate::Automation {
        crate::Automation {
            id: "nightly".into(),
            name: "Nightly".into(),
            workspace: "shop".into(),
            work: crate::Work::Script {
                text: "make".into(),
                again_at_limit: false,
            },
            schedule: Schedule::Day {
                at: Moment::of(2, 0),
                days: Vec::new(),
            },
            on: true,
            most_minutes: None,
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
            automation: nightly(),
            next: Some(9),
            last: Some(failed),
            gave_up: false,
            needs: Vec::new(),
            waits: false,
            mark: None,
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
        entry.waits = true;
        entry.automation.on = true;
        entry.last = Some(Run::started(4).ended(5, Outcome::Done, String::new()));
        assert_eq!(short(&entry, false, &words), waits(), "no time, as it does not run");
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
        let elsewhere = |need| Run {
            orders: vec![crate::RunOrder {
                id: "o".into(),
                title: "Tidy".into(),
                server: Some("evo".into()),
            }],
            ..run(need, "")
        };
        assert!(wants(&elsewhere(Need::Question)).contains("evo"));
        assert!(wants(&elsewhere(Need::Unclear)).contains("nicht wiederholt"));
        let days = days();
        let words = Words {
            time: &time,
            days: &days,
        };
        assert_eq!(heading(&run(Need::Finding, ""), &words), "t1 · Fertig · 1 min");
        let trial = Run {
            trial: true,
            ..run(Need::Finding, "")
        };
        assert_eq!(heading(&trial, &words), "t1 · Probelauf · Fertig · 1 min");
        assert!(tried(&[Run::started(9), trial]) && !tried(&[Run::started(9)]));
    }

    #[test]
    fn a_step_says_whether_it_arrived_and_why_not() {
        let step = |sent, why: Option<&str>| SentStep {
            connection: "Linear".into(),
            action: "comment".into(),
            sent,
            why: why.map(str::to_owned),
            text: None,
        };
        assert_eq!(super::sent(&step(Sent::Done, None)), "Gesendet");
        assert_eq!(
            super::sent(&step(Sent::Failed, Some("no rights "))),
            "Nicht gesendet\nno rights"
        );
        assert!(super::sent(&step(Sent::Unclear, Some(" "))).starts_with("Unklar"));
        let mut shown = step(Sent::Shown, None);
        shown.text = Some("Two leaks.\n".into());
        assert_eq!(super::sent(&shown), "Probelauf, nicht gesendet\nTwo leaks.");
        shown.text = Some("ä".repeat(SHOWN + 1));
        assert_eq!(
            would_send(&shown).map(|(text, more)| (text.chars().count(), more)),
            Some((SHOWN, true))
        );
    }
}
