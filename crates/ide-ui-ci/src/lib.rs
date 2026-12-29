//! The CI panel (E12, E77, I8): the runs of HEAD on GitHub Actions or GitLab CI with their jobs and steps, logs in
//! tabs, re-running, starting and cancelling runs and jobs, a failed job's log for an agent, and the open merge
//! requests or pull requests and issues. It talks to the service only for folders the user trusts (E22), since their
//! remote decides where the app connects; tokens come from `ide_ci::Auth`, per host. The crate knows a window only as
//! a workspace by its id and reaches the app through its `Host` (E99).

mod actions;
mod clock;
mod host;
mod list;
mod load;
mod log_tab;
mod login;
mod logs;
mod model;
mod ops;
mod panel;
mod refresh;
mod rows;
mod sign_in;
mod ui;
mod work;

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_ui_common::workspace_host::Workspace;

pub use host::{BrowserHost, Host, OrdersHost, SettingsHost, SidebarHost, install};
pub use ide_ci::CI_HOSTS;
pub use load::{access, client, default_branch, default_branch_with, remote_client};
pub use login::CI_OAUTH_CLIENTS;
pub use logs::came_to_front;
pub use model::problem;
pub use ops::{open_agent, open_url};
pub use panel::State;
pub use work::run as on_lane;
pub use work::use_secrets;

/// Puts the CI panel of the window's folder `root` in place, the copy of `remote` for a remote workspace.
pub fn attach(state: &Rc<State>, window: Workspace, root: PathBuf, remote: Option<Rc<ide_ui_remote::Remote>>) {
    panel::CiPanel::attach(state, window, root, remote);
}

/// The client the CI panel of `window` found for its folder, once it read the service.
pub fn client_of(state: &State, window: Workspace) -> Option<ide_ci::Client> {
    state.panels.of(window).and_then(|p| p.read().client.clone())
}

/// What the runs of HEAD add up to and its word, once the CI panel of `window` read them.
pub fn head_state(state: &State, window: Workspace) -> Option<(ide_ci::State, &'static str)> {
    let panel = state.panels.of(window)?;
    let read = panel.read();
    if read.phase != model::Phase::Ready {
        return None;
    }
    ide_ci::Run::current_state(read.runs.iter().map(|r| &r.run)).map(|s| (s, model::word(s)))
}

/// The window shows its CI panel, or the panel's symbol again: a panel that waited for that starts reading.
pub fn shown(state: &State, window: Workspace) {
    if let Some(panel) = state.panels.of(window) {
        panel.wake();
    }
}

/// Something changed below `root`; the panel reads again when HEAD moved.
pub fn changed(state: &State, root: &Path) {
    for panel in state.panels.for_root(root) {
        panel.changed();
    }
}

/// The window closes: a login it waits for stops and lets the callback port go, and its panel goes.
pub fn window_closed(state: &State, window: Workspace) {
    if let Some(panel) = state.panels.of(window) {
        panel.cancel_login();
    }
    state.panels.detach(window);
}

/// The user changed the CI settings, so every panel reads again.
pub fn settings_changed(state: &State) {
    for panel in state.panels.live() {
        panel.start_over();
    }
}

/// The user trusts `root` now, so the panel may talk to its service.
pub fn trust_changed(state: &State, root: &Path) {
    for panel in state.panels.for_root(root) {
        panel.start_over();
    }
}

#[cfg(feature = "selftest")]
pub mod probe;
