//! Which of the window's menu commands work right now; unavailable ones show greyed out (E101).

use objc2::runtime::Sel;
use objc2::sel;
use objc2_app_kit::{NSMenuItem, NSMenuItemValidation};

use super::{Panel, WindowController, commands, editor_commands};

/// Whether the command of the menu item `item` works in `controller`'s window right now.
pub(super) fn menu_item(controller: &WindowController, item: &NSMenuItem) -> bool {
    let action = item.action();
    if let Some(editor) =
        action.and_then(|action| editor_commands::editor_for(controller.tabs().current().as_deref(), action))
    {
        return editor.validateMenuItem(item);
    }
    // The main menu's items serve every window, so the reason goes again where the files are on this Mac.
    if action.is_some_and(|action| needs_files(action, item.tag())) {
        let remote = crate::window::remote_of(controller).is_some();
        item.setToolTip(
            remote
                .then(|| crate::util::ns(crate::window::remote::unavailable()))
                .as_deref(),
        );
        if remote {
            return false;
        }
    }
    action
        .and_then(|action| commands::works(controller, action, item))
        .unwrap_or(true)
}

/// Whether language servers may answer for the folder of `controller`'s window. A remote workspace's copy is never
/// trusted, but its language servers run restricted.
pub(super) fn offers_symbols(controller: &WindowController) -> bool {
    controller.folder().project_root().is_some_and(|root| {
        crate::trust::is_trusted(controller.context(), &root) || crate::window::remote_of(controller).is_some()
    })
}

/// Whether the command `action` of the menu item tagged `tag` needs more of the workspace's files than a remote
/// workspace's read-only copy gives.
fn needs_files(action: Sel, tag: isize) -> bool {
    if action == sel!(ideShowPanel:) {
        return Panel::from_tag(tag).is_some_and(|panel| !crate::window::remote::offers(panel));
    }
    action == sel!(ideNewWorktreeThread:)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_worktree_and_the_panels_a_remote_workspace_lacks_need_the_files() {
        assert!(needs_files(sel!(ideNewWorktreeThread:), 0));
        for panel in Panel::ALL {
            assert_eq!(
                needs_files(sel!(ideShowPanel:), panel.tag()),
                !crate::window::remote::offers(panel)
            );
        }
    }

    #[test]
    fn other_commands_and_a_tag_of_no_panel_need_none() {
        assert!(!needs_files(sel!(ideNewTerminal:), Panel::Files.tag()));
        assert!(!needs_files(sel!(ideShowPanel:), -1));
    }
}
