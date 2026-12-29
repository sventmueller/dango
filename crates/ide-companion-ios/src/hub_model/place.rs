//! Where an entry of the overview leads on the iPhone. The server names its own workspaces and tabs, which the
//! snapshots list under ids of their own.

use ide_central::wire::EntryPlace;
use ide_companion::{Session, Source, Workspace};

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Leads {
    /// To a card in the conversation, by its entry.
    Card(u64),
    /// To a thread, an order or a terminal.
    Session(Box<Workspace>, Session),
    /// To the project, which is all the iPhone shows of an automation or a pipeline.
    Workspace(Workspace),
}

/// Where `place` of the server with the ids `prefix` leads among what `source` lists; none while it lists nothing of it.
pub(crate) fn leads(place: &EntryPlace, prefix: &str, source: &dyn Source) -> Option<Leads> {
    if let Some(card) = place.card {
        return Some(Leads::Card(card));
    }
    let own =
        |workspace: &Workspace| prefix == super::demo::PREFIX || ide_companion::mac_prefix(&workspace.id) == prefix;
    let workspaces: Vec<Workspace> = source.workspaces().into_iter().filter(own).collect();
    let order = place.order.as_ref().map(|order| format!("-order-{order}"));
    let is_it = |session: &Session| {
        let same = |named: &Option<String>, listed: &Option<String>| named.is_some() && named == listed;
        same(&place.tab, &session.tab)
            || same(&place.thread, &session.thread)
            || order.as_ref().is_some_and(|order| session.id.ends_with(order))
    };
    for workspace in &workspaces {
        if let Some(session) = source.sessions(&workspace.id).into_iter().find(is_it) {
            return Some(Leads::Session(Box::new(workspace.clone()), session));
        }
    }
    let mut named = workspaces
        .into_iter()
        .filter(|workspace| workspace.name == place.project);
    match (named.next(), named.next()) {
        (Some(workspace), None) => Some(Leads::Workspace(workspace)),
        _ => None,
    }
}
