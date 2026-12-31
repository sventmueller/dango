//! What the central workspace does by itself (docs/phase-43.md, E631): reminders, which post a notice and run nothing,
//! and reports, which `briefs` writes. The agent sets the first and only proposes the second.

use std::sync::Arc;
use std::time::Duration;

use ide_agent_host::notify::Notice;
use ide_automations::wire::AutomationList;
use ide_automations::{Automation, Brief, Ending, NotSet, Run as Ran, Schedule, Source, Work};
use ide_central::plans::{MOST, PROPOSED, offered};
use ide_central::wire::{Event, Marks, PlanTemplate, Plans, ProjectPlans, ProjectRef};
use ide_connectors::rights::{Part, beforehand};
use ide_wire::{Refusal, refusal};
use serde_json::Value;
use splat_i18n::{t, tf};

use super::kept::{self, Kept, Run, during};
use super::tools::{Answer, Refused};
use super::{briefs, projects_of, services};
use crate::automation_book::now;
use crate::hub::Hub;
use crate::limited::reader::plain;
use crate::tabs::Workspace;
use crate::tools::for_central;

/// How long the thread sleeps at most, so it notices a clock that was set and a machine that slept.
const NAP: Duration = Duration::from_secs(20);
/// The most characters of the name of a reminder.
const NAME: usize = 80;
/// The most characters of a reminder that may repeat what somebody else wrote.
const REPEATED: usize = 300;

fn refused(why: &str) -> Refusal {
    Refusal::coded(refusal::FAILED, why)
}

pub(super) fn gone() -> Refusal {
    Refusal::coded(refusal::GONE, t("Diese Automation gibt es auf dem Server nicht mehr."))
}

/// Runs what is due from now on.
pub(super) fn start(hub: &Arc<Hub>) {
    let (hub, central) = (Arc::downgrade(hub), Arc::clone(hub.central()));
    let work = move || {
        loop {
            let Some(served) = hub.upgrade() else { return };
            let nap = round(&served);
            drop(served);
            central.plans.wait(nap);
        }
    };
    if let Err(unstarted) = ide_core::thread::detach("server-central-plans", work) {
        ide_core::diag::report("the plans of the central workspace", unstarted.error);
    }
}

/// Starts what is due; how long nothing else is.
pub(super) fn round(hub: &Arc<Hub>) -> Duration {
    hub.central().look_at_quiet();
    let hand = hub.central().enter();
    if hand.is_err() || !hub.central().is_on() {
        return NAP;
    }
    let now = now();
    let due = kept::where_any(hub, |kept| {
        let book = &mut kept.plans.book;
        let is_due = book.next().is_some_and(|due| due <= now);
        let due = if is_due { book.take_due(now) } else { Vec::new() };
        Ok((due, book.next()))
    });
    let (due, next) = due.unwrap_or_default();
    for (automation, _) in due {
        begin(hub, automation, now);
    }
    let until = next.map_or(NAP, |next| Duration::from_secs(next.saturating_sub(now)));
    until.clamp(Duration::from_millis(200), NAP)
}

/// Has the run of `automation` that began at `started` do its work.
fn begin(hub: &Arc<Hub>, automation: Automation, started: u64) {
    match &automation.work {
        Work::Reminder { text, private } => {
            let body = if *private {
                t("In der Zentrale steht, woran.")
            } else {
                text.as_str()
            };
            hub.central().quiet.remind(&Notice {
                key: format!("reminder {}", automation.id),
                title: t("Erinnerung").to_owned(),
                body: body.to_owned(),
            });
            let ended = kept::with(hub, |kept| {
                forget_earlier(kept, &automation.id, started);
                let times = (started, now());
                kept.plans.book.end(&automation.id, times, Ending::found(text.clone()));
                Ok(())
            });
            if let Err(why) = ended {
                ide_core::diag::report("keeping a reminder", why.reason);
            }
            changed(hub);
        }
        Work::Brief(_) => briefs::begin(hub, automation, started),
        _ => {}
    }
}

/// What earlier runs of the plan `id` brought no longer waits for the user.
pub(super) fn forget_earlier(kept: &mut Kept, id: &str, started: u64) {
    let runs = kept.plans.book.runs(id).map(|runs| runs.runs).unwrap_or_default();
    for run in runs.iter().filter(|run| run.started != started && run.need.is_some()) {
        kept.plans.book.wants(id, run.started, None);
    }
}

/// Tells the user's app and the overview that a plan or a run of one changed.
pub(super) fn changed(hub: &Hub) {
    super::tell(hub, &Event::PlansChanged {});
    hub.central().stir();
    hub.central().plans.ring();
}

/// Tells the user that the report `id` failed too often.
pub(super) fn tell_stopped(hub: &Hub, id: &str, name: &str) {
    hub.agents().post_notice(&Notice {
        key: format!("report {id}"),
        title: tf("Automation „{}“ ausgeschaltet", &[name]),
        body: t("Sie ist mehrmals in Folge fehlgeschlagen.").to_owned(),
    });
}

pub(super) fn offset() -> i32 {
    let ahead = ide_core::clock::local_tm(now()).map_or(0, |tm| tm.tm_gmtoff / 60);
    i32::try_from(ahead).unwrap_or_default()
}

/// Its own reminders and reports.
pub(super) fn own(hub: &Hub) -> Option<AutomationList> {
    kept::where_any(hub, |kept| Ok(kept.plans.book.listed(offset())))
}

pub(super) fn read(hub: &Hub) -> Result<Plans, Refusal> {
    let own = own(hub).map(|listed| listed.automations).unwrap_or_default();
    let central = hub.central().book()?.central().to_owned();
    let reach = hub.mac_sources().reach();
    let is_new = |automation: &Automation| !own.iter().any(|entry| entry.automation.id == automation.id);
    let templates = offered(&central)
        .into_iter()
        .filter(|(_, automation)| is_new(automation));
    let templates = templates.map(|(template, mut automation)| {
        if let Work::Brief(brief) = &mut automation.work {
            (brief.calendar, brief.messages) = (reach.calendar, reach.messages);
        }
        PlanTemplate {
            name: template.name().to_owned(),
            about: template.about().to_owned(),
            automation,
        }
    });
    let templates = templates.collect();
    let listed = hub.automations().state().book.listed(offset());
    let projects = visible(hub)?;
    let of = |id: &str| {
        let automations = listed.automations.iter();
        automations
            .filter(|entry| entry.automation.workspace == id)
            .cloned()
            .collect()
    };
    let projects = projects.into_iter().map(|project| ProjectPlans {
        automations: of(&project.id),
        project: ProjectRef {
            workspace: project.id,
            name: project.name,
            path: project.path,
        },
    });
    Ok(Plans {
        offset: listed.offset,
        projects: projects.filter(|project| !project.automations.is_empty()).collect(),
        own,
        templates,
        paused: listed.paused,
    })
}

/// The projects the central workspace may look into.
pub(super) fn visible(hub: &Hub) -> Result<Vec<Workspace>, Refusal> {
    let mut projects = projects_of(hub);
    let book = hub.central().book()?;
    projects.retain(|project| book.sees(&project.id, &project.folder));
    Ok(projects)
}

/// Does `work` with the plans and tells of the change.
fn alter<T>(hub: &Hub, work: impl FnOnce(&mut Kept) -> T) -> Result<T, Refusal> {
    let done = kept::with(hub, |kept| Ok(work(kept)))?;
    changed(hub);
    Ok(done)
}

/// Whether there is room for one more plan beside `id`.
fn has_room(kept: &Kept, id: &str) -> bool {
    kept.plans.book.get(id).is_some() || kept.plans.book.listed(0).automations.len() < MOST
}

/// Takes `automation` from the user's own app, which agrees with it to all it reads.
pub(super) fn set(hub: &Hub, mut automation: Automation) -> Result<(), Refusal> {
    automation.workspace = hub.central().book()?.central().to_owned();
    automation.name = automation.name.trim().to_owned();
    match &mut automation.work {
        // The user read it now, whoever wrote it.
        Work::Reminder { private, .. } => *private = false,
        Work::Brief(_) => {}
        _ => {
            return Err(refused(t(
                "In der Zentrale laufen nur Erinnerungen und Berichte für dich.",
            )));
        }
    }
    let mark = briefs::mark(hub, &automation);
    alter(hub, |kept| {
        if !has_room(kept, &automation.id) {
            return Err(NotSet::TooMany);
        }
        kept.plans.book.set(automation.clone(), now())?;
        if let Some(Ok((mark, _))) = &mark {
            kept.plans.book.agree(&automation.id, mark.clone(), now());
        }
        Ok(())
    })?
    .map_err(|why| refused(why.words()))?;
    if let Some(Err(why)) = mark {
        let why = tf("Die Automation ist gespeichert, läuft aber noch nicht: {}", &[&why.0]);
        return Err(refused(&why));
    }
    Ok(())
}

pub(super) fn switch(hub: &Hub, id: &str, on: bool) -> Result<(), Refusal> {
    let switched = alter(hub, |kept| {
        let book = &mut kept.plans.book;
        let waits = |book: &ide_automations::Book| {
            let needs = book.get(id).is_some_and(|kept| kept.work.needs_consent());
            needs && book.agreed(id).is_none()
        };
        if on && waits(book) {
            return Err(refused(t(
                "Lies diesen Bericht zuerst durch und speichere ihn. Damit stimmst du allem zu, was er liest.",
            )));
        }
        book.switch(id, on, now()).map_err(|why| refused(why.words()))
    })??;
    switched.then_some(()).ok_or_else(gone)
}

pub(super) fn remove(hub: &Hub, id: &str) -> Result<(), Refusal> {
    let removed = alter(hub, |kept| kept.plans.remove(id))?;
    removed.map_err(|error| refused(&error.to_string()))
}

/// Runs the plan `id` once now.
pub(super) fn run(hub: &Arc<Hub>, id: &str) -> Result<(), Refusal> {
    if !hub.central().is_on() {
        return Err(refused(t("Die Zentrale ist ausgeschaltet.")));
    }
    let now = now();
    let (begun, is_there) = alter(hub, |kept| {
        let begun = kept.plans.book.begin(id, now);
        (begun, kept.plans.book.get(id).is_some())
    })?;
    match begun {
        Some((automation, _)) => begin(hub, automation, now),
        None if is_there => return Err(Refusal::coded(refusal::RUNNING, t("Die Automation läuft gerade."))),
        None => return Err(gone()),
    }
    Ok(())
}

/// The user saw what the run of `id` that began at `started` brought; a reminder for a single time is done with then.
pub(super) fn see(hub: &Hub, id: &str, started: u64) -> Result<(), Refusal> {
    let seen = alter(hub, |kept| {
        kept.plans.book.wants(id, started, None);
        let is_done = kept.plans.book.get(id).is_some_and(|plan| {
            let is_single = matches!(plan.schedule, Schedule::Once { .. });
            is_single && !plan.on && matches!(plan.work, Work::Reminder { .. })
        });
        if is_done { kept.plans.remove(id) } else { Ok(()) }
    })?;
    seen.map_err(|error| refused(&error.to_string()))
}

/// The run of `id` that began at `started`, or the last one.
pub(super) fn ran(hub: &Hub, id: &str, started: Option<u64>) -> Result<Ran, Refusal> {
    let found = kept::where_any(hub, |kept| {
        let book = &kept.plans.book;
        let run = match started {
            Some(started) => book.run(id, started),
            None => book.last(id),
        };
        Ok(run.cloned())
    });
    found.flatten().ok_or_else(gone)
}

fn text<'a>(arguments: &'a Value, name: &str) -> &'a str {
    arguments[name].as_str().unwrap_or_default().trim()
}

/// Sets a reminder for the agent, which the user sees at once and can remove.
pub(super) fn remind(hub: &Hub, run: &Run, arguments: &Value) -> Result<Answer, Refused> {
    let wanted = text(arguments, "text");
    let schedule = for_central::schedule(arguments).map_err(String::from)?;
    let central = hub.central().book()?.central().to_owned();
    let (due, text) = during(hub, run, |kept| {
        let said = kept.history.last_input();
        let is_said = said.is_some_and(|said| said.text.contains(wanted));
        let marks = kept.history.marks();
        let text = if marks.foreign && !is_said {
            plain(wanted, REPEATED)
        } else {
            wanted.to_owned()
        };
        let first = text.lines().next().unwrap_or_default();
        let automation = Automation {
            id: crate::tabs::new_id(),
            name: first.chars().take(NAME).collect(),
            workspace: central,
            work: Work::Reminder {
                text: text.clone(),
                private: !marks.is_none() && !is_said,
            },
            schedule,
            on: true,
            most_minutes: None,
        };
        let due = automation.schedule.next(now());
        let set = if has_room(kept, &automation.id) {
            kept.plans.book.set(automation, now())
        } else {
            Err(NotSet::TooMany)
        };
        Ok(set.map(|()| (due, text)))
    })?
    .map_err(|why| match why {
        NotSet::Past => "This time has passed.".to_owned(),
        NotSet::TooMany => "There are too many reminders already.".to_owned(),
        _ => "The text is missing or too long, or there is no such time.".to_owned(),
    })?;
    changed(hub);
    let when = due.map(for_central::moment).unwrap_or_default();
    Ok(Answer {
        text: format!("The reminder is set; it comes next at {when}."),
        marks: Marks::default(),
        step: Some(tf("Erinnerung für {} gesetzt: {}", &[&when, &text])),
    })
}

/// Proposes a report to the user, who has to set it themself before it ever runs.
pub(super) fn propose(hub: &Hub, run: &Run, arguments: &Value) -> Result<Answer, Refused> {
    let mut brief = Brief {
        text: text(arguments, "text").to_owned(),
        ..Brief::default()
    };
    for read in arguments["reads"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        match read {
            "projects" => brief.projects = true,
            "calendar" => brief.calendar = true,
            "messages" => brief.messages = true,
            source => brief.sources.push(self::source(hub, source)?),
        }
    }
    let name = text(arguments, "name");
    let automation = Automation {
        id: crate::tabs::new_id(),
        name: name.lines().next().unwrap_or_default().chars().take(NAME).collect(),
        workspace: hub.central().book()?.central().to_owned(),
        work: Work::Brief(brief),
        schedule: for_central::repeats(arguments).map_err(String::from)?,
        on: false,
        most_minutes: None,
    };
    let shown = automation.name.clone();
    let set = during(hub, run, |kept| {
        let listed = kept.plans.book.listed(0).automations;
        if listed.iter().filter(|entry| entry.waits).count() >= PROPOSED {
            return Ok(Err(NotSet::TooMany));
        }
        Ok(kept.plans.book.set(automation, now()))
    })?;
    set.map_err(|why| match why {
        NotSet::TooMany => "Too many proposals wait for the user already; have them decide on those first.",
        _ => "A name, a text and at least one thing to read are needed.",
    })?;
    changed(hub);
    Ok(Answer {
        text: "It is proposed to the user and runs only once they agreed to it.".to_owned(),
        marks: Marks::default(),
        step: Some(tf("Bericht „{}“ vorgeschlagen", &[&shown])),
    })
}

/// The reading action `written` names as an object.
fn source(hub: &Hub, written: &str) -> Result<Source, Refused> {
    let wrong = "`reads` holds `projects`, `calendar`, `messages` or an object with `connection`, `action` and `arguments` as text.";
    let named: Value = serde_json::from_str(written).map_err(|_| wrong)?;
    let fixed = (named.get("arguments").and_then(Value::as_object))
        .cloned()
        .unwrap_or_default();
    let of = (text(&named, "connection"), text(&named, "action"));
    let wanted = services::want(hub, of, Value::Object(fixed.clone()), Marks::default())?;
    let part = Part::Source {
        carries: false,
        roams: false,
    };
    beforehand(part, &wanted.used)?;
    Ok(Source {
        connection: wanted.connection.id,
        action: wanted.action.name,
        arguments: fixed,
        news: false,
    })
}
