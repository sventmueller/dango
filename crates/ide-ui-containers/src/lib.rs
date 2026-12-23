//! The Containers panel (B33, E136): containers, images, volumes and Compose projects of a Docker context chosen per
//! window, through the `docker` command line; its commands in the panel's context menu and the Containers menu. The
//! crate knows a window only as a workspace by its id and reaches the app through its `Host` (E99).

mod commands;
mod docker;
mod flow;
mod host;
mod model;
mod panel;
mod work;

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_ui_common::workbench::{Panel, Panels, window_of};
use ide_ui_common::workspace_host::Workspace;

use flow::Event;
use host::{of, with_panel};
use panel::ContainersPanel;

pub use commands::{menu, perform, validate};
pub use host::{Host, OpenHost, SidebarHost, State, TrustHost, install};
pub use model::Reach;

/// The window shows the folder `root`, the copy of `remote` for a remote workspace: its panel reads Docker, whether
/// or not the folder is trusted, since nothing of the folder runs for reading.
pub fn attach(state: &State, window: Workspace, root: PathBuf, remote: Option<Rc<ide_ui_remote::Remote>>) {
    window_closed(state, window);
    let panel = ContainersPanel::new(
        window.mtm(),
        state.panels.next_id(),
        window_of(window.id()),
        root,
        remote,
    );
    let (page, header) = panel.build();
    window.set_panel_page(Panel::Containers, &page);
    window.set_panel_accessory(Panel::Containers, &header);
    state.panels.insert(panel.id(), panel.clone());
    let host = host::host();
    if host.shown_panel(window.id()) == Some(Panel::Containers) {
        panel.start();
    } else if !host.symbol_hidden(Panel::Containers) {
        let id = panel.id();
        ide_ui_common::util::main_after(PRELOAD_AFTER, move || with_panel(id, ContainersPanel::preload));
    }
}

/// How long after its window opens a panel that does not show reads Docker, so the launch has finished first; one whose
/// symbol the user hid (E80) reads only once it shows.
const PRELOAD_AFTER: std::time::Duration = std::time::Duration::from_secs(3);

/// The window shows its Containers panel: the panel watches Docker from now on.
pub fn shown(state: &State, window: Workspace) {
    if let Some(panel) = of(state, window) {
        panel.start();
    }
}

/// The user let the remote workspace `root` run programs on its server: its panels read Docker there (E216).
pub fn trust_changed(state: &State, root: &Path) {
    for panel in state.panels.for_root(root) {
        panel.tell(Event::Refresh);
    }
}

/// The window's folder closes: its panel stops watching Docker and goes.
pub fn window_closed(state: &State, window: Workspace) {
    let id = window_of(window.id());
    for panel in state.panels.all().iter().filter(|p| p.window() == id) {
        panel.tell(Event::Closed);
    }
    state.panels.detach(window);
}

#[cfg(feature = "selftest")]
pub mod probe;
