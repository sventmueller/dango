//! The Automation module (`ide_ui_automation`) as the app reaches it: the panel and tabs of a window, and the app as
//! their host, which asks the server that keeps the window's workspace (E592, E593).

use ide_automations::wire::Call;
use ide_core::explain::Explained;
use ide_factory::OrderId;
use ide_layout::Tab;
use ide_ui_automation::{Answer, KeptAutomation, Place, Then};
use ide_ui_common::workspace_host::{Tabs, WorkspaceId};
use ide_wire::Reply;
use ide_wire::capability::AUTOMATIONS;
use splat_i18n::t;

use crate::app_host::AppHost;
use crate::server_tabs::Local;
use crate::server_workspaces::Failure;
use crate::window::WindowController;

pub(crate) fn attach(controller: &WindowController) {
    ide_ui_automation::attach(controller.context().automation(), controller.handle());
}

pub(crate) fn shown(controller: &WindowController) {
    ide_ui_automation::shown(controller.context().automation(), controller.handle());
}

pub(crate) fn window_closed(controller: &WindowController) {
    ide_ui_automation::window_closed(controller.context().automation(), controller.handle());
}

/// What the layout keeps of the automation's tab with `key`.
pub(crate) fn kept(controller: &WindowController, key: &str) -> Option<Tab> {
    Tab::new(&ide_ui_automation::kept_tab(controller.context().automation(), key)?)
}

/// Opens the automation's tab that came back with the layout; none where `tab` is of another kind.
pub(crate) fn reopen(controller: &WindowController, tab: &Tab) -> Option<bool> {
    let kept: KeptAutomation = tab.read()?;
    Some(ide_ui_automation::reopen(
        controller.context().automation(),
        controller.handle(),
        &kept,
    ))
}

/// What the server's `reply` says to a call that asked for `kind`.
fn answer(kind: Kind, reply: Result<Reply, Failure>) -> Result<Answer, Explained> {
    let said = |why: &dyn std::fmt::Display| Explained(why.to_string());
    let content = match reply {
        Ok(Reply::Answer(Some(content))) => content,
        Ok(other) => return Err(said(&Failure::unexpected(&other))),
        Err(why) => return Err(said(&why)),
    };
    let read = match kind {
        Kind::List => content.read().map(Answer::List),
        Kind::Runs => content.read().map(Answer::Runs),
        Kind::Run => content.read().map(Answer::Run),
        Kind::Project => content.read().map(Answer::Project),
    };
    read.map_err(|why| said(&why))
}

/// What a call is answered with.
#[derive(Clone, Copy)]
enum Kind {
    List,
    Runs,
    Run,
    Project,
}

impl Kind {
    fn of(call: &Call) -> Kind {
        match call {
            Call::Output { .. } => Kind::Run,
            Call::Runs { .. } => Kind::Runs,
            Call::Project { .. } | Call::Release { .. } => Kind::Project,
            _ => Kind::List,
        }
    }
}

impl ide_ui_automation::ServerHost for AppHost {
    fn place(&self, workspace: WorkspaceId) -> Option<Place> {
        let (server, workspace) = crate::window::workspaces::listed_as(&*self.window(workspace)?)?;
        Some(Place { server, workspace })
    }

    fn refuses(&self, place: &Place) -> Option<String> {
        let cx = self.context();
        let client = match &place.server {
            Some(server) => cx.servers().client(server),
            None => cx.server().client(),
        };
        let older = client.is_some_and(|client| !client.can(AUTOMATIONS));
        older.then(|| t("Dieser Server ist zu alt für Automationen. Aktualisiere ihn.").to_owned())
    }

    fn ask(&self, place: &Place, call: Call, then: Then) {
        let kind = Kind::of(&call);
        match ide_wire::Call::addon(AUTOMATIONS, &call) {
            Ok(call) => {
                let answered = move |_: &_, reply| then(answer(kind, reply));
                crate::server_workspaces::ask_on(&self.context(), place.server.clone(), call, answered);
            }
            Err(why) => then(Err(Explained(why.to_string()))),
        }
    }
}

impl ide_ui_automation::OpenHost for AppHost {
    fn show_tab(&self, workspace: WorkspaceId, tab: &str) -> bool {
        let Some(controller) = self.window(workspace) else {
            return false;
        };
        let cx = controller.context();
        let Some(Local::Agent(thread)) = cx.server_tabs().bindings().local_of(tab) else {
            return false;
        };
        let agent = (ide_ui_agent::of_workspace(cx.agent(), &*controller).into_iter())
            .find(|agent| agent.thread_id().as_str() == thread);
        let Some(shown) = agent.and_then(|agent| agent.tab()) else {
            return false;
        };
        controller.handle().select_tab_by_id(shown);
        true
    }

    fn show_order(&self, workspace: WorkspaceId, order: &str) -> bool {
        self.window(workspace).is_some_and(|controller| {
            let order = OrderId(order.to_owned());
            ide_ui_factory::open_order(controller.handle(), controller.context().factory_ui(), &order)
        })
    }

    fn show_page(&self, workspace: WorkspaceId, url: &str) {
        if let Some(controller) = self.window(workspace) {
            crate::remote::open_page(&controller, url);
        }
    }
}

impl ide_ui_automation::Host for AppHost {}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
