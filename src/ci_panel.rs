//! The CI panel (E12, E77, I8) as the app reaches it: `ide_ui_ci` by the window, with the app context's state handed
//! along (E143), and the app as the panel's host.

use std::path::Path;
use std::rc::Rc;

use ide_ui_common::workbench::Panel;
use ide_ui_common::workspace_host::{Workspace, WorkspaceId};
use objc2::MainThreadMarker;

use crate::context::AppContext;
use crate::host::AppHost;
use crate::window::WindowController;

pub(crate) use ide_ui_ci::{
    CI_HOSTS, CI_OAUTH_CLIENTS, access, client, default_branch, on_lane, problem, remote_client, use_secrets,
};

impl ide_ui_ci::SidebarHost for AppHost {
    fn shown_panel(&self, workspace: WorkspaceId) -> Option<Panel> {
        self.window(workspace)?.sidebar().shown_panel()
    }

    fn symbol_hidden(&self, panel: Panel) -> bool {
        crate::window::symbol_hidden(panel)
    }
}

impl ide_ui_ci::SettingsHost for AppHost {
    fn show_settings(&self, mtm: MainThreadMarker) {
        crate::settings::show_ci(&self.context(), mtm);
    }

    fn settings_changed(&self) {
        crate::settings::ci_changed(&self.context());
    }
}

impl ide_ui_ci::OrdersHost for AppHost {
    fn has_leitstand(&self, root: &Path) -> bool {
        crate::leitstand::has(&self.context(), root)
    }

    fn new_order_from_issue(&self, workspace: WorkspaceId, prefill: ide_ui_factory::model::draft::Prefill) {
        ide_ui_factory::new_order_from_issue(Workspace::new(workspace), self.context().factory_ui(), prefill);
    }
}

impl ide_ui_ci::BrowserHost for AppHost {
    fn open_tab(&self, workspace: WorkspaceId, url: &str) {
        if let Some(c) = self.window(workspace) {
            crate::browser::open_tab(&c, Some(url));
        }
    }
}

impl ide_ui_ci::Host for AppHost {
    fn state(&self) -> Rc<ide_ui_ci::State> {
        self.context().ci().clone()
    }
}

/// Puts the CI panel of the window's folder in place.
pub(crate) fn attach(controller: &WindowController) {
    let Some(root) = controller.folder().project_root() else {
        return;
    };
    let remote = crate::window::remote_of(controller);
    ide_ui_ci::attach(controller.context().ci(), controller.handle(), root, remote);
}

/// The client the CI panel of `controller`'s window found for its folder, once it read the service.
pub(crate) fn client_of(controller: &WindowController) -> Option<ide_ci::Client> {
    ide_ui_ci::client_of(controller.context().ci(), controller.handle())
}

/// What the runs of HEAD add up to and its word, once the CI panel of `controller`'s window read them.
pub(crate) fn head_state(controller: &WindowController) -> Option<(ide_ci::State, &'static str)> {
    ide_ui_ci::head_state(controller.context().ci(), controller.handle())
}

/// The window shows its CI panel, or the panel's symbol again: a panel that waited for that starts reading.
pub(crate) fn shown(controller: &WindowController) {
    if let Some(remote) = crate::window::remote_of(controller).filter(|remote| !remote.runs_there()) {
        remote.ask_run_there();
    }
    ide_ui_ci::shown(controller.context().ci(), controller.handle());
}

/// Something changed below `root`; the panel reads again when HEAD moved.
pub(crate) fn changed(cx: &AppContext, root: &Path) {
    ide_ui_ci::changed(cx.ci(), root);
}

/// The window of `controller` closes: a login it waits for stops and lets the callback port go, and its panel goes.
pub(crate) fn window_closed(controller: &WindowController) {
    ide_ui_ci::window_closed(controller.context().ci(), controller.handle());
}

/// The user changed the CI settings, so every panel reads again.
pub(crate) fn settings_changed() {
    ide_ui_ci::settings_changed(crate::context::app().ci());
}

/// The user trusts `root` now, so the panel may talk to its service.
pub(crate) fn trust_changed(cx: &AppContext, root: &Path) {
    ide_ui_ci::trust_changed(cx.ci(), root);
}

/// A tab of `controller`'s window may have come to the front: the log tabs that left out a read and show now read.
pub(crate) fn came_to_front(controller: &WindowController) {
    ide_ui_ci::came_to_front(controller.context().ci(), controller.handle());
}

/// Opens a new AI tab in `controller`'s window for a failed job's log.
pub(crate) fn open_agent(controller: &WindowController) -> Option<Rc<ide_ui_agent::AgentTab>> {
    ide_ui_ci::open_agent(controller.handle())
}

/// Opens `url` in a browser tab of `controller`'s window, or in the default browser.
pub(crate) fn open_url(controller: Option<&WindowController>, url: &str) {
    ide_ui_ci::open_url(controller.map(WindowController::handle), url);
}

#[cfg(feature = "selftest")]
pub(crate) use ide_ui_ci::selftest;
