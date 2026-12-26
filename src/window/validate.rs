//! Which of the window's menu commands work right now; unavailable ones show greyed out (E101).

use objc2::runtime::Sel;
use objc2::sel;
use objc2_app_kit::{NSControlStateValueOff, NSControlStateValueOn, NSMenuItem, NSMenuItemValidation};

use super::{Panel, WindowController, activity_bar, browser_commands, editor_commands};

/// Whether the command of the menu item `item` works in `controller`'s window right now; one that switches something
/// gets its tick.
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
    if action == Some(sel!(idePlanComment:)) {
        return ide_ui_agent::plan::keyboard_target(controller.context().agent(), controller).is_some();
    }
    if action == Some(sel!(ideContainerCommand:)) {
        return controller
            .context()
            .beyond()
            .tools
            .container_command_works(controller, item);
    }
    if action == Some(sel!(ideShowSessionSubagents:)) {
        return ide_ui_agent::can_show_work(
            controller.context().agent(),
            controller,
            ide_ui_agent::work::Part::Subagents,
        );
    }
    if action == Some(sel!(ideShowSessionBackground:)) {
        return ide_ui_agent::can_show_work(
            controller.context().agent(),
            controller,
            ide_ui_agent::work::Part::Background,
        );
    }
    if action == Some(sel!(ideShowPanel:)) {
        let current = controller.sidebar().shown_panel();
        tick(item, Panel::from_tag(item.tag()) == current && current.is_some());
        return true;
    }
    if action == Some(sel!(ideToggleActivitySymbol:)) {
        let hidden = activity_bar::hidden();
        let panel = Panel::from_tag(item.tag());
        let shown = panel.filter(|panel| !hidden.contains(panel));
        tick(item, shown.is_some());
        return shown.is_none_or(|panel| activity_bar::may_hide(panel, &hidden));
    }
    if action == Some(sel!(ideNewWorkspace:)) {
        return super::workspaces::enabled();
    }
    if action == Some(sel!(ideNextWorkspace:)) || action == Some(sel!(idePreviousWorkspace:)) {
        return super::workspaces::enabled() && controller.context().workspaces().of(controller.id()).len() > 1;
    }
    if action == Some(sel!(ideQuickOpen:)) || action == Some(sel!(ideSearchProject:)) {
        return controller.folder().has_workspace() || controller.folder().is_loading();
    }
    if action == Some(sel!(ideProjectSymbols:)) {
        return controller.folder().is_loading() || offers_symbols(controller);
    }
    if let Some(action) = action.filter(|action| browser_commands().contains(action)) {
        return ide_ui_browser::validate(controller.context().browser(), controller.handle().id(), action);
    }
    if action == Some(sel!(ideNewWorktreeThread:)) {
        let index = usize::try_from(item.tag()).unwrap_or(usize::MAX);
        let usable = super::agent_choices::for_window(controller)
            .worktree
            .get(index)
            .is_some_and(|(_, usable, _)| *usable);
        return usable && crate::window::worktree_thread::can_start(controller);
    }
    if action == Some(sel!(ideNewAcpThread:)) {
        let index = usize::try_from(item.tag()).unwrap_or(usize::MAX);
        return super::agent_choices::for_window(controller)
            .presets
            .get(index)
            .is_some_and(|(_, usable)| *usable);
    }
    if let Some(answer) = action.and_then(|action| tab_command(controller, action)) {
        return answer;
    }
    if let Some(answer) = action.and_then(|action| controller.panes().room().allows(action)) {
        return answer;
    }
    if let Some(answer) = controller.context().beyond().terminals.validate(controller, item) {
        return answer;
    }
    true
}

/// Whether the command `action` for the tabs of `controller`'s window can run; none for another command.
fn tab_command(controller: &WindowController, action: Sel) -> Option<bool> {
    let answer = match action {
        a if a == sel!(ideMergeAllWindows:) => !controller.tabs().apart().is_empty(),
        a if a == sel!(ideReopenClosedTab:) => controller.tabs().has_closed(),
        a if a == sel!(ideNextTab:) || a == sel!(idePreviousTab:) => controller
            .window()
            .and_then(|window| window.tabbedWindows())
            .is_some_and(|tabbed| tabbed.count() > 1),
        _ => return None,
    };
    Some(answer)
}

/// Whether language servers may answer for the folder of `controller`'s window. A remote workspace's copy is never
/// trusted, but its language servers run restricted (E213).
pub(super) fn offers_symbols(controller: &WindowController) -> bool {
    controller.folder().project_root().is_some_and(|root| {
        crate::trust::is_trusted(controller.context(), &root) || crate::window::remote_of(controller).is_some()
    })
}

fn tick(item: &NSMenuItem, on: bool) {
    item.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
}

/// Whether the command `action` of the menu item tagged `tag` needs more of the workspace's files than a remote
/// workspace's read-only copy gives (E215).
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
