//! Opens an agent tab on a session of the registry it did not start, such as a work order's (E184), which it shows from
//! its feed, wearing the order's badge and keeping mode and sandbox as the order set them.

use std::rc::Rc;

use ide_ui_common::workspace_host::AsWorkspace;

use crate::Agent;
use crate::driven::{Attach, Driven};
use crate::source::Source;
use crate::tab::AgentTab;

/// Opens an agent tab on the running session `attach` names in `controller`'s workspace, or brings the tab on it
/// to the front; `done` gets the tab on the main thread, later where the registry is in another process (E430), and
/// `None` when the session is gone or has ended. `state` holds the agent tabs.
pub fn attach(
    controller: &(impl AsWorkspace + ?Sized),
    state: &Rc<crate::State>,
    attach: Attach,
    done: impl FnOnce(Option<Rc<AgentTab>>) + 'static,
) {
    let controller = controller.as_workspace();
    let open = (state.tabs().iter())
        .find(|tab| tab.belongs_to(&controller) && tab.driven_session() == Some(attach.session))
        .cloned();
    if let Some(tab) = open {
        tab.select();
        return done(Some(tab));
    }
    let (state, title) = (Rc::clone(state), attach.title.clone());
    Driven::subscribe_then(&attach, move |driven| {
        done(driven.and_then(|driven| open_on(&controller, &state, driven, title)));
    });
}

/// Opens an agent tab in `controller`'s workspace on the session `driven` follows, titled `title`.
fn open_on(
    controller: &ide_ui_common::workspace_host::Workspace,
    state: &Rc<crate::State>,
    driven: Driven,
    title: String,
) -> Option<Rc<AgentTab>> {
    let Some(thread) = driven.snapshot() else {
        driven.leave();
        return None;
    };
    let cwd = thread.cwd().to_path_buf();
    let badge = driven.badge().to_string();
    let source = Source::Driven(driven);
    let tab = crate::opening::shared(crate::opening::build(
        controller,
        state,
        Agent::Claude,
        cwd,
        thread,
        source,
    ));
    {
        let mut tab_state = tab.state.borrow_mut();
        tab_state.set_custom_title(title);
        if !tab_state.sandbox() {
            tab_state.toggle_sandbox();
        }
    }
    tab.views.header().set_badge(Some(&badge));
    crate::opening::add_to_window(&tab, state, controller);
    state.agent_tabs.tabs.borrow_mut().push(tab.clone());
    tab.take_feed();
    crate::agent_panel::changed(state, controller);
    tab.select();
    Some(tab)
}
