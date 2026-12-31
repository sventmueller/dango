//! Automations with connected services (docs/phase-42.md, E612, E615): who may set, switch on and start them, and the
//! user's agreement, which holds for exactly what it was given for.

use std::fmt;
use std::sync::Arc;

use ide_automations::wire::{AutomationList, Call};
use ide_automations::{Automation, Ending, Marks, Run, Work};
use ide_core::LockRepairing;
use ide_secrets::SecretError;
use ide_wire::{Refusal, refusal};
use splat_i18n::{t, tf};

use super::{By, place_of, prompt};
use crate::automation_book::{Agreements, RunId, now};
use crate::automation_rights::{Own, automated};
use crate::hub::Hub;
use crate::limited::agents::Agent;
use crate::limited::{news, run as task, session};
use crate::tabs::place::Place;

/// The account of what the user agreed to, which stands among the secrets so that no other program changes it.
const AGREED: &str = "automation-agreements";

fn has_services(automation: &Automation) -> bool {
    automation.work.services().is_some()
}

/// Takes up what the user agreed to before this server started, once its secrets can be read.
pub(super) fn remember(hub: &Hub) {
    if matches!(hub.automations().state().agreements, Agreements::Kept(_)) {
        return;
    }
    let Some(secrets) = hub.connectors().secrets.get() else {
        return;
    };
    let read = secrets.get(AGREED);
    let mut state = hub.automations().state();
    match read {
        Ok(_) if matches!(state.agreements, Agreements::Kept(_)) => {}
        Ok(kept) => {
            // Without a readable list the user agreed to nothing, and the next agreement starts it anew.
            let marks = kept.and_then(|kept| {
                serde_json::from_str::<Marks>(&kept)
                    .inspect_err(|error| ide_core::diag::report("reading what automations may do", error))
                    .ok()
            });
            let marks = marks.unwrap_or_default();
            state.book.remember(marks.clone());
            state.agreements = Agreements::Kept(marks);
        }
        Err(error) => {
            if state.agreements == Agreements::Unread {
                ide_core::diag::report("reading what automations may do", error);
                state.agreements = Agreements::Unreadable;
            }
        }
    }
}

/// Why what the user agreed to is not kept.
#[derive(Debug)]
enum NotKept {
    NoSecrets,
    /// What stands there could not be read, so it is not replaced.
    Unread,
    Secret(SecretError),
    Unwritten(serde_json::Error),
}

impl fmt::Display for NotKept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotKept::NoSecrets => f.write_str("this server keeps no secrets"),
            NotKept::Unread => f.write_str("what automations may do cannot be read"),
            NotKept::Secret(error) => error.fmt(f),
            NotKept::Unwritten(error) => error.fmt(f),
        }
    }
}

/// Keeps what the user agreed to as it stands in the book by now.
fn kept(hub: &Hub) -> Result<(), NotKept> {
    let secrets = hub.connectors().secrets.get().ok_or(NotKept::NoSecrets)?;
    let _turn = secrets.turn(AGREED);
    let marks = {
        let state = hub.automations().state();
        let Agreements::Kept(before) = &state.agreements else {
            return Err(NotKept::Unread);
        };
        if before == state.book.marks() {
            return Ok(());
        }
        state.book.marks().clone()
    };
    let text = serde_json::to_string(&marks).map_err(NotKept::Unwritten)?;
    secrets.set(AGREED, &text).map_err(NotKept::Secret)?;
    hub.automations().state().agreements = Agreements::Kept(marks);
    Ok(())
}

/// Has an agreement that ended forgotten for good; what is not read yet still has its mark compared before it counts.
pub(super) fn keep(hub: &Hub) {
    if matches!(hub.automations().state().agreements, Agreements::Kept(_))
        && let Err(why) = kept(hub)
    {
        ide_core::diag::report("keeping what automations may do", why);
    }
}

/// Leaves out of `listed` what `by` may not read, and gives the user's app what [`Call::Agree`] takes.
pub(super) fn show(hub: &Hub, listed: &mut AutomationList, by: By) {
    let By::Client { proven, .. } = by else { return };
    if !proven {
        listed.automations.retain(|one| !has_services(&one.automation));
        return;
    }
    for one in &mut listed.automations {
        if one.waits && has_services(&one.automation) {
            let place = place_of(hub, &one.automation).map_err(|why| task::Failed::from(why.0));
            let stands = place.and_then(|place| task::mark(hub, &one.automation, &place.folder, false));
            // Agreeing tells the user why it cannot be.
            let stands = stands.inspect_err(|why| ide_core::diag::report("marking an automation to agree to", why));
            one.mark = stands.ok().map(|stands| stands.mark);
        }
    }
}

/// Refuses `call` of a client that is not the user's own app where it is about an automation with connected services,
/// and of one that would lose or start what it does not know.
pub(super) fn may(hub: &Hub, call: &Call, by: By) -> Result<(), Refusal> {
    if matches!(call, Call::Set { automation } if automation.work.is_central()) {
        let why = t("Erinnerungen und Berichte für dich setzt du in der Zentrale.");
        return Err(Refusal::coded(refusal::FAILED, why));
    }
    let kept = |id: &str| hub.automations().state().book.get(id).is_some_and(has_services);
    let has_any = || {
        let listed = hub.automations().state().book.listed(0);
        listed.automations.iter().any(|one| has_services(&one.automation))
    };
    let is_about = match call {
        Call::Set { automation } => has_services(automation) || kept(&automation.id),
        Call::Agree { .. } => true,
        Call::Remove { id }
        | Call::Switch { id, .. }
        | Call::Run { id, .. }
        | Call::Output { id, .. }
        | Call::Runs { id }
        | Call::Seen { id, .. } => kept(id),
        Call::Pause { .. } => has_any(),
        Call::List {} | Call::Project { .. } | Call::Release { .. } | Call::Targets {} => false,
    };
    let is_users = match by {
        By::Agent => !matches!(call, Call::Agree { .. }),
        By::Client { proven, .. } => proven,
    };
    if is_about && !is_users {
        return Err("only the user's own app reaches automations with connected services".into());
    }
    let touches = match call {
        Call::Set { automation } => has_services(automation) || kept(&automation.id),
        Call::Switch { id, on: true } | Call::Run { id, .. } => kept(id),
        _ => false,
    };
    if touches && matches!(by, By::Client { knows: false, .. }) {
        let why =
            t("Diese Automation nutzt verbundene Dienste. Aktualisiere die App, um sie zu ändern oder zu starten.");
        return Err(Refusal::coded(refusal::FAILED, why));
    }
    Ok(())
}

/// Keeps that the user agreed to `automation`, which their app just set or showed them as it was when `seen` was its mark.
pub(super) fn agree(hub: &Hub, automation: &Automation, seen: Option<&str>) -> Result<(), Refusal> {
    if !has_services(automation) {
        return Ok(());
    }
    // As the book keeps it.
    let automation = &Automation {
        name: automation.name.trim().to_owned(),
        ..automation.clone()
    };
    let place = place_of(hub, automation).map_err(|why| Refusal::coded(refusal::FAILED, why.0))?;
    let marked = task::mark(hub, automation, &place.folder, true);
    let stands = marked.map_err(|why| {
        let why = tf(
            "Die Automation ist gespeichert, läuft aber noch nicht: {}",
            &[&why.to_string()],
        );
        Refusal::coded(refusal::FAILED, why)
    })?;
    if let Work::Connected(work) = &automation.work
        && let Some(agent) = work.agent.as_deref().and_then(Agent::of)
    {
        hub.connectors().agents.want(agent);
    }
    let changed = || {
        let why =
            t("Inzwischen hat sich etwas geändert, das du bestätigen wolltest. Sieh die Automation noch einmal durch.");
        Refusal::coded(refusal::FAILED, why)
    };
    if seen.is_some_and(|seen| seen != stands.mark) {
        return Err(changed());
    }
    {
        let mut state = hub.automations().state();
        // Another client may have set it anew in between.
        if state.book.get(&automation.id) != Some(automation) {
            return if seen.is_some() { Err(changed()) } else { Ok(()) };
        }
        state.book.agree(&automation.id, stands.mark, now());
    }
    kept(hub).map_err(|why| {
        hub.automations().state().book.disagree(&automation.id);
        Refusal::coded(
            refusal::FAILED,
            tf(
                "Die Automation ist gespeichert, läuft aber noch nicht: {}",
                &[&why.to_string()],
            ),
        )
    })
}

/// How a run came about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum How {
    /// By its schedule or the user, so it has to ask for something new itself.
    Asked,
    /// After a look that found something new.
    Found,
    /// To show what it would do.
    Trial,
}

/// Carries out the run of `automation` after the run `before`.
pub(super) fn run(
    hub: &Arc<Hub>,
    run: &RunId,
    (place, automation): (&Place, &Automation),
    (how, before): (How, Option<Run>),
) {
    let automations = hub.automations();
    let task = match task_of(hub, (place, automation), run.started) {
        Ok(task) => task::Task {
            trial: how == How::Trial,
            ..task
        },
        Err(why) => return super::end(hub, run, Ending::skipped(why.to_string())),
    };
    automations.state().scripts.push(automation.name.clone());
    let looked = match how {
        How::Asked => news::look(hub, &automation.id, &task).map(drop),
        How::Found | How::Trial => Ok(()),
    };
    let is_session = session::is_one(automation);
    let went = looked.map(|()| (!is_session).then(|| task::run(hub, run, &task)));
    {
        let mut state = automations.state();
        if let Some(at) = state.scripts.iter().position(|name| *name == automation.name) {
            state.scripts.swap_remove(at);
        }
    }
    match went {
        Ok(Some(ending)) => super::end(hub, run, ending),
        Ok(None) => hand_over(hub, run, (place, automation, task), before),
        Err(why) => super::end(hub, run, why.ending()),
    }
}

/// Has the agent of `automation` do `task` in a session of its own.
fn hand_over(
    hub: &Arc<Hub>,
    run: &RunId,
    (place, automation, task): (&Place, &Automation, task::Task),
    before: Option<Run>,
) {
    let own = Own::of(automation, &task.chosen, task.trial);
    let (agent, mode, until) = (task.work.agent.clone(), task.work.mode.clone(), task.until);
    let begun = match session::begin(hub, run, task) {
        Ok(Some(begun)) => begun,
        Ok(None) => return super::end(hub, run, Ending::done(t("Nichts Neues."))),
        Err(why) => return super::end(hub, run, why.ending()),
    };
    let (served, id, after) = (Arc::downgrade(hub), run.clone(), begun.after);
    let after = move |said: &str, whose| match served.upgrade() {
        Some(hub) => session::end(&hub, &id, &after, (said, whose)),
        None => Ending::failed("the server ends"),
    };
    let asked = prompt::Asked {
        name: automation.name.clone(),
        agent: agent.unwrap_or_default(),
        mode,
        prompt: begun.prompt,
        holds: begun.marks,
        own,
        until,
        after: Some(Arc::new(after)),
    };
    prompt::run(hub, run, (place, asked), before);
}

/// Forgets what the user allowed the automation `id` for good, but for what holds for `kept` as it is now.
pub(super) fn forget_permits(hub: &Hub, id: &str, kept: Option<&Automation>) {
    let Some(desk) = hub.connectors().desk() else { return };
    let mark = kept.and_then(automated).map(|automation| automation.mark);
    if let Err(why) = desk.forget_automation(id, mark.as_deref()) {
        ide_core::diag::report("taking back what an automation may do", why);
    }
}

/// What `automation` does from `started` on, if the user agreed to it as all of it is now.
fn task_of(hub: &Hub, (place, automation): (&Place, &Automation), started: u64) -> Result<task::Task, task::Failed> {
    let stands = agreed(hub, place, automation)?;
    let work = automation.work.services().ok_or("this automation uses no services")?;
    Ok(task::Task {
        name: automation.name.clone(),
        work: work.clone(),
        project: place.folder.clone(),
        until: started.saturating_add(automation.most_seconds()),
        chosen: stands.chosen,
        model: stands.model,
        trial: false,
    })
}

/// How long a source may be out of reach before the user hears of it, in seconds.
const PATIENCE: u64 = 24 * 3600;

/// Looks for something new for `automation` on a thread of its own, and runs it where there is.
pub(super) fn look_soon(hub: &Arc<Hub>, automation: Automation) {
    let id = automation.id.clone();
    if !hub.automations().state().looking.insert(id.clone()) {
        return;
    }
    let looking = Arc::clone(hub);
    let spawned = std::thread::Builder::new()
        .name("server-automation-look".into())
        .spawn(move || look(&looking, &automation));
    if let Err(error) = spawned {
        hub.automations().state().looking.remove(&id);
        ide_core::diag::report("looking for something new", error);
    }
}

fn look(hub: &Arc<Hub>, automation: &Automation) {
    let id = &automation.id;
    let place = place_of(hub, automation).map_err(|why| task::Failed::from(why.0));
    let looked = place.and_then(|place| {
        let task = task_of(hub, (&place, automation), now())?;
        Ok((news::look(hub, id, &task), place))
    });
    // A restart is not decided between here and the start of the run.
    let _admitted = hub.enter();
    let began = {
        let mut state = hub.automations().state();
        state.looking.remove(id);
        let found = match looked {
            Ok((Ok(found), place)) => {
                state.unreached.remove(id);
                found.then_some(Ok(place))
            }
            Ok((Err(why), _)) if why.passes() => {
                let since = *state.unreached.entry(id.clone()).or_insert_with(now);
                let is_long = now().saturating_sub(since) >= PATIENCE;
                is_long.then(|| Err(why.ending()))
            }
            Ok((Err(why), _)) => Some(Err(why.ending())),
            Err(why) => Some(Err(Ending::skipped(why.to_string()))),
        };
        let Some(found) = found else { return };
        // What was found belongs to the automation that was asked for, not to what the user made of it meanwhile.
        if state.book.get(id) != Some(automation) {
            return;
        }
        // The same trouble at every look is told once, until the user has seen it.
        let is_told = |ending: &Ending| {
            let last = state.book.last(id);
            last.is_some_and(|last| last.need.is_some() && last.output == ending.output)
        };
        if found.as_ref().is_err_and(is_told) {
            return;
        }
        let started = now();
        let Some((automation, before)) = state.book.begin(id, started) else {
            return;
        };
        let run = RunId {
            automation: id.clone(),
            started,
        };
        (run, (automation, before), found)
    };
    let (begun, (automation, before), found) = began;
    match found {
        // The trust in the project may have ended while the source was asked.
        Ok(_) => match place_of(hub, &automation) {
            Ok(place) => run(hub, &begun, (&place, &automation), (How::Found, before)),
            Err(why) => super::end(hub, &begun, Ending::skipped(why.0)),
        },
        Err(ending) => super::end(hub, &begun, ending),
    }
}

/// Finds out on a thread of its own what the source of `automation` has already, which starts no run.
pub(super) fn begin_soon(hub: &Arc<Hub>, automation: Automation) {
    let hub = Arc::clone(hub);
    let ask = move || {
        let place = place_of(&hub, &automation).map_err(|why| task::Failed::from(why.0));
        let task = place.and_then(|place| task_of(&hub, (&place, &automation), now()));
        match task.and_then(|task| news::begin(&hub, &automation.id, &task)) {
            Ok(()) => hub.automations().state().book.has_begun(&automation),
            // It is tried again, and the look at its time tells the user what is wrong.
            Err(why) => ide_core::diag::report("finding out what a source has already", why),
        }
    };
    if let Err(unstarted) = ide_core::thread::detach("server-automation-begin", ask) {
        ide_core::diag::report("finding out what a source has already", unstarted.error);
    }
}

/// Counts what the source of `id` has by now as known, as the automation was off.
pub(super) fn start_over(hub: &Hub, id: &str) {
    if !hub.automations().state().book.get(id).is_some_and(Automation::watches) {
        return;
    }
    let started = (hub.automations().inbox(id)).and_then(|inbox| {
        let mut inbox = inbox.lock_repairing("the entries of an automation", |_| {});
        inbox.start_over()
    });
    if let Err(error) = started {
        ide_core::diag::report("starting over with the entries of an automation", error);
    }
}

/// What `automation` stands for, if the user agreed to it as all of it is now.
fn agreed(hub: &Hub, place: &Place, automation: &Automation) -> Result<task::Stands, task::Failed> {
    let stands = task::mark(hub, automation, &place.folder, true)?;
    let mut state = hub.automations().state();
    match state.book.agreed(&automation.id) {
        Some(agreed) if agreed == stands.mark => Ok(stands),
        Some(_) => {
            state.book.disagree(&automation.id);
            drop(state);
            keep(hub);
            Err(
                t("Seit deiner Bestätigung hat sich etwas geändert. Sieh die Automation durch und bestätige sie neu.")
                    .into(),
            )
        }
        None => Err(t("Die Automation wartet auf deine Bestätigung.").into()),
    }
}
