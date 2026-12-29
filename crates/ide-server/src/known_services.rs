//! What an agent is told of the services the user connected before it looks for any (docs/phase-42.md, E610).

use std::path::Path;

use ide_core::LockRepairing;
use ide_thread::ThreadId;

use crate::tabs::Tabs;
use crate::tool_book::{Connectors, ToolServer};

/// How many connections an agent is told of, and how long a name of the user's may be there.
const NAMED: usize = 40;
const NAME: usize = 60;

/// What the agent of `thread` is told, which is about to start in `folder`; nothing where an automation starts it.
pub(crate) fn to_thread(
    book: &ToolServer,
    connectors: &Connectors,
    tabs: &Tabs,
    (thread, folder): (&ThreadId, &Path),
) -> Option<String> {
    let mut unattended = book.unattended.lock_or_reset("the threads of automations");
    if unattended.remove(thread.as_str()) {
        return None;
    }
    drop(unattended);
    let desk = connectors.desk().filter(|desk| !desk.is_empty())?;
    let real = |folder: &Path| folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());
    let folder = real(folder);
    if tabs.is_apart(&folder) {
        return None;
    }
    let home = (tabs.kept().workspaces.into_iter())
        .filter(|workspace| workspace.trusted && workspace.remote.is_none())
        .map(|workspace| workspace.folder)
        .filter(|home| folder.starts_with(real(home)))
        .max_by_key(|home| home.components().count())?;
    sentence(&desk.named(&home))
}

pub(crate) fn sentence(known: &[(String, Option<&str>)]) -> Option<String> {
    let named = known.iter().take(NAMED).map(|(name, purpose)| {
        let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ");
        let name: String = name.chars().take(NAME).collect();
        match purpose {
            Some(purpose) => format!("{name} ({purpose})"),
            None => name,
        }
    });
    let named: Vec<String> = named.collect();
    (!named.is_empty()).then(|| {
        format!(
            "The user connected these services for this project: {}. Use them on your own where the task touches on \
             them: `find_connector_tools` names their actions, `use_connector` carries one out.",
            named.join(", ")
        )
    })
}
