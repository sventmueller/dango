//! The Containers panel's commands (E101): the menu Containers and the list's context menu, what applies to a row and
//! what each does in a window.

use std::rc::Rc;

use ide_docker::board::{Node, Row};
use ide_docker::{Action, Compose};
use ide_ui_common::workbench::Panels;
use ide_ui_common::workspace_host::Workspace;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSMenu, NSMenuItem};
use splat_i18n::{t, tf};

use crate::flow::Event;
use crate::host::{State, host, of, with_panel};
use crate::model::{self, Command, Origin};
use crate::panel::ContainersPanel;

/// Whether `command` applies to the row `chosen` in `panel`, which may be no row; to nothing but a read once the panel
/// reads from elsewhere than what it shows.
fn applies(command: Command, panel: &ContainersPanel, chosen: Option<&(Rc<Origin>, Row)>) -> bool {
    let flow = panel.flow();
    let origin = chosen.map(|(origin, _)| origin).or(flow.origin());
    if command != Command::Refresh && !origin.is_some_and(|origin| flow.is_from(origin, &panel.now())) {
        return false;
    }
    let trusted = match panel.remote() {
        Some(remote) => remote.runs_there(),
        None => host().is_trusted(panel.root()),
    };
    command.applies_to(flow.reach(), flow.board(), trusted, chosen.map(|(_, row)| row))
}

pub(crate) fn command_item(mtm: MainThreadMarker, command: Command) -> Retained<NSMenuItem> {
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
    let chosen = panel.chosen();
    if !applies(command, &panel, chosen.as_ref()) {
        return;
    }
    if command == Command::Refresh {
        return panel.tell(Event::Refresh);
    }
    let shown = panel.flow().origin().cloned();
    let (origin, node) = match chosen {
        Some((origin, row)) => (Some(origin), Some(row.node)),
        None => (shown, None),
    };
    let Some(origin) = origin else { return };
    let context = &origin.context;
    let host = host();
    match (command, node) {
        (Command::Start | Command::Stop | Command::Restart, Some(Node::Container(id))) => {
            let action = match command {
                Command::Start => Action::Start,
                Command::Stop => Action::Stop,
                _ => Action::Restart,
            };
            panel.run(&origin, ide_docker::container(context, action, &id));
        }
        (Command::Logs, Some(Node::Container(id))) => {
            let title = tf("Logs: {}", &[&name_of(&panel, &id)]);
            host.open_passing(window.id(), panel.root(), &title, ide_docker::logs_line(context, &id));
        }
        (Command::Shell, Some(Node::Container(id))) => {
            let title = tf("Shell: {}", &[&name_of(&panel, &id)]);
            host.open_passing(window.id(), panel.root(), &title, ide_docker::shell_line(context, &id));
        }
        (Command::OpenPort, Some(Node::Container(id))) => {
            let url = panel.flow().board().container(&id).and_then(ide_docker::Container::url);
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
            panel.run(&origin, ide_docker::compose(context, action, &file));
        }
        (Command::Remove, Some(node)) => {
            let question = model::removal(&origin, panel.flow().board(), &node);
            if let Some(question) = question {
                ask(window, &panel, origin, question);
            }
        }
        (Command::Prune, _) => {
            let question = model::pruning(&origin);
            ask(window, &panel, origin, question);
        }
        _ => {}
    }
}

fn name_of(panel: &ContainersPanel, id: &str) -> String {
    model::name_of(panel.flow().board(), id)
}

/// Asks `question` about what was read from `origin` before its command runs there; the destructive button is never the
/// default.
fn ask(window: Workspace, panel: &ContainersPanel, origin: Rc<Origin>, question: model::Question) {
    let Some(window) = window.window() else { return };
    let id = panel.id();
    let model::Question {
        message,
        info,
        action,
        command,
    } = question;
    ide_ui_common::alert::confirm_delete(&window, &message, info, action, move || {
        with_panel(id, |panel| panel.run(&origin, command));
    });
}

impl ContainersPanel {
    /// Fills the panel's context menu with what applies to the clicked row.
    pub(crate) fn fill_menu(&self, menu: &NSMenu) {
        menu.removeAllItems();
        let row = self.chosen();
        let mtm = self.mtm();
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
            if !applies(command, self, row.as_ref()) {
                continue;
            }
            if menu.numberOfItems() > 0 && group != last_group {
                menu.addItem(&NSMenuItem::separatorItem(mtm));
            }
            last_group = group;
            menu.addItem(&command_item(mtm, command));
        }
    }
}
