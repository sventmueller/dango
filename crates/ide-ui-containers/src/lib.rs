//! The Containers panel (B33, E136): containers, images, volumes and Compose projects of a Docker context chosen per
//! window, through the `docker` command line; its commands in the panel's context menu and the Containers menu. The
//! crate knows a window only as a workspace by its id and reaches the app through its `Host` (E99).

mod docker;
mod host;
mod model;
mod panel;

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_docker::board::Node;
use ide_docker::{Action, Compose};
use ide_ui_common::workbench::{Panel, Panels, window_of};
use ide_ui_common::workspace_host::Workspace;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSMenu, NSMenuItem};
use splat_i18n::{t, tf};

use model::Command;

pub use host::{Host, OpenHost, SidebarHost, State, TrustHost, install};
pub use model::Reach;
pub use panel::ContainersPanel;

/// Runs `f` with the panel `id`, if its window is still open.
pub(crate) fn with_panel(id: u64, f: impl FnOnce(&ContainersPanel)) {
    if MainThreadMarker::new().is_some() {
        host::host().state().panels.with(id, f);
    }
}

fn of(state: &State, window: Workspace) -> Option<Retained<ContainersPanel>> {
    state.panels.of(window)
}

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
        panel.refresh();
    }
}

/// The window's folder closes: its panel stops watching Docker and goes.
pub fn window_closed(state: &State, window: Workspace) {
    let id = window_of(window.id());
    for panel in state.panels.all().iter().filter(|p| p.window() == id) {
        panel.stop_watching();
    }
    state.panels.detach(window);
}

/// Whether `command` applies to `row` of `panel`, which may be no row.
fn applies(command: Command, panel: &ContainersPanel, row: Option<&ide_docker::board::Row>) -> bool {
    let reach = panel.ivars().reach.borrow().clone();
    let board = panel.ivars().board.borrow();
    let trusted = match panel.remote() {
        Some(remote) => remote.runs_there(),
        None => host::host().is_trusted(panel.root()),
    };
    command.applies_to(&reach, &board, trusted, row)
}

fn command_item(mtm: MainThreadMarker, command: Command) -> Retained<NSMenuItem> {
    ide_ui_common::util::tagged(mtm, command.title(), sel!(ideContainerCommand:), "", command.tag())
}

/// The Containers menu between Debug and Window (E101): every command of the panel, on its selected row.
pub fn menu(mtm: MainThreadMarker) -> Retained<NSMenuItem> {
    let mut items = Vec::new();
    for group in [
        &[Command::Start, Command::Stop, Command::Restart][..],
        &[Command::Logs, Command::Shell, Command::OpenPort],
        &[Command::Up, Command::Down, Command::Pull],
        &[Command::Remove, Command::Prune, Command::Refresh],
    ] {
        if !items.is_empty() {
            items.push(ide_ui_common::util::separator(mtm));
        }
        items.extend(group.iter().map(|c| command_item(mtm, *c)));
    }
    ide_ui_common::util::submenu(mtm, t("Container"), items).0
}

/// Fills the panel's context menu with what applies to the clicked row.
pub(crate) fn fill_menu(panel: &ContainersPanel, menu: &NSMenu) {
    menu.removeAllItems();
    let row = panel.chosen();
    let mtm = panel.mtm();
    let mut last_group = 0;
    for (group, command) in [
        (0, Command::Start),
        (0, Command::Stop),
        (0, Command::Restart),
        (1, Command::Logs),
        (1, Command::Shell),
        (1, Command::OpenPort),
        (2, Command::Up),
        (2, Command::Down),
        (2, Command::Pull),
        (3, Command::Remove),
    ] {
        if !applies(command, panel, row.as_ref()) {
            continue;
        }
        if menu.numberOfItems() > 0 && group != last_group {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
        }
        last_group = group;
        menu.addItem(&command_item(mtm, command));
    }
}

/// Whether the Containers menu's `item` applies in `window`; greyed without `docker` (E101).
pub fn validate(state: &State, window: Workspace, item: &NSMenuItem) -> bool {
    window.parts_ready();
    let (Some(panel), Some(command)) = (of(state, window), Command::from_tag(item.tag())) else {
        return false;
    };
    applies(command, &panel, panel.chosen().as_ref())
}

/// Does the command of menu item `tag` in `window`.
pub fn perform(state: &State, window: Workspace, tag: isize) {
    window.parts_ready();
    let (Some(panel), Some(command)) = (of(state, window), Command::from_tag(tag)) else {
        return;
    };
    let row = panel.chosen();
    if !applies(command, &panel, row.as_ref()) {
        return;
    }
    let node = row.map(|r| r.node);
    let context = panel.context();
    let host = host::host();
    match (command, node) {
        (Command::Start, Some(Node::Container(id))) => panel.act(Action::Start, &id),
        (Command::Stop, Some(Node::Container(id))) => panel.act(Action::Stop, &id),
        (Command::Restart, Some(Node::Container(id))) => panel.act(Action::Restart, &id),
        (Command::Logs, Some(Node::Container(id))) => {
            let title = tf("Logs: {}", &[&name_of(&panel, &id)]);
            host.open_passing(window.id(), panel.root(), &title, ide_docker::logs_line(&context, &id));
        }
        (Command::Shell, Some(Node::Container(id))) => {
            let title = tf("Shell: {}", &[&name_of(&panel, &id)]);
            host.open_passing(window.id(), panel.root(), &title, ide_docker::shell_line(&context, &id));
        }
        (Command::OpenPort, Some(Node::Container(id))) => {
            let url = panel
                .ivars()
                .board
                .borrow()
                .container(&id)
                .and_then(ide_docker::Container::url);
            if let Some(url) = url {
                host.open_page(window.id(), &url);
            }
        }
        (Command::Up | Command::Down | Command::Pull, Some(Node::Project(_, Some(file)))) => {
            let action = match command {
                Command::Up => Compose::Up,
                Command::Down => Compose::Down,
                _ => Compose::Pull,
            };
            panel.compose(action, &file);
        }
        (Command::Remove, Some(node)) => remove(window, &panel, &node),
        (Command::Prune, _) => prune(window, &panel),
        (Command::Refresh, _) => panel.refresh(),
        _ => {}
    }
}

fn name_of(panel: &ContainersPanel, id: &str) -> String {
    model::name_of(&panel.ivars().board.borrow(), id)
}

/// Asks before deleting a container, an image or a volume; the destructive button is never the default.
fn remove(window: Workspace, panel: &ContainersPanel, node: &Node) {
    let Some(window) = window.window() else { return };
    let context = panel.context();
    let (name, info, command) = match node {
        Node::Container(id) => (
            name_of(panel, id),
            t("Der Container wird entfernt; was er außerhalb von Volumes gespeichert hat, geht verloren."),
            ide_docker::container(&context, Action::Remove, id),
        ),
        Node::Image(reference) => (
            reference.clone(),
            t("Das Image wird von diesem Docker entfernt; es lässt sich wieder holen oder bauen."),
            ide_docker::remove_image(&context, reference),
        ),
        Node::Volume(name) => (
            name.clone(),
            t("Das Volume und alle Daten darin werden gelöscht. Das lässt sich nicht rückgängig machen."),
            ide_docker::remove_volume(&context, name),
        ),
        Node::Section(_) | Node::Project(..) => return,
    };
    let id = panel.id();
    ide_ui_git::confirm_delete(
        &window,
        &tf("„{}“ löschen?", &[&name]),
        info,
        t("Löschen"),
        move || {
            with_panel(id, |panel| panel.run(command));
        },
    );
}

/// Asks before `docker system prune`.
fn prune(window: Workspace, panel: &ContainersPanel) {
    let Some(window) = window.window() else { return };
    let command = ide_docker::prune(&panel.context());
    let id = panel.id();
    ide_ui_git::confirm_delete(
        &window,
        &tf("Ungenutzte Docker-Daten in „{}“ aufräumen?", &[&panel.context()]),
        t(
            "Gelöscht werden gestoppte Container, ungenutzte Netzwerke, Images ohne Namen und der Build-Cache. Volumes bleiben.",
        ),
        t("Aufräumen"),
        move || {
            with_panel(id, |panel| panel.run(command));
        },
    );
}

#[cfg(test)]
mod testing;

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
