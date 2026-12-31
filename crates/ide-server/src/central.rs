//! The central workspace of the user's own server on a Mac (docs/phase-43.md, E620–E631, E649). It is on no list:
//! `ide_server_tabs` sets its folder apart from every project, and only what [`reaches`] or [`talks`] lets through hears
//! of it, by the add-on `central`.
//!
//! 1. `gather` puts the overview together;
//! 2. `kept` holds the conversation, the memory and what the user released, sealed;
//! 3. `talk` takes what the user says, `attached` the files with it, `turn` has the agent answer it, whom `operator` asks;
//! 4. `tools` is all that agent can do: `reading`, `services`, `mac` and `work`, which puts `cards` before the user;
//! 5. `drafts` holds what it wrote for others until the user sends it;
//! 6. `moving` stops it for another server and takes one in (docs/phase-44.md, E639);
//! 7. `plans` runs its reminders and has `briefs` write its reports; `lists` shows what all projects do and
//!    `runs` what ran by itself.

mod attached;
mod briefs;
mod cards;
pub(crate) mod crossing;
mod drafts;
pub(crate) mod gather;
mod kept;
mod lists;
mod mac;
mod memory;
pub(crate) mod moving;
mod operator;
mod plans;
mod reading;
mod runs;
mod services;
mod sources;
mod talk;
mod tools;
mod turn;
mod work;

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ide_central::right::Right;
use ide_central::wire::{AttachedFile, Call, CentralOverview, CentralSettings, Event, Marks, ProjectChoice};
use ide_central::{Book, holds_credentials, overview};
use ide_connectors::rights;
use ide_wire::capability::CENTRAL;
use ide_wire::{ClientKind, Content, DeviceKind, Event as Told, Refusal, refusal};
use splat_i18n::t;

use crate::automation_book::now;
use crate::central_book::folder;
use crate::clients::Client;
use crate::hub::Hub;
use crate::origin::Origin;
use crate::tabs::{Workspace, new_id};

const FOREIGN: Marks = Marks {
    private: false,
    foreign: true,
};
const BOTH: Marks = Marks {
    private: true,
    foreign: true,
};

fn of_rights(marks: rights::Marks) -> Marks {
    Marks {
        private: marks.private,
        foreign: marks.foreign,
    }
}

fn rights_of(marks: Marks) -> rights::Marks {
    rights::Marks {
        private: marks.private,
        foreign: marks.foreign,
    }
}

/// How long news are gathered before the overview is put together anew, and how long it rests after that, as an agent
/// that writes gives news many times a second.
const GATHER: Duration = Duration::from_millis(250);
const REST: Duration = Duration::from_millis(750);

/// Keeps the central workspace of `hub` beside `file`, the server's own state, and tells of its overview from now on. One
/// that `is_born` here is there from the start; any other server has none until one moves to it.
pub(crate) fn start(hub: &Arc<Hub>, file: &Path, is_born: bool) {
    let folder = folder(file);
    if let Err(error) = own_folder(&folder) {
        ide_core::diag::report("the folder of the central workspace", error);
        return;
    }
    hub.tabs().keep_apart(&folder);
    match Right::open(file.with_file_name("server-central-right.json"), is_born) {
        Ok(right) => drop(hub.central().right.set(Mutex::new(right))),
        // Without knowing whether the right is still here it must not work.
        Err(error) => {
            ide_core::diag::report("reading whether the central workspace is here", error);
            return;
        }
    }
    drop(hub.links().central.set(Box::new(crossing::Side(Arc::downgrade(hub)))));
    drop(hub.central().base.set(file.with_file_name("")));
    hub.central().is_born.store(is_born, Ordering::SeqCst);
    match Book::open(file.with_file_name("server-central.json"), new_id) {
        Ok(book) => drop(hub.central().book.set(Mutex::new(book))),
        Err(error) => {
            ide_core::diag::report("reading what is kept of the central workspace", error);
            return;
        }
    }
    let stirred = Arc::downgrade(hub.central());
    hub.connected().on_broadcast(move |event| {
        let counts = matches!(
            event,
            Told::SessionFed { .. }
                | Told::SessionsChanged { .. }
                | Told::TabsChanged { .. }
                | Told::WorkspacesChanged { .. }
                | Told::Addon { .. }
        );
        if let Some(central) = stirred.upgrade().filter(|_| counts) {
            central.stir();
        }
    });
    plans::start(hub);
    let (hub, central) = (Arc::downgrade(hub), Arc::clone(hub.central()));
    let work = move || {
        let mut tidied = 0;
        loop {
            central.wait();
            std::thread::sleep(GATHER);
            let Some(hub) = hub.upgrade() else { return };
            follow(&hub);
            turn::look(&hub);
            let hour = now() / 3600;
            if tidied != hour {
                tidied = hour;
                moving::tidy(&hub);
            }
            drop(hub);
            std::thread::sleep(REST);
        }
    };
    if let Err(unstarted) = ide_core::thread::detach("server-central-news", work) {
        ide_core::diag::report("following the central workspace", unstarted.error);
    }
}

/// Makes `folder` where there is none; one that is a link would lead the workspace into somebody else's folder.
fn own_folder(folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    if std::fs::symlink_metadata(folder)?.is_dir() {
        Ok(())
    } else {
        Err(std::io::Error::other("it is a link"))
    }
}

pub use attached::pdf::COMMAND as READ_PDF;

pub(crate) use crate::tools::reaches_central as reaches;

/// Whether client `client` is an iPhone paired with this server, which reads and steers the conversation as
/// far as [`is_for_phones`] says. A linked server is no client, and a Mac on another machine stays outside.
pub(crate) fn talks(hub: &Hub, client: u64) -> bool {
    let paired = |origin: &Origin| matches!(origin, Origin::Device(peer) if peer.kind == DeviceKind::Phone);
    let is_phone = |client: &Arc<dyn Client>| client.info().is_some_and(|info| info.kind == ClientKind::Phone);
    let phone = |client: Arc<dyn Client>| client.can(CENTRAL) && paired(client.origin()) && is_phone(&client);
    hub.connected().get(client).is_some_and(phone) && hub.central().is_kept()
}

/// Whether an iPhone may make `call`. What needs the Mac itself stays with its app: a terminal to sign an agent in, the
/// folder panel, the export's files and the setup behind the switch.
pub(crate) fn is_for_phones(call: &Call) -> bool {
    match call {
        Call::Overview {}
        | Call::CentralSettings {}
        | Call::ChooseProjects { .. }
        | Call::Talk { .. }
        | Call::EarlierTalk { .. }
        | Call::SearchTalk { .. }
        | Call::Say { .. }
        | Call::ReadSaidFile { .. }
        | Call::StopTalk {}
        | Call::ChangeCard { .. }
        | Call::AnswerCard { .. }
        | Call::ClearTalk {}
        | Call::Memory { .. }
        | Call::SetInstructions { .. }
        | Call::SaveNote { .. }
        | Call::AcceptNote { .. }
        | Call::DeleteNote { .. }
        | Call::EarlierVersions { .. }
        | Call::Operators {}
        | Call::ChooseOperator { .. }
        | Call::CentralSources {}
        | Call::ChooseConnections { .. }
        | Call::KeepTalk { .. }
        | Call::Drafts {}
        | Call::UseDraft { .. }
        | Call::ReadAttachment { .. }
        | Call::KeepQuiet { .. }
        | Call::Plans {}
        | Call::SetPlan { .. }
        | Call::SwitchPlan { .. }
        | Call::RemovePlan { .. }
        | Call::RunPlan { .. }
        | Call::SeePlan { .. }
        | Call::ReadPlan { .. }
        | Call::AutomationRuns { .. }
        | Call::ReadRun { .. }
        | Call::Tasks {} => true,
        Call::SwitchCentral { .. }
        | Call::SignInOperator { .. }
        | Call::SignOutOperator { .. }
        | Call::ChooseFolders { .. }
        | Call::Export { .. } => false,
    }
}

/// Refuses what came by speech while that is off.
fn takes(hub: &Hub, spoken: bool) -> Result<(), Refusal> {
    let is_fine = !spoken || hub.central().talking.takes_speech();
    let why = t("Mit der Zentrale zu sprechen ist noch nicht eingeschaltet.");
    (is_fine.then_some(())).ok_or_else(|| Refusal::coded(refusal::FAILED, why))
}

/// The clients it tells of a change.
fn listeners(hub: &Hub) -> Vec<Arc<dyn Client>> {
    let clients = hub.connected().by_id().into_iter();
    (clients.filter(|(id, _)| reaches(hub, *id)))
        .map(|(_, client)| client)
        .collect()
}

/// Puts the overview together anew where somebody listens, and tells them if it changed.
fn follow(hub: &Hub) {
    if listeners(hub).is_empty() {
        return;
    }
    work::follow(hub);
    match refresh(hub) {
        Ok((shown, true)) => tell(hub, &overview_changed(shown.revision)),
        Ok((_, false)) => {}
        // The next news or look finds it.
        Err(why) => ide_core::diag::report("following the central workspace", why.reason),
    }
}

fn overview_changed(revision: u64) -> Event {
    Event::OverviewChanged { revision }
}

fn tell(hub: &Hub, event: &Event) {
    let event = match Content::of(event) {
        Ok(event) => event,
        Err(error) => return ide_core::diag::report("telling of the central workspace", error),
    };
    for client in listeners(hub) {
        client.send_event(Told::Addon {
            addon: CENTRAL.to_owned(),
            event: event.clone(),
        });
    }
}

/// The overview as it is now, and whether it changed since it was put together last.
fn refresh(hub: &Hub) -> Result<(CentralOverview, bool), Refusal> {
    // Held throughout, so a slower look never replaces a later one.
    let mut shown = hub.central().shown();
    let mut now = gather::overview(hub)?;
    overview::steady(&mut now, &shown);
    now.revision = shown.revision;
    let changed = now != *shown;
    if changed {
        now.revision += 1;
        shown.clone_from(&now);
    }
    Ok((now, changed))
}

/// Carries out `call` of a client that [`reaches`] or [`talks`] let through.
pub(crate) fn answer(hub: &Arc<Hub>, call: Call) -> Result<Content, Refusal> {
    let failed = |error: std::io::Error| Refusal::coded(refusal::FAILED, error.to_string());
    let _hand = changes(&call).then(|| hub.central().enter()).transpose()?;
    let answer = match call {
        Call::Overview {} => {
            let (shown, changed) = refresh(hub)?;
            if changed {
                tell(hub, &overview_changed(shown.revision));
            }
            Content::of(&shown)
        }
        Call::CentralSettings {} => Content::of(&settings(hub)?),
        Call::ChooseProjects { projects } => {
            let listed: Vec<_> = (projects_of(hub).into_iter())
                .map(|project| (project.id, project.folder))
                .collect();
            (hub.central().book()?).choose(projects, &listed).map_err(failed)?;
            changed(hub);
            Content::of(&settings(hub)?)
        }
        Call::SwitchCentral { on } => {
            moving::may_switch(hub, on)?;
            hub.central().book()?.switch(on).map_err(failed)?;
            if !on {
                talk::stop(hub)?;
                briefs::stop(hub);
            }
            hub.central().plans.ring();
            changed(hub);
            Content::of(&settings(hub)?)
        }
        Call::KeepQuiet { hours } => {
            if hours.is_some_and(|hours| !hours.is_valid()) {
                let why = t("Die Ruhezeit braucht einen Beginn und ein anderes Ende.");
                return Err(Refusal::coded(refusal::FAILED, why));
            }
            hub.central().book()?.keep_quiet(hours).map_err(failed)?;
            hub.central().look_at_quiet();
            changed(hub);
            Content::of(&settings(hub)?)
        }
        call @ (Call::Drafts {} | Call::UseDraft { .. } | Call::ReadAttachment { .. }) => drafted(hub, call)?,
        call @ (Call::Plans {}
        | Call::SetPlan { .. }
        | Call::SwitchPlan { .. }
        | Call::RemovePlan { .. }
        | Call::RunPlan { .. }
        | Call::SeePlan { .. }
        | Call::ReadPlan { .. }
        | Call::AutomationRuns { .. }
        | Call::ReadRun { .. }
        | Call::Tasks {}) => planned(hub, call)?,
        call => talk_about(hub, call)?,
    };
    answer.map_err(|error| Refusal::coded(refusal::FAILED, error.to_string()))
}

/// Whether `call` changes something or has something begin, which waits while it does not work here.
fn changes(call: &Call) -> bool {
    !matches!(
        call,
        Call::Overview {}
            | Call::CentralSettings {}
            // Off is how the user can settle that two servers have one.
            | Call::SwitchCentral { .. }
            | Call::Drafts {}
            | Call::ReadAttachment { .. }
            | Call::ReadSaidFile { .. }
            | Call::Plans {}
            | Call::ReadPlan { .. }
            | Call::AutomationRuns { .. }
            | Call::ReadRun { .. }
            | Call::Tasks {}
            | Call::Talk { .. }
            | Call::EarlierTalk { .. }
            | Call::SearchTalk { .. }
            | Call::Export { .. }
            | Call::EarlierVersions { .. }
            | Call::Operators {}
            | Call::SignInOperator { .. }
            | Call::SignOutOperator { .. }
            | Call::CentralSources {}
            | Call::Memory { .. }
    )
}

/// Carries out a call about the drafts.
fn drafted(hub: &Hub, call: Call) -> Result<serde_json::Result<Content>, Refusal> {
    match call {
        Call::UseDraft { draft, revision, deed } => drafts::deed(hub, (&draft, revision), deed)?,
        Call::ReadAttachment { draft, attachment } => {
            let (name, content) = drafts::attachment(hub, &draft, &attachment)?;
            return Ok(Content::of(&AttachedFile {
                name,
                content: STANDARD.encode(content),
            }));
        }
        _ => {}
    }
    drafts::read(hub).map(|drafts| Content::of(&drafts))
}

/// Carries out a call about what it does by itself, or lists what the projects do.
fn planned(hub: &Arc<Hub>, call: Call) -> Result<serde_json::Result<Content>, Refusal> {
    match call {
        Call::SetPlan { automation } => plans::set(hub, automation)?,
        Call::SwitchPlan { plan, on } => plans::switch(hub, &plan, on)?,
        Call::RemovePlan { plan } => plans::remove(hub, &plan)?,
        Call::RunPlan { plan } => plans::run(hub, &plan)?,
        Call::SeePlan { plan, started } => plans::see(hub, &plan, started)?,
        Call::ReadPlan { plan, started } => return plans::ran(hub, &plan, started).map(|run| Content::of(&run)),
        Call::Tasks {} => return lists::tasks(hub).map(|tasks| Content::of(&tasks)),
        Call::AutomationRuns { since } => return runs::read(hub, since).map(|runs| Content::of(&runs)),
        Call::ReadRun { automation, started } => {
            return runs::one(hub, &automation, started).map(|run| Content::of(&run));
        }
        _ => {}
    }
    plans::read(hub).map(|plans| Content::of(&plans))
}

/// Carries out a call about the conversation, the memory or what the agent may read.
fn talk_about(hub: &Arc<Hub>, call: Call) -> Result<serde_json::Result<Content>, Refusal> {
    let talked = |done: Result<(), Refusal>| done.and_then(|()| talk::read(hub, None)).map(|talk| Content::of(&talk));
    match call {
        Call::Talk { since } => talk::read(hub, since).map(|talk| Content::of(&talk)),
        Call::EarlierTalk { before } => talk::before(hub, before).map(|found| Content::of(&found)),
        Call::SearchTalk { text } => talk::search(hub, &text).map(|found| Content::of(&found)),
        Call::Say {
            once,
            text,
            project,
            spoken,
            files,
        } => talk::say(hub, &once, (&text, spoken), (project.as_deref(), files)).map(|talk| Content::of(&talk)),
        Call::ReadSaidFile { entry, file } => attached::content(hub, entry, &file).map(|file| Content::of(&file)),
        Call::StopTalk {} => talked(talk::stop(hub)),
        Call::ClearTalk {} => talked(talk::clear(hub)),
        Call::ChangeCard {
            card,
            revision,
            text,
            project,
            agent,
        } => talked(cards::change(hub, (card, revision), &text, (&project, &agent))),
        Call::AnswerCard {
            card,
            revision,
            go,
            spoken,
        } => talked(cards::answer(hub, (card, revision), (go, spoken))),
        Call::Export { next } => memory::export(hub, next).map(|files| Content::of(&files)),
        Call::EarlierVersions { note } => memory::earlier(hub, note.as_deref()).map(|versions| Content::of(&versions)),
        Call::Operators {} => operator::offered(hub).map(|offered| Content::of(&offered)),
        Call::ChooseOperator { operator } => {
            operator::choose(hub, operator)?;
            operator::offered(hub).map(|offered| Content::of(&offered))
        }
        Call::SignInOperator { agent } | Call::SignOutOperator { agent } => Err(operator::signs_nobody(&agent)),
        Call::CentralSources {} => sources::read(hub).map(|sources| Content::of(&sources)),
        Call::ChooseConnections { connections } => {
            sources::choose_connections(hub, connections).map(|sources| Content::of(&sources))
        }
        Call::ChooseFolders { folders } => sources::choose_folders(hub, folders).map(|sources| Content::of(&sources)),
        Call::KeepTalk { days } => sources::keep_talk(hub, days).map(|sources| Content::of(&sources)),
        call => remembered(hub, call).map(|memory| Content::of(&memory)),
    }
}

/// Carries out a call that answers with the memory.
fn remembered(hub: &Hub, call: Call) -> Result<ide_central::wire::Memory, Refusal> {
    match call {
        Call::Memory { search } => memory::read(hub, &search),
        Call::SetInstructions { text } => memory::change(hub, |kept, now| kept.set_instructions(&text, now)),
        Call::SaveNote { note, text } => memory::change(hub, |kept, now| kept.write(note.as_deref(), &text, now)),
        Call::AcceptNote { note } => memory::change(hub, |kept, _| kept.accept(&note)),
        Call::DeleteNote { note } => memory::change(hub, |kept, _| kept.delete(&note)),
        _ => Err(Refusal::of(refusal::UNKNOWN)),
    }
}

/// The settings changed, which the clients hear of even where the overview reads as before.
fn changed(hub: &Hub) {
    let revision = {
        let mut shown = hub.central().shown();
        shown.revision += 1;
        shown.revision
    };
    tell(hub, &overview_changed(revision));
    hub.central().stir();
}

/// The projects of this server's own list; what runs on another machine has a server of its own.
fn projects_of(hub: &Hub) -> Vec<Workspace> {
    let kept = hub.tabs().kept().workspaces.into_iter();
    kept.filter(|workspace| workspace.owned() && workspace.remote.is_none())
        .collect()
}

fn settings(hub: &Hub) -> Result<CentralSettings, Refusal> {
    let projects = projects_of(hub);
    let is_on = hub.central().is_on();
    let book = hub.central().book()?;
    let choices = projects.iter().map(|project| ProjectChoice {
        workspace: project.id.clone(),
        name: project.name.clone(),
        path: project.path.clone(),
        visible: book.sees(&project.id, &project.folder),
        barred: holds_credentials(&project.folder),
    });
    let listed: Vec<_> = (projects.iter())
        .map(|project| (project.id.clone(), project.folder.clone()))
        .collect();
    Ok(CentralSettings {
        central: book.central().to_owned(),
        on: is_on,
        visible: book.visible(&listed),
        choices: choices.collect(),
        quiet: book.quiet(),
    })
}

#[cfg(test)]
mod tests;
