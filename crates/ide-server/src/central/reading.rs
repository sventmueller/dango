//! What the central agent reads without asking anybody (docs/phase-43.md, E625): the state of the visible projects,
//! their threads and automations, the folders the user released to it, and its own conversation.

use std::path::{Path, PathBuf};

use ide_central::tools as offered;
use ide_central::wire::{CentralOverview, Marks, TalkEntry};
use ide_central::{credential_folders, holds_credentials, prompt};
use ide_companion::Kind;
use ide_mcp::reading::foreign;
use serde_json::{Value, json};
use splat_i18n::t;

use super::kept::{self, Run, during};
use super::tools::Refused;
use super::{BOTH, FOREIGN, gather, of_rights, work};
use crate::hub::Hub;
use crate::limited::files::Found;
use crate::sessions;
use crate::tools::for_central;

/// How many of the messages a search finds the agent gets, and the most of each in characters.
const HITS: usize = 20;
const HIT: usize = 1500;

type Brought = Result<(String, Marks), Refused>;

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

/// Whose content stands in what the threads `ids` say.
pub(super) fn marks_of<'a>(hub: &Hub, ids: impl Iterator<Item = &'a str>) -> Marks {
    let desk = hub.connectors().desk();
    let of = |id| desk.map_or_else(Marks::default, |desk| of_rights(desk.threads().of(id)));
    ids.fold(Marks::default(), |marks, id| marks.with(of(id)))
}

/// `overview` as the agent reads it, with whose content it holds: a script may have printed, and an issue asked for,
/// what strangers wrote.
pub(super) fn overview_of(hub: &Hub, overview: &CentralOverview) -> (String, Marks) {
    let waiting = overview.waiting.iter().map(|entry| (&entry.detail, &entry.place));
    let running = overview.running.iter().map(|entry| (&entry.detail, &entry.place));
    let places: Vec<_> = waiting.chain(running).collect();
    let mut marks = marks_of(hub, places.iter().filter_map(|(_, place)| place.thread.as_deref()));
    let may_quote = |(detail, place): &(&String, &ide_central::wire::EntryPlace)| {
        !detail.is_empty() && (place.automation.is_some() || place.order.is_some())
    };
    if places.iter().any(may_quote) {
        marks = marks.with(FOREIGN);
    }
    // Its own reports, reminders and drafts may hold whatever the central agent and the services had.
    let is_own = |place: &ide_central::wire::EntryPlace| {
        place.workspace == overview.central && (place.automation.is_some() || place.draft.is_some())
    };
    let next = overview.next.iter().map(|entry| &entry.place);
    if places.iter().map(|(_, place)| *place).chain(next).any(is_own) {
        marks = marks.with(BOTH);
    }
    let shown = json!({"waiting": overview.waiting, "running": overview.running, "next": overview.next});
    (pretty(&shown), marks)
}

pub(super) fn overview(hub: &Hub) -> Brought {
    let overview = gather::overview(hub).map_err(|why| why.reason)?;
    let (text, marks) = overview_of(hub, &overview);
    Ok((foreign("the overview", &text), marks))
}

fn running(hub: &Hub) -> Result<Vec<sessions::Agent>, Refused> {
    sessions::running(hub.agents()).ok_or_else(|| "The server does not answer now; try again later.".into())
}

pub(super) fn projects(hub: &Hub) -> Brought {
    let agents = running(hub)?;
    let shown = gather::projects(hub, &agents).map_err(|why| why.reason)?;
    let threads = |project: &ide_central::overview::Project| {
        let of = project.sessions.iter().filter(|session| session.kind == Kind::Agent);
        let named = of.filter_map(|session| {
            let thread = session.thread.as_deref()?;
            let yours = session
                .tab
                .as_deref()
                .is_some_and(|tab| for_central::led(hub, tab).is_some());
            Some(json!({
                "id": thread, "title": session.title, "agent": session.agent, "state": session.status,
                "doing": session.detail, "yours": yours,
            }))
        });
        named.collect::<Vec<Value>>()
    };
    let listed = shown.iter().map(|(project, _)| {
        let agents = project.shown.agents.iter();
        let agents = agents.filter(|agent| for_central::can_start(&agent.id));
        let agents: Vec<Value> = agents
            .map(|agent| json!({"id": agent.id, "name": agent.name}))
            .collect();
        json!({
            "id": project.id, "name": project.name, "folder": project.shown.path, "trusted": project.shown.trusted,
            "agents": agents, "threads": threads(project),
        })
    });
    let listed: Vec<Value> = listed.collect();
    let of_threads = shown.iter().flat_map(|(project, _)| &project.sessions);
    let marks = marks_of(hub, of_threads.filter_map(|session| session.thread.as_deref()));
    Ok((foreign("the projects", &pretty(&Value::Array(listed))), marks))
}

/// The latest `messages` of the thread `id`, with the name of its project.
pub(super) fn thread(hub: &Hub, id: &str, messages: u64) -> Result<(String, (String, Marks)), Refused> {
    let agents = running(hub)?;
    let shown = gather::projects(hub, &agents).map_err(|why| why.reason)?;
    let holds = |project: &ide_central::overview::Project| {
        let mut threads = project.sessions.iter().filter(|session| session.kind == Kind::Agent);
        threads.any(|session| session.thread.as_deref() == Some(id))
    };
    let (project, folder) = (shown.into_iter())
        .find(|(project, _)| holds(project))
        .ok_or("There is no open thread with this id in a project you see.")?;
    let text = for_central::read(hub, &folder, id, messages).map_err(String::from)?;
    let marks = marks_of(hub, std::iter::once(id));
    Ok((project.name, (foreign("the thread", &text), marks)))
}

pub(super) fn automations(hub: &Hub) -> Brought {
    let agents = running(hub)?;
    let shown = gather::projects(hub, &agents).map_err(|why| why.reason)?;
    let listed: Vec<Value> = (shown.iter())
        .map(|(project, _)| json!({"project": project.name, "automations": for_central::automations(hub, &project.id)}))
        .collect();
    Ok((foreign("the automations", &pretty(&Value::Array(listed))), FOREIGN))
}

/// Earlier entries that hold `text`.
pub(super) fn talk(hub: &Hub, run: &Run, text: &str) -> Brought {
    let (found, marks) = during(hub, run, |kept| kept.history.search(text))?;
    let line = |entry: &TalkEntry| {
        let said = prompt::entry(entry)?;
        let said: String = said.chars().take(HIT).collect();
        Some(format!("[{}]\n{said}", for_central::moment(entry.at)))
    };
    let entries = work::readable(hub, found.entries)?;
    let lines: Vec<String> = entries.iter().filter_map(line).take(HITS).collect();
    if lines.is_empty() {
        return Ok(("Nothing was found.".to_owned(), Marks::default()));
    }
    Ok((foreign("earlier messages", &lines.join("\n\n")), marks))
}

/// Why the agent never reads `folder`, which is resolved, or cannot read it now.
pub(super) fn refusal(hub: &Hub, folder: &Path) -> Option<&'static str> {
    let own = own_folders(hub);
    let overlaps = |held: &PathBuf| folder.starts_with(held) || held.starts_with(folder);
    if holds_credentials(folder) {
        Some(t("Ordner mit Zugangsdaten sind immer ausgenommen."))
    } else if own.iter().any(|held| folder.starts_with(held)) {
        Some(t("Der Datenordner der App ist immer ausgenommen."))
    } else if folder.parent().is_none() || own.iter().any(overlaps) || folder == ide_core::paths::home() {
        Some(t("Dieser Ordner ist zu groß. Wähle einen einzelnen Ordner darin."))
    } else if !folder.is_dir() {
        Some(t("Diesen Ordner gibt es gerade nicht."))
    } else {
        None
    }
}

/// Where the app and the server keep what is theirs.
fn own_folders(hub: &Hub) -> Vec<PathBuf> {
    [Some(ide_core::data_dir()), hub.central().base.get().cloned()]
        .into_iter()
        .flatten()
        .map(|folder| folder.canonicalize().unwrap_or(folder))
        .collect()
}

pub(super) fn folders(hub: &Hub) -> Brought {
    let folders = kept::with(hub, |kept| Ok(kept.sources.chosen().folders.clone())).map_err(|why| why.reason)?;
    let readable: Vec<Value> = (folders.iter())
        .filter(|folder| refusal(hub, folder).is_none())
        .map(|folder| json!(folder))
        .collect();
    if readable.is_empty() {
        return Ok(("The user released no folder to you.".to_owned(), Marks::default()));
    }
    Ok((pretty(&Value::Array(readable)), Marks::default()))
}

type Reads = Box<dyn FnMut(&str, &Value) -> Option<Found> + Send>;

/// The released folder read last in this run, with the program that reads it.
#[derive(Default)]
pub(super) struct Folders {
    open: Option<(PathBuf, Reads)>,
}

impl Folders {
    /// What the tool `name` finds for `asked`, a pattern or a path, in the released folder `folder`.
    pub(super) fn read(&mut self, hub: &Hub, name: &str, folder: &str, asked: &str) -> Brought {
        let chosen = kept::with(hub, |kept| Ok(kept.sources.chosen().folders.clone())).map_err(|why| why.reason)?;
        let folder = (chosen.into_iter())
            .find(|chosen| chosen == Path::new(folder))
            .ok_or("The user did not release this folder to you; `folders` lists those you may read.")?;
        // A link that was put in its place since would lead somewhere else.
        let is_same = folder.canonicalize().is_ok_and(|now| now == folder);
        if !is_same || refusal(hub, &folder).is_some() {
            return Err("This folder cannot be read now.".into());
        }
        let (tool, input) = match name {
            offered::LIST_FILES => ("glob", json!({"pattern": asked})),
            offered::SEARCH_FILES => ("grep", json!({"pattern": asked})),
            _ => {
                let path = folder.join(asked);
                let path = path.canonicalize().unwrap_or(path);
                if holds_credentials(&path) {
                    return Err("Folders with credentials are never read.".into());
                }
                ("read_file", json!({"path": asked}))
            }
        };
        if self.open.as_ref().is_none_or(|(open, _)| *open != folder) {
            self.open = Some((folder.clone(), reads(hub, &folder)?));
        }
        let found = self.open.as_mut().and_then(|(_, read)| read(tool, &input));
        let Some(found) = found else {
            self.open = None;
            return Err("Reading broke off; try again.".into());
        };
        if found.failed {
            return Err(found.text.into());
        }
        let text = if tool == "read_file" {
            found.text
        } else {
            without_credentials(&found.text)
        };
        Ok((foreign("a file of the user's", &text), BOTH))
    }
}

/// The lines of `found`, each beginning with a path, that name no folder with credentials.
fn without_credentials(found: &str) -> String {
    let names = |line: &&str| !holds_credentials(Path::new(line.split(':').next().unwrap_or_default()));
    found.lines().filter(names).collect::<Vec<_>>().join("\n")
}

/// The files of `folder`, read by a program in a hull that shows it nothing else.
#[cfg(not(test))]
fn reads(hub: &Hub, folder: &Path) -> Result<Reads, Refused> {
    let program = std::env::current_exe().map_err(|error| error.to_string())?;
    let environment = hub.agents().login_environment();
    let path = ide_process::tool::var(&environment, "PATH");
    let scratch = crate::limited::leftovers::folder().map_err(|error| error.to_string())?;
    let hides = hidden(hub, folder);
    let files = crate::limited::files::Files::start((&program, scratch.path()), (folder, &hides), path);
    let mut files = files.map_err(|error| format!("The closed environment does not start: {error}"))?;
    Ok(Box::new(move |tool, input| {
        let _until_done = &scratch;
        files.run(tool, input)
    }))
}

/// Without the hull, as a test is not the server's program; `tests/limited.rs` has that one.
#[cfg(test)]
fn reads(hub: &Hub, folder: &Path) -> Result<Reads, Refused> {
    let _hidden = hidden(hub, folder);
    let files = ide_agent::reading::ProjectFiles::open(folder).map_err(|error| error.to_string())?;
    Ok(Box::new(move |tool, input| {
        let (text, failed) = files.run(tool, input);
        Some(Found { text, failed })
    }))
}

/// What stays out of reach of the program that reads `folder`.
fn hidden(hub: &Hub, folder: &Path) -> Vec<PathBuf> {
    let mut hides = own_folders(hub);
    hides.extend(credential_folders(&ide_core::paths::home()));
    hides.extend(credential_folders(folder));
    hides.retain(|hidden| hidden.exists());
    hides
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_about_credentials_are_left_out() {
        let found = "notes/a.md\nbackup/.ssh/id_ed25519\n.aws/credentials:3:key = x\nb.md:1:about .ssh";
        assert_eq!(without_credentials(found), "notes/a.md\nb.md:1:about .ssh");
    }
}
