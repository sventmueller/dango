//! New agent threads and terminals the iPhone opens: the server opens them as its own tabs, which every client shows
//! (docs/phase-30.md, E437). Nothing starts in a folder the user does not trust (E22), and a remote workspace's work
//! runs on its machine.

use std::path::PathBuf;
use std::sync::Arc;

use ide_companion::Detail;
use ide_session::{Command, Prompt};
use ide_wire::Opening;
use splat_i18n::t;

use super::Host;
use super::commands::{By, Handled, refused, tail};
use super::companion::Identity;
use super::ids::Ids;
use super::snapshot::workspace_of;
use crate::sessions::{self, Agent};
use crate::tab_calls::{self, NotOpened};
use crate::trust::{Place, not_trusted, place_of};

pub(crate) fn place(
    hub: &dyn Host,
    identity: &Identity,
    agents: &[Agent],
    workspace: &str,
) -> Result<Place, &'static str> {
    let ids = identity.ids();
    if let Some(kept) = workspace_of(hub, &ids, workspace) {
        return place_of(&kept);
    }
    let folder = folder_of_work(hub, &ids, agents, workspace)
        .ok_or_else(|| t("Der Arbeitsbereich ist auf dem Server nicht mehr offen."))?;
    let trusted = hub.tabs().trusts(&folder);
    Ok(Place::unlisted(folder, trusted))
}

/// The folder the iPhone shows as `workspace` only because a terminal or an agent runs in it.
pub(super) fn folder_of_work(hub: &dyn Host, ids: &Ids, agents: &[Agent], workspace: &str) -> Option<PathBuf> {
    (hub.terminals().list().into_iter().map(|terminal| terminal.cwd))
        .chain(agents.iter().map(|agent| agent.thread.cwd().to_path_buf()))
        .find(|folder| ids.workspace(folder) == workspace)
}

/// A new agent thread the iPhone or the server asks for.
pub(crate) struct NewThread<'a> {
    /// The iPhone's id of the workspace.
    pub(crate) workspace: &'a str,
    pub(crate) agent: &'a str,
    pub(crate) prompt: Option<&'a str>,
    pub(crate) attachments: Vec<ide_thread::Attachment>,
    /// Who asks for it, and the id of the iPhone's command that does, which its tab keeps.
    pub(crate) by: &'a By<'a>,
}

/// The server's tab the iPhone's command `command` opened, while it is there.
pub(crate) fn opened_by(hub: &dyn Host, command: &str) -> Option<String> {
    hub.tabs().by_key(command)
}

/// Starts a session of `new.agent` in its workspace, sending it its prompt if there is one. The tab is opened under
/// the command's id, so a repeat starts no second one but sends to the first, and it goes again when its agent
/// refused the first prompt for good (C8, F8).
pub(crate) fn agent_with(hub: &dyn Host, identity: &Identity, agents: &[Agent], new: NewThread<'_>) -> Handled {
    let place = match place(hub, identity, agents, new.workspace) {
        Ok(place) => place,
        Err(why) => return refused(why),
    };
    if !place.runs() {
        return refused(not_trusted());
    }
    let opening = Opening::Agent {
        agent: new.agent.to_owned(),
        launch: None,
    };
    let key = new.by.key.map(str::to_owned);
    // Named as its thread will be, so a list tells it from others while nothing runs behind it, as after a restart.
    let title = (new.prompt.map(ide_thread::title_from)).filter(|title| !title.is_empty());
    let opened = match tab_calls::open_in(hub.work(), &place, opening, (title, None), (key, &new.by.actor)) {
        Ok(opened) => opened,
        Err(NotOpened::Unclear(_)) => return super::commands::unknown(),
        Err(why) => return Handled::Refused(why.reason().to_owned()),
    };
    let Some(session) = opened.session else {
        return refused(t("Der Agent ist auf dem Server nicht gestartet."));
    };
    let text = new.prompt.unwrap_or_default().to_owned();
    if text.trim().is_empty() && new.attachments.is_empty() {
        return Handled::Done;
    }
    let mut prompt = Prompt::new(text.clone());
    prompt.message.attachments = new.attachments;
    // The receipt goes only once the session holds the message (E408).
    let asked = match new.by.key {
        Some(command) => {
            let (once, key, images) = (
                Arc::downgrade(hub.companion().once()),
                command.to_owned(),
                prompt.message.attachments.clone(),
            );
            let note = Box::new(move |thread: &ide_thread::Thread| {
                once.upgrade().is_some_and(|once| {
                    super::prompt_lines::note_first(&once, &key, Some(thread), (&text, &images)).is_some()
                })
            });
            sessions::ask_first(hub.agents(), session, prompt, (command, note, &new.by.actor))
        }
        None => sessions::ask_command(hub.agents(), session, Command::Send(prompt), &new.by.actor),
    };
    match asked {
        sessions::Asked::Reply(reply) if matches!(*reply, ide_session::Reply::Sent(Ok(_))) => Handled::Done,
        sessions::Asked::Unknown => super::commands::unknown(),
        // The tab stays: the command finds it by its id when it comes again.
        sessions::Asked::NotRun(why) if why.passing => Handled::NotRun(why.reason),
        _ => {
            tab_calls::close(hub.work(), &opened.entry.id, &new.by.actor);
            refused(t("Der Agent ist gestartet, hat die Nachricht aber nicht angenommen."))
        }
    }
}

/// Opens a terminal in `workspace` that runs `command` if there is one, for the iPhone's command `by` names, and
/// answers with its lines.
pub(crate) fn terminal(
    hub: &dyn Host,
    identity: &Identity,
    agents: &[Agent],
    workspace: &str,
    (command, by): (Option<&str>, &By<'_>),
) -> Handled {
    let place = match place(hub, identity, agents, workspace) {
        Ok(place) => place,
        Err(why) => return refused(why),
    };
    if !place.runs() {
        return refused(not_trusted());
    }
    let opening = Opening::Terminal { spec: None };
    let key = by.key.map(str::to_owned);
    let opened = match tab_calls::open_in(hub.work(), &place, opening, (None, None), (key, &by.actor)) {
        Ok(opened) => opened,
        Err(NotOpened::Unclear(_)) => return super::commands::unknown(),
        Err(why) => return Handled::Refused(why.reason().to_owned()),
    };
    let Some(id) = opened.terminal else {
        return refused(t("Das Terminal ist auf dem Server nicht gestartet."));
    };
    if let Some(command) = command.filter(|command| !command.trim().is_empty()) {
        hub.terminals().type_bytes(id, format!("{command}\r").as_bytes());
    }
    let title = opened.entry.title;
    let ids = identity.ids();
    let session = ids.terminal(id);
    let mut lines = tail(hub, &ids, &session).unwrap_or_else(|| ide_companion::TextTail::of(&title, Vec::new(), 1));
    lines.session = Some(session);
    Handled::Detail(Detail::Text(lines))
}

#[cfg(test)]
mod tests;
