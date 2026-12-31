//! What runs by itself as the groups of a list: what works, what failed, what comes and what is done. A click opens the
//! log of the run a line's place names, or the setup of its automation where it names none.

use ide_automations::{Need, Outcome, Run, Sent, words};
use splat_i18n::{t, tf};

use super::{Group, GroupKind, Line, Page, Tone, When};
use crate::wire::{AutomationPlace, AutomationRuns, EntryPlace, RunsOf};

const DAY: u64 = 24 * 60 * 60;
/// How many runs of one automation a group shows one by one.
const APART: usize = 3;
/// The most characters of a reason in a line.
const REASON: usize = 60;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Upcoming,
    Failed,
    Done,
}

impl Filter {
    pub const ALL: [Filter; 4] = [Filter::All, Filter::Upcoming, Filter::Failed, Filter::Done];

    pub fn title(self) -> &'static str {
        match self {
            Filter::All => t("Alle"),
            Filter::Upcoming => t("Anstehend"),
            Filter::Failed => t("Fehlgeschlagen"),
            Filter::Done => t("Erledigt"),
        }
    }

    fn shows(self, kind: GroupKind) -> bool {
        match self {
            Filter::All => true,
            Filter::Upcoming => kind == GroupKind::Planned,
            Filter::Failed => kind == GroupKind::Failed,
            Filter::Done => kind == GroupKind::Done,
        }
    }

    /// Whether the period says anything about what it shows.
    pub fn is_timed(self) -> bool {
        self != Filter::Upcoming
    }
}

/// How far back the runs reach.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Period {
    Today,
    #[default]
    Week,
    Month,
    All,
}

impl Period {
    pub const ALL: [Period; 4] = [Period::Today, Period::Week, Period::Month, Period::All];

    pub fn title(self) -> &'static str {
        match self {
            Period::Today => t("Heute"),
            Period::Week => t("7 Tage"),
            Period::Month => t("30 Tage"),
            Period::All => t("Gesamt"),
        }
    }

    /// The time to ask the server for; [`page`] leaves out what is still too early.
    pub fn since(self, now: u64) -> Option<u64> {
        let days = match self {
            Period::Today => 1,
            Period::Week => 7,
            Period::Month => 30,
            Period::All => return None,
        };
        Some(now.saturating_sub(days * DAY))
    }

    fn begins(self, now: u64, offset: i32) -> u64 {
        if self == Period::Today {
            let ahead = i64::from(offset) * 60;
            let into = (now.cast_signed() + ahead).rem_euclid(DAY.cast_signed());
            return now.saturating_sub(into.cast_unsigned());
        }
        self.since(now).unwrap_or_default()
    }
}

/// The groups of `runs` at `now`, `None` while the server is away.
pub fn page(runs: Option<&AutomationRuns>, (filter, period): (Filter, Period), now: u64) -> Page {
    let Some(runs) = runs else {
        return Page::Unreachable;
    };
    let begins = period.begins(now, runs.offset);
    let kinds = [
        GroupKind::Running,
        GroupKind::Failed,
        GroupKind::Planned,
        GroupKind::Done,
    ];
    let groups: Vec<Group> = (kinds.into_iter())
        .filter(|kind| filter.shows(*kind))
        .map(|kind| Group {
            kind,
            lines: lines(runs, kind, begins),
        })
        .filter(|group| !group.lines.is_empty())
        .collect();
    if groups.is_empty() {
        Page::Empty
    } else {
        Page::Groups(groups)
    }
}

/// Why the list is empty where the server answered.
pub fn nothing(runs: Option<&AutomationRuns>, filter: Filter) -> &'static str {
    match filter {
        Filter::All if runs.is_none_or(|runs| runs.automations.is_empty()) => {
            t("Weder die Zentrale noch ein Projekt, das sie sieht, hat eine Automation.")
        }
        Filter::All => t("In diesem Zeitraum ist nichts gelaufen, und es steht nichts an."),
        Filter::Upcoming => t("Es steht nichts an."),
        Filter::Failed => t("In diesem Zeitraum ist nichts fehlgeschlagen."),
        Filter::Done => t("In diesem Zeitraum wurde nichts erledigt."),
    }
}

/// The automation `line` is about with its kept runs in the same group, the latest first, and where among them the run
/// stands that it opens; none for a line that opens a setup.
pub fn opened<'a>(runs: &'a AutomationRuns, line: &Line) -> Option<(&'a RunsOf, Vec<&'a Run>, usize)> {
    let place = line.place.automation.as_ref()?;
    let started = place.run?;
    let of = (runs.automations.iter()).find(|of| of.listed.automation.id == place.automation)?;
    let run = of.runs.iter().find(|run| run.started == started)?;
    let alike: Vec<&Run> = of.runs.iter().filter(|other| kind(other) == kind(run)).collect();
    let at = alike.iter().position(|other| other.started == started)?;
    Some((of, alike, at))
}

/// The lines of one group, the soonest time first among those that come, else the latest.
fn lines(runs: &AutomationRuns, kind: GroupKind, begins: u64) -> Vec<Line> {
    let mut timed: Vec<(u64, Line)> = Vec::new();
    for of in &runs.automations {
        if kind == GroupKind::Planned {
            timed.extend(planned(of, runs.paused));
            continue;
        }
        let of_kind = |run: &&Run| self::kind(run) == kind && run.ended.is_none_or(|ended| ended >= begins);
        let found: Vec<&Run> = of.runs.iter().filter(of_kind).collect();
        // A line that stands for one run alone says more than "one more".
        let apart = if found.len() == APART + 1 { found.len() } else { APART };
        timed.extend(found.iter().take(apart).map(|run| (time(run), line(of, run))));
        if let Some(latest) = found.get(apart) {
            timed.push((time(latest), more(of, latest, found.len() - apart)));
        }
    }
    timed.sort_by_key(|(at, _)| if kind == GroupKind::Planned { *at } else { u64::MAX - at });
    timed.into_iter().map(|(_, line)| line).collect()
}

fn time(run: &Run) -> u64 {
    run.ended.unwrap_or(run.started)
}

fn kind(run: &Run) -> GroupKind {
    if run.is_running() {
        GroupKind::Running
    } else if run.fails() {
        GroupKind::Failed
    } else {
        GroupKind::Done
    }
}

fn place(of: &RunsOf, run: Option<u64>) -> EntryPlace {
    let automation = &of.listed.automation;
    EntryPlace {
        workspace: automation.workspace.clone(),
        project: match &of.project {
            Some(project) => project.name.clone(),
            None => t("Zentrale").to_owned(),
        },
        automation: Some(AutomationPlace {
            automation: automation.id.clone(),
            name: automation.name.clone(),
            run,
        }),
        reminder: matches!(automation.work, ide_automations::Work::Reminder { .. }),
        ..EntryPlace::default()
    }
}

/// The next time of an automation, or what keeps it from having one unless the user switched it off.
fn planned(of: &RunsOf, paused: bool) -> Option<(u64, Line)> {
    let listed = &of.listed;
    let next = listed.next.filter(|_| listed.automation.on);
    let is_paused = paused && of.project.is_some();
    let (state, tone) = if listed.waits {
        (words::waits(), Tone::Asks)
    } else if listed.gave_up {
        (t("Nach drei Fehlläufen ausgeschaltet"), Tone::Fails)
    } else if next.is_none() {
        return None;
    } else if is_paused {
        (t("Pausiert"), Tone::Quiet)
    } else {
        ("", Tone::Quiet)
    };
    let place = place(of, None);
    let line = Line {
        id: format!("plan:{}", listed.automation.id),
        symbol: if place.reminder { "bell" } else { "clock" },
        state: state.to_owned(),
        tone,
        title: listed.automation.name.clone(),
        project: place.project.clone(),
        detail: String::new(),
        when: next.filter(|_| state.is_empty()).map(When::Due),
        offer: None,
        place,
    };
    Some((next.filter(|_| state.is_empty()).unwrap_or_default(), line))
}

fn line(of: &RunsOf, run: &Run) -> Line {
    let automation = &of.listed.automation;
    let why = words::why(run);
    let sent = run.steps.iter().filter(|step| step.sent == Sent::Done).count();
    let (symbol, tone, state) = match run.outcome {
        Outcome::Running => ("clock.arrow.2.circlepath", Tone::Works, String::new()),
        _ if run.fails() => {
            let reason = why.as_deref().map(clipped);
            let state = reason.unwrap_or_else(|| words::outcome(run.outcome).to_owned());
            ("exclamationmark.triangle", Tone::Fails, state)
        }
        Outcome::Stopped | Outcome::Skipped => ("minus.circle", Tone::Quiet, words::outcome(run.outcome).to_owned()),
        _ if run.need == Some(Need::Finding) => ("checkmark.seal", Tone::Tells, t("Befund").to_owned()),
        _ => ("checkmark.circle", Tone::Quiet, String::new()),
    };
    let sent = (sent > 0).then(|| tf("Ausgeführte Aktionen: {}", &[&sent.to_string()]));
    let trial = run.trial.then(|| t("Probelauf").to_owned());
    let parts = [Some(state), sent, trial].into_iter().flatten();
    let parts: Vec<String> = parts.filter(|part| !part.is_empty()).collect();
    let place = place(of, Some(run.started));
    Line {
        id: format!("run:{}:{}", automation.id, run.started),
        symbol,
        state: parts.join(" · "),
        tone,
        title: automation.name.clone(),
        project: place.project.clone(),
        detail: why.unwrap_or_default(),
        when: Some(if run.is_running() {
            When::Since(run.started)
        } else {
            When::At(time(run))
        }),
        offer: None,
        place,
    }
}

/// The line that stands for `count` runs, the latest of them `latest`.
fn more(of: &RunsOf, latest: &Run, count: usize) -> Line {
    let whole = line(of, latest);
    Line {
        id: format!("more:{}:{}", of.listed.automation.id, u8::from(latest.fails())),
        symbol: "ellipsis.circle",
        state: tf("Weitere Läufe: {}", &[&count.to_string()]),
        detail: String::new(),
        ..whole
    }
}

fn clipped(reason: &str) -> String {
    let mut chars = reason.chars();
    let mut clipped: String = chars.by_ref().take(REASON).collect();
    if chars.next().is_some() {
        clipped.truncate(clipped.trim_end().len());
        clipped.push('…');
    }
    clipped
}

#[cfg(test)]
mod tests {
    use ide_automations::wire::ListedAutomation;
    use ide_automations::{Automation, Schedule, Work};

    use super::*;
    use crate::wire::ProjectRef;

    const NOW: u64 = 100 * DAY + 10 * 3600;

    fn of(id: &str, runs: Vec<Run>) -> RunsOf {
        RunsOf {
            project: Some(ProjectRef {
                workspace: "w".into(),
                name: "App".into(),
                path: String::new(),
            }),
            listed: ListedAutomation {
                automation: Automation {
                    id: id.into(),
                    name: id.to_uppercase(),
                    workspace: "w".into(),
                    work: Work::Reminder {
                        text: "x".into(),
                        private: false,
                    },
                    schedule: Schedule::Minutes { count: 10 },
                    on: true,
                    most_minutes: None,
                },
                next: Some(NOW + 60),
                last: None,
                gave_up: false,
                needs: Vec::new(),
                waits: false,
                mark: None,
            },
            runs,
        }
    }

    fn run(at: u64, outcome: Outcome, said: &str) -> Run {
        Run::started(at).ended(at, outcome, said.into())
    }

    fn shown(automations: Vec<RunsOf>, filter: Filter, period: Period) -> Vec<(GroupKind, Vec<Line>)> {
        let runs = AutomationRuns {
            automations,
            ..AutomationRuns::default()
        };
        match page(Some(&runs), (filter, period), NOW) {
            Page::Groups(groups) => groups.into_iter().map(|group| (group.kind, group.lines)).collect(),
            Page::Empty => Vec::new(),
            other => panic!("no groups but {other:?}"),
        }
    }

    #[test]
    fn a_failure_says_why_and_opens_its_log_while_what_comes_opens_the_setup() {
        let failed = run(NOW - 60, Outcome::Failed, "log\nNo access");
        let groups = shown(vec![of("a", vec![failed])], Filter::All, Period::Week);
        let kinds: Vec<_> = groups.iter().map(|(kind, _)| *kind).collect();
        assert_eq!(kinds, [GroupKind::Failed, GroupKind::Planned]);
        let opens = |line: &Line| line.place.automation.as_ref().and_then(|place| place.run);
        let (failure, plan) = (&groups[0].1[0], &groups[1].1[0]);
        assert_eq!((failure.state.as_str(), failure.tone), ("No access", Tone::Fails));
        assert_eq!((opens(failure), opens(plan)), (Some(NOW - 60), None));
        assert_eq!(plan.when, Some(When::Due(NOW + 60)));
    }

    #[test]
    fn a_filter_and_a_period_leave_out_the_rest() {
        let runs = || {
            vec![
                run(NOW - 60, Outcome::Done, ""),
                run(NOW - 11 * 3600, Outcome::Failed, ""),
                run(NOW - 8 * DAY, Outcome::Stopped, ""),
                run(NOW - 40 * DAY, Outcome::Failed, ""),
            ]
        };
        let count = |filter, period| {
            let groups = shown(vec![of("a", runs())], filter, period);
            groups.iter().map(|(_, lines)| lines.len()).sum::<usize>()
        };
        assert_eq!(count(Filter::Failed, Period::Today), 0, "it was before midnight");
        assert_eq!(count(Filter::Failed, Period::Week), 1);
        assert_eq!(count(Filter::Failed, Period::All), 2);
        assert_eq!(count(Filter::Done, Period::Week), 1);
        assert_eq!(
            count(Filter::Done, Period::Month),
            2,
            "one the user stopped is done with"
        );
        assert_eq!(count(Filter::Upcoming, Period::Today), 1);
    }

    #[test]
    fn many_runs_of_one_automation_leave_room_for_the_others() {
        let often = (1..=9).map(|n| run(NOW - n * 600, Outcome::Done, "")).collect();
        let once = vec![run(NOW - DAY, Outcome::Done, "")];
        let groups = shown(vec![of("a", often), of("b", once)], Filter::Done, Period::Week);
        let ids: Vec<_> = groups[0].1.iter().map(|line| line.title.as_str()).collect();
        assert_eq!(ids, ["A", "A", "A", "A", "B"]);
        let more = &groups[0].1[3];
        assert_eq!(more.state, tf("Weitere Läufe: {}", &["6"]));
        let runs = AutomationRuns {
            automations: vec![of(
                "a",
                (1..=9).map(|n| run(NOW - n * 600, Outcome::Done, "")).collect(),
            )],
            ..AutomationRuns::default()
        };
        let (_, alike, at) = opened(&runs, more).expect("its log");
        assert_eq!((alike.len(), at), (9, 3), "it opens the latest run it stands for");
    }

    #[test]
    fn one_without_a_next_time_says_what_it_waits_for() {
        let mut waits = of("a", Vec::new());
        (waits.listed.waits, waits.listed.next) = (true, None);
        let mut off = of("b", Vec::new());
        (off.listed.automation.on, off.listed.next) = (false, None);
        let mut gave_up = off.clone();
        gave_up.listed.gave_up = true;
        let groups = shown(vec![waits, off, gave_up], Filter::Upcoming, Period::Week);
        let tones: Vec<_> = groups[0].1.iter().map(|line| line.tone).collect();
        assert_eq!(tones, [Tone::Asks, Tone::Fails]);
        assert_eq!(page(None, (Filter::All, Period::Week), NOW), Page::Unreachable);
    }
}
