//! The server's agent sessions as the iPhone shows them.

use ide_companion::ThreadView;
use ide_server_agents::sessions::Agent;

use super::ids::Ids;
use super::{Host, settings, view};

/// Agent session `agent` as the iPhone shows it, with the model, effort and mode it runs with and offers.
pub fn thread_view(hub: &dyn Host, ids: &Ids, agent: &Agent) -> ThreadView {
    let session = super::names::of_agent(hub, ids, agent, None);
    thread_view_as(hub, &session, ids, agent)
}

/// [`thread_view`] under the id `session` the iPhone asked by.
pub(super) fn thread_view_as(hub: &dyn Host, session: &str, ids: &Ids, agent: &Agent) -> ThreadView {
    let workspace = workspace_of_agent(hub, ids, agent);
    let mut shown = view::view(session, &workspace, &agent.thread);
    settings::offered(hub, agent).fill(&mut shown);
    hub.companion()
        .prompted()
        .name_lines(agent.id, &agent.thread, &mut shown);
    shown
}

/// The id of the workspace agent session `agent` is shown in: that of the tab naming it, else that of its folder.
pub(crate) fn workspace_of_agent(hub: &dyn Host, ids: &Ids, agent: &Agent) -> String {
    let kept = hub.tabs().kept();
    let conversation = agent.thread.session();
    let named = kept.workspaces.iter().find(|workspace| {
        workspace.tabs.iter().any(|tab| {
            tab.session == Some(agent.id)
                || conversation.is_some_and(|c| tab.backing == ide_companion::Backing::Agent(c.to_owned()))
        })
    });
    ids.workspace(named.map_or(agent.thread.cwd(), |workspace| &workspace.folder))
}
