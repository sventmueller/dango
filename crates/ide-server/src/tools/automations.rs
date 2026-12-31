//! The scripts and prompts the server runs by a schedule: an agent lists those of its project, and the
//! user agrees to each change with the whole text, the schedule and the mode before them.

use std::sync::Arc;

use ide_automations::wire::{Call as Asked, ListedAutomation};
use ide_automations::{Automation, Connected, MOST_ISSUES, Moment, Outcome, Run, Schedule, Weekday, Work};
use ide_mcp::link::Reason;
use ide_mcp::reading::foreign;
use ide_server_cloud::catalogue;
use ide_session::Freedom;
use ide_session::agents::Agent;
use ide_thread::ThreadId;
use serde_json::{Value, json};
use splat_i18n::{t, tf};

use super::calls::{Call, Project, Who, running};
use super::reading::{moment_of, pretty};
use super::threads::{self, Bounds};
use super::words::{Words, whole};
use crate::automations;
use crate::hub::Hub;

const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

/// What the user is asked about: the automation as it was, and as it becomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Change {
    before: Option<Automation>,
    after: Automation,
}

/// The server's own id of the workspace of `project`.
fn workspace(hub: &Hub, project: &Project) -> Result<String, Reason> {
    if !hub.automations().are_kept() {
        return Err("The server could not read its automations; the user finds why in its log.".into());
    }
    (hub.tabs().list().workspaces.into_iter())
        .find(|entry| entry.folder == project.folder)
        .map(|entry| entry.id)
        .ok_or_else(|| "This project is not on the server's list of workspaces.".into())
}

fn of_project(hub: &Hub, project: &Project) -> Result<Vec<ListedAutomation>, Reason> {
    let workspace = workspace(hub, project)?;
    let mut all = hub.automations().state().book.listed(0).automations;
    all.retain(|listed| listed.automation.workspace == workspace);
    Ok(all)
}

fn run_of(run: &Run) -> Value {
    let outcome = match run.outcome {
        Outcome::Running => "running",
        Outcome::Done => "done",
        Outcome::Failed => "failed",
        Outcome::Skipped => "did not start",
        Outcome::Stopped => "stopped by the user",
        Outcome::Unknown => "unknown",
    };
    json!({
        "started": moment_of(run.started), "outcome": outcome, "output": run.output, "wants": run.need, "orders": run.orders,
    })
}

pub(super) fn list(hub: &Hub, project: &Project) -> Result<String, Reason> {
    let listed = shown(of_project(hub, project)?);
    Ok(foreign("the automations", &pretty(&Value::Array(listed))))
}

/// `listed` as an agent reads them.
pub(super) fn shown(listed: Vec<ListedAutomation>) -> Vec<Value> {
    (listed.into_iter())
        .map(
            |ListedAutomation {
                 automation,
                 next,
                 last,
                 gave_up,
                 needs,
                 waits,
                 mark: _,
             }| {
                let needs: Vec<Value> = needs.iter().map(run_of).collect();
                let last = last.as_ref().map(run_of);
                json!({
                    "id": automation.id, "name": automation.name, "on": automation.on, "work": automation.work,
                    "schedule": automation.schedule, "next": next.map(moment_of), "last": last,
                    "most_minutes": automation.most_minutes, "switched_off_for_failing": gave_up,
                    "waiting_for_the_user": needs, "waits_for_the_users_agreement": waits,
                })
            },
        )
        .collect()
}

fn find(hub: &Hub, project: &Project, id: &str) -> Result<Automation, Reason> {
    (of_project(hub, project)?.into_iter())
        .map(|listed| listed.automation)
        .find(|automation| automation.id == id)
        .ok_or_else(|| "This project has no automation with this id; list them with `automations`.".into())
}

pub(super) fn clock(at: &str) -> Option<Moment> {
    let (hour, minute) = at.trim().split_once(':')?;
    let (hour, minute) = (hour.parse().ok()?, minute.parse().ok()?);
    (hour < 24 && minute < 60).then(|| Moment::of(hour, minute))
}

/// The single time `date`, such as 2026-12-31, and `at` name, in the server's time.
pub(super) fn once(date: &str, at: Option<Moment>) -> Result<Schedule, Reason> {
    let wrong = "`date` is a day such as 2026-12-31 and needs `at`.";
    let at = at.ok_or(wrong)?;
    let parts: Vec<i32> = date.trim().split('-').filter_map(|part| part.parse().ok()).collect();
    let [year, month @ 1..=12, day @ 1..=31] = parts[..] else {
        return Err(wrong.into());
    };
    let clock = (i32::from(at.hour()), i32::from(at.minute()));
    let time = ide_core::clock::local_seconds((year - 1900, month - 1, day), clock).ok_or(wrong)?;
    Ok(Schedule::Once { time })
}

/// The schedule `arguments` name; none where they name nothing of one.
pub(super) fn schedule(arguments: &Value) -> Result<Option<Schedule>, Reason> {
    let number = |name: &str| arguments[name].as_u64();
    let (minutes, day, days) = (number("every_minutes"), number("day_of_month"), &arguments["days"]);
    let at = match arguments["at"].as_str() {
        Some(at) => Some(clock(at).ok_or("`at` is a time of day such as 07:30.")?),
        None => None,
    };
    if let Some(date) = arguments["date"].as_str() {
        return if minutes.is_none() && day.is_none() && days.is_null() {
            once(date, at).map(Some)
        } else {
            Err("Name `date` and `at` alone for a single time.".into())
        };
    }
    let schedule = match (minutes, at, day) {
        (Some(count), None, None) if days.is_null() => Schedule::Minutes {
            count: u32::try_from(count).unwrap_or(u32::MAX),
        },
        (None, Some(at), Some(day)) if days.is_null() => Schedule::Month {
            day: u8::try_from(day).unwrap_or(u8::MAX),
            at,
        },
        (None, Some(at), None) => {
            let named = days.as_array().into_iter().flatten().map(|day| {
                let at = DAYS.iter().zip(Weekday::ALL).find(|(name, _)| day == **name);
                at.map(|(_, day)| day).ok_or_else(|| format!("There is no day {day}."))
            });
            Schedule::Day {
                at,
                days: named.collect::<Result<_, _>>()?,
            }
        }
        (None, None, None) if days.is_null() => return Ok(None),
        _ => return Err("Name `every_minutes`, or `at` with `days` or `day_of_month` if you like.".into()),
    };
    if schedule.is_valid() {
        Ok(Some(schedule))
    } else {
        Err("There is no such schedule.".into())
    }
}

fn schedule_words(schedule: &Schedule) -> String {
    let clock = |at: &Moment| format!("{:02}:{:02}", at.hour(), at.minute());
    match schedule {
        Schedule::Minutes { count } => tf("Alle {} Minuten", &[&count.to_string()]),
        Schedule::Day { at, days } if days.is_empty() || days.len() == Weekday::ALL.len() => {
            tf("Täglich um {}", &[&clock(at)])
        }
        Schedule::Day { at, days } => {
            let names = [
                t("Montag"),
                t("Dienstag"),
                t("Mittwoch"),
                t("Donnerstag"),
                t("Freitag"),
                t("Samstag"),
                t("Sonntag"),
            ];
            let named = Weekday::ALL.iter().zip(names).filter(|(day, _)| days.contains(day));
            let named: Vec<&str> = named.map(|(_, name)| name).collect();
            tf("{} um {}", &[&named.join(", "), &clock(at)])
        }
        Schedule::Month { day, at } => tf("Monatlich am {}. um {}", &[&day.to_string(), &clock(at)]),
        Schedule::Once { time } => tf("Einmal am {}", &[&moment_of(*time)]),
        Schedule::Unknown => t("Zeitplan einer neueren Version").to_owned(),
    }
}

/// The mode an agent works in on a prompt of one within `bounds`, where nobody may be there to answer: `wanted` if it is
/// no freer, else the closest one that is not. A caller nobody knows the mode of counts as one that asks.
fn mode(agent: &Agent, wanted: Option<&str>, bounds: Bounds) -> Result<String, Reason> {
    let most = match bounds.freedom {
        Some(freedom) if bounds.sandboxed => freedom.without_sandbox(),
        Some(freedom) => freedom,
        None => Freedom::Ask,
    };
    if matches!(agent, Agent::Acp(_)) && most != Freedom::Full {
        return Err(Reason::from(format!(
            "The modes of `{}` are not known here, so it could work with more freedom than you have; take claude, codex or opencode.",
            agent.id()
        )));
    }
    let fits = |mode: &str| Freedom::of(agent.id(), mode).is_some_and(|freedom| freedom <= most);
    match wanted {
        Some(mode) if fits(mode) => Ok(mode.to_owned()),
        Some(mode) => Err(Reason::from(format!(
            "The mode `{mode}` is unknown or lets the agent do more than you may."
        ))),
        None => (most.modes_of(agent.id()).into_iter())
            .find(|mode| fits(mode))
            .map(str::to_owned)
            .ok_or_else(|| "This agent has no mode as careful as yours.".into()),
    }
}

/// The order or the intake of issues `call` names; none where it names neither.
fn factory_work(arguments: &Value, kept: Option<&Work>) -> Result<Option<Work>, Reason> {
    let (goal, issues) = (
        arguments["order"].as_str().unwrap_or_default(),
        arguments["issues"].as_u64(),
    );
    if let Some(most) = issues {
        if !goal.trim().is_empty() {
            return Err("Name either `order` or `issues`.".into());
        }
        let most = u32::try_from(most).unwrap_or(u32::MAX);
        let work = Work::Issues { most };
        return if work.is_valid() {
            Ok(Some(work))
        } else {
            Err(format!("`issues` is 1 to {MOST_ISSUES}.").into())
        };
    }
    let (text, criteria, full) = match kept {
        Some(Work::Order { text, criteria, full }) => (text.as_str(), criteria.as_str(), *full),
        _ if goal.trim().is_empty() => return Ok(None),
        _ => ("", "", false),
    };
    let text = if goal.trim().is_empty() { text } else { goal };
    Ok(Some(Work::Order {
        text: text.to_owned(),
        criteria: (arguments["criteria"].as_str()).unwrap_or(criteria).to_owned(),
        full: arguments["full"].as_bool().unwrap_or(full),
    }))
}

fn work(hub: &Hub, call: &Call, who: &Who, before: Option<&Automation>) -> Result<Work, Reason> {
    let named = |name: &str| Some(call.text(name)).filter(|text| !text.trim().is_empty());
    let kept = before.map(|before| &before.work);
    let runs = named("script").is_some() || named("prompt").is_some();
    if let Some(work) = factory_work(&call.arguments, kept.filter(|_| !runs))? {
        return if runs {
            Err("Name one of `script`, `prompt`, `order` and `issues`.".into())
        } else if hub.factory().may_run() {
            Ok(work)
        } else {
            Err("This server has no Software Factory, so it makes no orders.".into())
        };
    }
    let (agent, text, wanted) = match (named("script"), named("prompt"), kept) {
        (Some(_), Some(_), _) => return Err("Name either `script` or `prompt`.".into()),
        (Some(text), None, kept) => {
            let again_at_limit = matches!(
                kept,
                Some(Work::Script {
                    again_at_limit: true,
                    ..
                })
            );
            return Ok(Work::Script {
                text: text.to_owned(),
                again_at_limit,
            });
        }
        (None, prompt, Some(Work::Prompt { agent, text, mode })) => {
            let agent = named("agent").unwrap_or(agent);
            let mode = named("mode").or(mode.as_deref().filter(|_| named("agent").is_none()));
            (agent, prompt.unwrap_or(text), mode)
        }
        (None, prompt, Some(Work::Session(session))) => {
            let agent = named("agent").or(session.agent.as_deref()).unwrap_or_default();
            let mode = named("mode").or(session.mode.as_deref().filter(|_| named("agent").is_none()));
            (agent, prompt.unwrap_or(&session.text), mode)
        }
        (None, Some(text), _) => {
            let agent = named("agent").ok_or("A prompt needs its `agent`.")?;
            (agent, text, named("mode"))
        }
        (None, None, Some(kept)) => return Ok(kept.clone()),
        (None, None, None) => {
            return Err("A new automation needs a `script`, a `prompt`, an `order` or `issues`.".into());
        }
    };
    let found = catalogue::agent(agent).ok_or_else(|| format!("There is no agent `{agent}`."))?;
    let mode = Some(mode(&found, wanted, threads::bounds(hub, who, &running(hub)?)?)?);
    let (agent, text) = (agent.to_owned(), text.to_owned());
    Ok(match kept {
        Some(Work::Session(session)) => Work::Session(Connected {
            agent: Some(agent),
            mode,
            text,
            ..session.clone()
        }),
        _ => Work::Prompt { agent, text, mode },
    })
}

/// The change `call` asks for.
fn change(hub: &Hub, call: &Call, who: &Who, project: &Project) -> Result<Change, Reason> {
    let id = call.text("id");
    let before = if id.is_empty() && call.tool.name == "set_automation" {
        None
    } else {
        Some(find(hub, project, id)?)
    };
    if call.tool.name != "set_automation" {
        let after = before.clone().ok_or("Name the automation.")?;
        return Ok(Change { before, after });
    }
    let kept = before.as_ref();
    let name = Some(call.text("name").trim()).filter(|name| !name.is_empty());
    let after = Automation {
        id: kept.map_or_else(|| ThreadId::new().to_string(), |kept| kept.id.clone()),
        name: name
            .or(kept.map(|kept| kept.name.as_str()))
            .ok_or("A new automation needs a `name`.")?
            .to_owned(),
        workspace: workspace(hub, project)?,
        work: work(hub, call, who, kept)?,
        schedule: schedule(&call.arguments)?
            .or(kept.map(|kept| kept.schedule.clone()))
            .ok_or("A new automation needs `every_minutes` or `at`.")?,
        on: (call.arguments.get("on").and_then(Value::as_bool))
            .or(kept.map(|kept| kept.on))
            .unwrap_or(true),
        most_minutes: (call.arguments.get("most_minutes").and_then(Value::as_u64))
            .map(|minutes| u32::try_from(minutes).unwrap_or(u32::MAX))
            .or(kept.and_then(|kept| kept.most_minutes)),
    };
    Ok(Change { before, after })
}

fn prompt_words(hub: &Hub, agent: &str, mode: Option<&str>) -> String {
    let last = || {
        let title = t("Zuletzt gewählter");
        let now = crate::launching::mode_of(hub.work().tabs(), agent);
        now.map_or_else(|| title.to_owned(), |now| format!("{title} ({now})"))
    };
    let mode = mode.map_or_else(last, str::to_owned);
    tf("Ein Prompt an {} im Modus „{}“.", &[&catalogue::name(agent), &mode])
}

pub(super) fn agree(hub: &Hub, call: &Call, who: &Who, project: &Project) -> Result<(Words, Change), Reason> {
    let change = change(hub, call, who, project)?;
    let automation = &change.after;
    let named = [who.name.as_str(), &automation.name, &project.name];
    let title = match call.tool.name {
        "run_automation" => tf("Darf „{}“ die Automation „{}“ in „{}“ jetzt ausführen?", &named),
        "remove_automation" => tf("Darf „{}“ die Automation „{}“ in „{}“ löschen?", &named),
        _ if change.before.is_some() => tf("Darf „{}“ die Automation „{}“ in „{}“ ändern?", &named),
        _ => tf("Darf „{}“ die Automation „{}“ in „{}“ anlegen?", &named),
    };
    let work = match &automation.work {
        Work::Script { .. } => t("Ein Skript, mit deinen Rechten auf dem Server.").to_owned(),
        Work::Prompt { agent, mode, .. } => prompt_words(hub, agent, mode.as_deref()),
        Work::Session(session) => {
            let agent = session.agent.as_deref().unwrap_or_default();
            let waits = t("Nutzt verbundene Dienste und wartet nach jeder Änderung auf deine Bestätigung.");
            format!("{} {waits}", prompt_words(hub, agent, session.mode.as_deref()))
        }
        Work::Order { full: false, .. } => t("Ein Einzelauftrag, den die Software Factory umsetzt.").to_owned(),
        Work::Order { full: true, .. } => t("Ein Auftrag mit Planer und Prüfer in der Software Factory.").to_owned(),
        Work::Issues { most } => tf(
            "Bis zu {} von einem Maintainer freigegebene Issues je Lauf, je eines als Einzelauftrag.",
            &[&most.to_string()],
        ),
        Work::Distant(work) => tf(
            "Ein Einzelauftrag im Projekt „{}“ auf {}, der ihn erlauben muss.",
            &[&work.project_name, &work.server_name],
        ),
        Work::Connected(_) => {
            t("Nutzt verbundene Dienste und wartet nach jeder Änderung auf deine Bestätigung.").to_owned()
        }
        Work::Reminder { .. } | Work::Brief(_) => {
            return Err("Only the central workspace has work of this kind.".into());
        }
        Work::Unknown => return Err("A newer version made this automation; only the user can change it.".into()),
    };
    let when = if automation.on {
        schedule_words(&automation.schedule)
    } else {
        t("Läuft nicht nach Zeitplan.").to_owned()
    };
    let shown = match &automation.work {
        Work::Order { text, criteria, .. } if !criteria.trim().is_empty() => format!("{text}\n\n{criteria}"),
        work => work.text().to_owned(),
    };
    let text = if call.tool.name == "remove_automation" || shown.is_empty() {
        None
    } else {
        Some(whole(
            &shown,
            "Write the script into a file of the project and run that, or shorten the prompt.",
        )?)
    };
    let words = Words {
        title,
        detail: format!("{work}\n{when}"),
        command: text,
        always: None,
    };
    Ok((words, change))
}

pub(super) fn run(hub: &Arc<Hub>, call: &Call, project: &Project, change: &Change) -> Result<String, Reason> {
    let now = match &change.before {
        Some(before) => Some(find(hub, project, &before.id)?),
        None => None,
    };
    if now != change.before {
        return Err("The automation changed while the user was asked, so nothing was done. Call this again.".into());
    }
    let id = change.after.id.clone();
    let (asked, done) = match call.tool.name {
        "run_automation" => (
            Asked::Run {
                id,
                once: ThreadId::new().to_string(),
                dry: false,
            },
            "It runs; `automations` shows how it ended.".to_owned(),
        ),
        "remove_automation" => (Asked::Remove { id }, "Removed.".to_owned()),
        _ => (
            Asked::Set {
                automation: change.after.clone(),
            },
            format!("The server keeps automation {id}."),
        ),
    };
    call.go_on()?;
    automations::answer(hub, asked, automations::By::Agent)
        .map_err(|why| Reason::from(foreign("the error", &why.reason)))?;
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_schedule_is_read_from_its_parts_and_nonsense_is_refused() {
        let at = Moment::of(7, 30);
        for (arguments, wanted) in [
            (json!({}), None),
            (json!({"every_minutes": 15}), Some(Schedule::Minutes { count: 15 })),
            (json!({"at": "07:30"}), Some(Schedule::Day { at, days: Vec::new() })),
            (
                json!({"at": "7:30", "days": ["mon", "fri"]}),
                Some(Schedule::Day {
                    at,
                    days: vec![Weekday(1), Weekday(5)],
                }),
            ),
            (
                json!({"at": "07:30", "day_of_month": 31}),
                Some(Schedule::Month { day: 31, at }),
            ),
        ] {
            assert_eq!(schedule(&arguments), Ok(wanted), "{arguments}");
        }
        for wrong in [
            json!({"every_minutes": 0}),
            json!({"at": "24:00"}),
            json!({"at": "07:30", "days": ["monday"]}),
            json!({"days": ["mon"]}),
            json!({"at": "07:30", "every_minutes": 5}),
            json!({"at": "07:30", "day_of_month": 300}),
        ] {
            assert!(schedule(&wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn an_order_keeps_what_a_change_leaves_out() {
        let kept = Work::Order {
            text: "Update the packages".into(),
            criteria: "Tests pass".into(),
            full: false,
        };
        let changed = factory_work(&json!({"full": true}), Some(&kept));
        let wanted = Work::Order {
            text: "Update the packages".into(),
            criteria: "Tests pass".into(),
            full: true,
        };
        assert_eq!(changed, Ok(Some(wanted)));
        let issues = factory_work(&json!({"issues": 3}), Some(&kept));
        assert_eq!(issues, Ok(Some(Work::Issues { most: 3 })));
        assert!(factory_work(&json!({"issues": 0}), None).is_err());
        assert!(factory_work(&json!({"issues": 1, "order": "x"}), None).is_err());
        assert_eq!(factory_work(&json!({}), None), Ok(None));
    }

    #[test]
    fn a_prompt_works_with_no_more_freedom_than_its_author() {
        let within = |freedom, sandboxed| Bounds { freedom, sandboxed };
        let edits = within(Some(Freedom::Edits), false);
        assert_eq!(mode(&Agent::Claude, None, edits), Ok("acceptEdits".into()));
        assert_eq!(mode(&Agent::Claude, Some("plan"), edits), Ok("plan".into()));
        assert!(mode(&Agent::Claude, Some("bypassPermissions"), edits).is_err());
        assert!(mode(&Agent::Claude, Some("made-up"), edits).is_err());
        let boxed = within(Some(Freedom::Full), true);
        assert_eq!(mode(&Agent::Claude, None, boxed), Ok("acceptEdits".into()));
        let unknown = within(None, false);
        assert_eq!(mode(&Agent::Claude, None, unknown), Ok("default".into()));
        let full = within(Some(Freedom::Full), false);
        assert_eq!(mode(&Agent::Claude, None, full), Ok("bypassPermissions".into()));
    }
}
