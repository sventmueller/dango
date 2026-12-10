//! The terminals of a workspace as the iPhone companion lists them.

use ide_companion::Status;
use ide_ui_common::workspace_host::TabKind;
use ide_ui_companion::{Terminal, shown};

use crate::window::WindowController;

/// The terminal tabs of `controller`'s window, each with what it runs or why it waits or failed.
pub(crate) fn terminals(controller: &WindowController) -> Vec<Terminal> {
    let cx = controller.context();
    controller
        .documents()
        .iter()
        .filter(|d| d.kind == TabKind::Terminal)
        .map(|document| {
            let shell = cx.terminals().shell_of_tab(document.id);
            let red = document
                .status_colour()
                .is_some_and(|c| *c == *objc2_app_kit::NSColor::systemRedColor());
            let (status, detail) = match shell {
                _ if red => (Status::Waiting, String::new()),
                Some((Some(command), _, _)) => (Status::Running, command),
                // 130 is the shell's code for a command stopped with Ctrl-C, which the user asked for.
                Some((None, Some(code), folder)) if code != 0 && code != 130 => (Status::Failed, shown(&folder)),
                Some((None, _, folder)) => (Status::Idle, shown(&folder)),
                None => (Status::Idle, String::new()),
            };
            Terminal {
                tab: document.id,
                title: document.title(),
                status,
                detail,
            }
        })
        .collect()
}
