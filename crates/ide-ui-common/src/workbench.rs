//! What only Dango's folder windows have beyond the shared [`crate::workspace_host`] (G6 of phase 15): the panels
//! beside the activity bar, the inspector, preview tabs, the native windows of a window's tabs, the folder a window
//! shows, the user's shortcuts and whether the app quits. Only Dango's app installs a [`WorkbenchHost`] and only
//! Dango's own crates call it; Tapa's app never sees it. A workspace is one folder window there (E202), so its
//! [`WorkspaceId`] carries the window's number.

use std::path::Path;
use std::sync::OnceLock;

use objc2::rc::Retained;
use objc2_app_kit::{NSView, NSWindow};
use splat_i18n::t;

use crate::workspace_host::{AsWorkspace, TabId, TabKind, WindowId, Workspace, WorkspaceId};

/// What the panel beside the activity bar shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    /// The folder windows that share one place on screen (E202).
    Workspaces,
    Files,
    Search,
    Agents,
    Git,
    Ci,
    Debug,
    Tests,
    Containers,
    /// The Software Factory's orders of the folder (E175).
    Leitstand,
}

impl Panel {
    /// Every panel in the activity bar's order.
    pub const ALL: [Panel; 10] = [
        Panel::Workspaces,
        Panel::Files,
        Panel::Search,
        Panel::Agents,
        Panel::Leitstand,
        Panel::Git,
        Panel::Tests,
        Panel::Debug,
        Panel::Containers,
        Panel::Ci,
    ];

    /// The tag of the menu items and buttons that show it; windows save it, so it stays when the order changes.
    pub fn tag(self) -> isize {
        match self {
            Panel::Files => 1,
            Panel::Search => 2,
            Panel::Agents => 3,
            Panel::Git => 4,
            Panel::Ci => 5,
            Panel::Debug => 6,
            Panel::Tests => 7,
            Panel::Containers => 8,
            Panel::Leitstand => 9,
            Panel::Workspaces => 10,
        }
    }

    /// The panel whose [`Panel::tag`] is `tag`.
    pub fn from_tag(tag: isize) -> Option<Panel> {
        Panel::ALL.into_iter().find(|p| p.tag() == tag)
    }

    /// Its name in the user's language, as the activity bar and the panel's title row show it.
    pub fn title(self) -> &'static str {
        match self {
            Panel::Files => t("Dateien"),
            Panel::Search => t("Suche"),
            Panel::Agents => t("Agenten"),
            Panel::Git => t("Git"),
            Panel::Ci => t("CI"),
            Panel::Debug => t("Debuggen"),
            Panel::Tests => t("Tests"),
            Panel::Containers => t("Container"),
            Panel::Leitstand => t("Software Factory"),
            Panel::Workspaces => t("Arbeitsbereiche"),
        }
    }

    /// Its name in the settings, which no language translates.
    pub fn id(self) -> &'static str {
        match self {
            Panel::Files => "files",
            Panel::Search => "search",
            Panel::Agents => "agents",
            Panel::Git => "git",
            Panel::Ci => "ci",
            Panel::Debug => "debug",
            Panel::Tests => "tests",
            Panel::Containers => "containers",
            Panel::Leitstand => "leitstand",
            Panel::Workspaces => "workspaces",
        }
    }

    /// The SF Symbol of its button in the activity bar.
    pub fn symbol(self) -> &'static str {
        match self {
            Panel::Files => "doc.on.doc",
            Panel::Search => "magnifyingglass",
            Panel::Agents => "sparkles",
            Panel::Git => crate::util::GIT_SYMBOL,
            Panel::Ci => "checkmark.seal",
            Panel::Debug => "ladybug",
            Panel::Tests => "checklist",
            Panel::Containers => "shippingbox",
            Panel::Leitstand => crate::util::FACTORY_SYMBOL,
            Panel::Workspaces => "square.stack",
        }
    }
}

/// The panels beside a window's activity bar.
pub trait PanelsHost {
    /// Shows `panel` beside the activity bar.
    fn activate_panel(&self, workspace: WorkspaceId, panel: Panel);
    /// Puts the panels of the window's folder in place that still wait for its first frame, for a command that needs
    /// them now.
    fn parts_ready(&self, workspace: WorkspaceId);
    /// Makes `page` the content of `panel`.
    fn set_panel_page(&self, workspace: WorkspaceId, panel: Panel, page: &NSView);
    /// Shows `count` on `panel`'s symbol in the activity bar; none for 0.
    fn set_symbol_count(&self, workspace: WorkspaceId, panel: Panel, count: usize);
    /// Names `words` with the label and tooltip of `panel`'s symbol, such as waiting orders; `None` names only the
    /// panel (E69).
    fn set_symbol_status(&self, workspace: WorkspaceId, panel: Panel, words: Option<&str>);
    /// Puts `view` at the trailing end of `panel`'s title row.
    fn set_panel_accessory(&self, workspace: WorkspaceId, panel: Panel, view: &NSView);
}

/// The inspector at a window's trailing edge.
pub trait InspectorHost {
    /// Makes `view` the inspector's content.
    fn set_inspector_content(&self, workspace: WorkspaceId, view: &NSView);
    /// Shows or hides the inspector.
    fn show_inspector(&self, workspace: WorkspaceId, shown: bool);
}

/// What Dango's crates ask of a folder window beyond the shared seam, answered by Dango's app.
pub trait WorkbenchHost: PanelsHost + InspectorHost {
    /// The window that shows `root`.
    fn for_project(&self, root: &Path) -> Option<WorkspaceId>;
    /// The native windows of the window's tabs, in their order.
    fn tab_windows(&self, workspace: WorkspaceId) -> Vec<Retained<NSWindow>>;
    /// Adds `view` as a preview tab, which the next preview replaces unless the user keeps it; a plain tab when the
    /// user turned previews off.
    fn add_preview_tab(
        &self,
        workspace: WorkspaceId,
        kind: TabKind,
        key: Option<String>,
        title: &str,
        view: Retained<NSView>,
    ) -> Option<TabId>;
    /// Turns the preview tab `tab` into one that stays.
    fn keep_tab(&self, workspace: WorkspaceId, tab: TabId);
    /// The user's shortcuts as the menus were built with them.
    fn keymap(&self) -> ide_core::keymap::Keymap;
    /// Whether the app is quitting, when nothing should be written that the next start would read.
    fn is_quitting(&self) -> bool;
}

static HOST: OnceLock<&'static (dyn WorkbenchHost + Sync)> = OnceLock::new();

/// Makes `host` the app the folder windows belong to; once, before the first window opens.
pub fn install(host: &'static (dyn WorkbenchHost + Sync)) {
    let _ = HOST.set(host);
}

#[expect(
    clippy::expect_used,
    reason = "the app installs its host at startup, before any view of this crate exists"
)]
fn host() -> &'static (dyn WorkbenchHost + Sync) {
    *HOST
        .get()
        .expect("the app installs its workbench host before the first window")
}

/// The workspace of the folder window `window`, which carries the window's number.
pub const fn workspace_of(window: WindowId) -> WorkspaceId {
    WorkspaceId::new(window.get())
}

/// The folder window that is the workspace `workspace`.
pub const fn window_of(workspace: WorkspaceId) -> WindowId {
    WindowId::new(workspace.get())
}

/// The window that shows `root`.
pub fn for_project(root: &Path) -> Option<Workspace> {
    host().for_project(root).map(Workspace::new)
}

/// Whether the app is quitting.
pub fn is_quitting() -> bool {
    host().is_quitting()
}

/// The user's shortcuts as the menus were built with them.
pub fn keymap() -> ide_core::keymap::Keymap {
    host().keymap()
}

/// A folder window's tabs beyond the shared ones: preview tabs and the native windows of its tabs.
pub trait WorkbenchTabs: AsWorkspace {
    /// Adds `view` as a preview tab; its id, or `None` once the window closed.
    fn add_preview_tab(
        &self,
        kind: TabKind,
        key: Option<String>,
        title: &str,
        view: Retained<NSView>,
    ) -> Option<TabId> {
        host().add_preview_tab(self.as_workspace().id(), kind, key, title, view)
    }

    /// Turns the preview tab `tab` into one that stays.
    fn keep_tab(&self, tab: TabId) {
        host().keep_tab(self.as_workspace().id(), tab);
    }

    /// The native windows of the window's tabs, in their order.
    fn tab_windows(&self) -> Vec<Retained<NSWindow>> {
        host().tab_windows(self.as_workspace().id())
    }
}

impl WorkbenchTabs for Workspace {}

/// The panels beside a window's activity bar.
pub trait Panels: AsWorkspace {
    /// Shows `panel` beside the activity bar.
    fn activate_panel(&self, panel: Panel) {
        host().activate_panel(self.as_workspace().id(), panel);
    }

    /// Puts the panels of the window's folder in place that still wait for its first frame, for a command that needs
    /// them now.
    fn parts_ready(&self) {
        host().parts_ready(self.as_workspace().id());
    }

    /// Makes `page` the content of `panel`.
    fn set_panel_page(&self, panel: Panel, page: &NSView) {
        host().set_panel_page(self.as_workspace().id(), panel, page);
    }

    /// Shows `count` on `panel`'s symbol in the activity bar; none for 0.
    fn set_symbol_count(&self, panel: Panel, count: usize) {
        host().set_symbol_count(self.as_workspace().id(), panel, count);
    }

    /// Names `words` with the label and tooltip of `panel`'s symbol; `None` names only the panel (E69).
    fn set_symbol_status(&self, panel: Panel, words: Option<&str>) {
        host().set_symbol_status(self.as_workspace().id(), panel, words);
    }

    /// Puts `view` at the trailing end of `panel`'s title row.
    fn set_panel_accessory(&self, panel: Panel, view: &NSView) {
        host().set_panel_accessory(self.as_workspace().id(), panel, view);
    }
}

impl Panels for Workspace {}

/// The inspector at a window's trailing edge.
pub trait Inspector: AsWorkspace {
    /// Makes `view` the inspector's content.
    fn set_inspector_content(&self, view: &NSView) {
        host().set_inspector_content(self.as_workspace().id(), view);
    }

    /// Shows or hides the inspector.
    fn show_inspector(&self, shown: bool) {
        host().show_inspector(self.as_workspace().id(), shown);
    }
}

impl Inspector for Workspace {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_window_and_its_workspace_carry_one_number() {
        let window = WindowId::new(7);
        assert_eq!(workspace_of(window).get(), 7);
        assert_eq!(window_of(workspace_of(window)), window);
    }

    #[test]
    fn a_panel_is_found_by_its_tag() {
        for panel in Panel::ALL {
            assert_eq!(Panel::from_tag(panel.tag()), Some(panel));
        }
        assert_eq!(Panel::from_tag(0), None);
    }
}
