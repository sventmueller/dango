//! Which of the window's menu commands work right now; unavailable ones show greyed out (E101).

use objc2::runtime::Sel;
use objc2::sel;
use objc2_app_kit::{NSControlStateValueOff, NSControlStateValueOn, NSMenuItem, NSMenuItemValidation};

use super::{Panel, WindowController, activity_bar, browser_commands};

impl WindowController {
    pub(super) fn validate(&self, item: &NSMenuItem) -> bool {
        let action = item.action();
        if let Some(editor) = action.and_then(|action| self.editor_for_action(action)) {
            return editor.validateMenuItem(item);
        }
        // The main menu's items serve every window, so the reason goes again where the files are on this Mac.
        if action.is_some_and(|action| needs_files(action, item.tag())) {
            let remote = crate::window::remote_of(self).is_some();
            item.setToolTip(remote.then(|| crate::util::ns(crate::remote::unavailable())).as_deref());
            if remote {
                return false;
            }
        }
        if action == Some(sel!(idePlanComment:)) {
            return ide_ui_agent::plan::keyboard_target(self.context().agent(), self).is_some();
        }
        if action == Some(sel!(ideContainerCommand:)) {
            return crate::containers_panel::validate(self, item);
        }
        if action == Some(sel!(ideShowSessionSubagents:)) {
            return ide_ui_agent::can_show_work(self.context().agent(), self, ide_ui_agent::work::Part::Subagents);
        }
        if action == Some(sel!(ideShowSessionBackground:)) {
            return ide_ui_agent::can_show_work(self.context().agent(), self, ide_ui_agent::work::Part::Background);
        }
        if action == Some(sel!(ideShowPanel:)) {
            let current = self.sidebar().shown_panel();
            let on = Panel::from_tag(item.tag()) == current && current.is_some();
            item.setState(if on {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            return true;
        }
        if action == Some(sel!(ideToggleActivitySymbol:)) {
            let hidden = activity_bar::hidden();
            let shown = Panel::from_tag(item.tag()).is_some_and(|panel| !hidden.contains(&panel));
            item.setState(if shown {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            let panels_hidden = hidden.iter().filter(|p| **p != Panel::Workspaces).count();
            return !shown
                || item.tag() == Panel::Workspaces.tag()
                || panels_hidden + 1 < activity_bar::choosable().count() - 1;
        }
        if action == Some(sel!(ideNewWorkspace:)) {
            return super::workspaces::enabled();
        }
        if action == Some(sel!(ideNextWorkspace:)) || action == Some(sel!(idePreviousWorkspace:)) {
            return super::workspaces::enabled() && self.context().workspaces().of(self.id()).len() > 1;
        }
        if action == Some(sel!(ideQuickOpen:)) || action == Some(sel!(ideSearchProject:)) {
            return self.folder().has_workspace();
        }
        if action == Some(sel!(ideProjectSymbols:)) {
            // A remote workspace's copy is never trusted, but its language servers run restricted (E213).
            return self
                .folder()
                .project_root()
                .is_some_and(|root| crate::project::is_trusted(&root) || crate::window::remote_of(self).is_some());
        }
        if let Some(action) = action.filter(|action| browser_commands().contains(action)) {
            return crate::browser::validate(self, action);
        }
        if action == Some(sel!(ideNewWorktreeThread:)) {
            let index = usize::try_from(item.tag()).unwrap_or(usize::MAX);
            let usable = super::agent_choices::for_window(self)
                .worktree
                .get(index)
                .is_some_and(|(_, usable, _)| *usable);
            return usable && crate::worktrees::can_start(self);
        }
        if action == Some(sel!(ideNewAcpThread:)) {
            let index = usize::try_from(item.tag()).unwrap_or(usize::MAX);
            return super::agent_choices::for_window(self)
                .presets
                .get(index)
                .is_some_and(|(_, usable)| *usable);
        }
        if action == Some(sel!(ideMergeAllWindows:)) {
            return !super::documents::tabs_apart(self).is_empty();
        }
        if action == Some(sel!(ideNextTab:)) || action == Some(sel!(idePreviousTab:)) {
            return self
                .window()
                .and_then(|window| window.tabbedWindows())
                .is_some_and(|tabbed| tabbed.count() > 1);
        }
        if let Some(answer) = self.validate_pane_command(action) {
            return answer;
        }
        if let Some(answer) = crate::terminal::validate(self, item) {
            return answer;
        }
        true
    }
}

/// Whether the command `action` of the menu item tagged `tag` needs more of the workspace's files than a remote
/// workspace's read-only copy gives (E215).
fn needs_files(action: Sel, tag: isize) -> bool {
    if action == sel!(ideShowPanel:) {
        return Panel::from_tag(tag).is_some_and(|panel| !crate::remote::offers(panel));
    }
    action == sel!(ideNewWorktreeThread:)
}

impl WindowController {
    /// Whether a command on the panes of the tab in front can run: moving through panes needs two, closing one needs
    /// two or a document in it, filling the tab with one needs two, moving through a pane's tabs needs two in it.
    fn validate_pane_command(&self, action: Option<Sel>) -> Option<bool> {
        let action = action?;
        let (panes, documents, zoomed) = self.panes().commands().unwrap_or((0, 0, false));
        let answer = match action {
            a if a == sel!(ideFocusNextPanel:) => panes > 1,
            a if a == sel!(ideClosePane:) => panes > 1 || documents > 0,
            a if a == sel!(ideZoomPane:) => panes > 1 || zoomed,
            a if a == sel!(ideNextPaneTab:) || a == sel!(idePreviousPaneTab:) => documents > 1,
            a if a == sel!(ideSplitRight:) || a == sel!(ideSplitBelow:) => panes > 0,
            _ => return None,
        };
        Some(answer)
    }
}
