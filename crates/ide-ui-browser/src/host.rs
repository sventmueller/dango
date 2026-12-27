//! The app as the browser sees it beside the workspaces its tabs belong to, which it reaches through
//! `ide_ui_common::workspace_host`: the settings and limits the tabs follow.

use ide_browser::SearchEngine;
use ide_ui_common::workspace_host::{TabId, TabKind, Tabs, Workspace, WorkspaceId};
use objc2::rc::Retained;
use objc2_app_kit::NSView;

use crate::rules::{Keys, Limits};

/// What the browser asks of the app beside its workspaces.
pub trait Host {
    /// The engine that gets words typed into the address field.
    fn search_engine(&self) -> SearchEngine;
    /// The shortcuts a tab answers while it shows; Safari's by default.
    fn keys(&self) -> Keys {
        Keys::default()
    }
    /// What file pages and downloads may do; the strictest by default.
    fn limits(&self) -> Limits {
        Limits::default()
    }
    /// The space before the back button; none by default, so its symbol lines up with the tabs.
    fn leading_inset(&self) -> f64 {
        0.0
    }
    /// Adds `view` as the tab of an agent's browser beside the user's tabs, which keep the keyboard and stay in front;
    /// its id, or `None` once the workspace closed. By default the tab comes forward and the one before it returns.
    fn add_agent_tab(&self, workspace: WorkspaceId, key: &str, title: &str, view: Retained<NSView>) -> Option<TabId> {
        let workspace = Workspace::new(workspace);
        let front = workspace.selected_tab();
        let tab = workspace.add_tab(TabKind::Browser, Some(key.to_string()), title, view)?;
        if let Some(front) = front {
            workspace.select_tab_by_id(front);
        }
        Some(tab)
    }
    /// Whether a self-test drives the app, which asks nothing and keeps nothing; asked only with the feature `selftest`.
    fn is_selftest(&self) -> bool {
        false
    }
}

ide_ui_common::host_slot! {
    /// Makes `host` the app the browser tabs belong to; once, before the first tab opens.
    pub fn install(Host);
    pub(super) fn host() expects "the app installs its host before the first browser tab";
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::FilesRead;

    /// An app that says nothing beyond what it must.
    struct Plain;

    impl Host for Plain {
        fn search_engine(&self) -> SearchEngine {
            SearchEngine::Google
        }
    }

    static PLAIN: Plain = Plain;

    #[test]
    fn an_app_that_says_nothing_gets_safaris_keys_the_strictest_limits_and_no_inset() {
        install(&PLAIN);
        let host = host();
        assert_eq!(
            host.keys(),
            Keys {
                focus_address: Some("cmd+l".into()),
                reload: Some("cmd+r".into()),
                back: Some("cmd+[".into()),
                forward: Some("cmd+]".into()),
            }
        );
        assert_eq!(
            host.limits(),
            Limits {
                files_read: FilesRead::OwnFolder,
                scripts_need_trust: true,
                only_pages_open_outside: true,
                one_save_panel: true,
            }
        );
        assert_eq!(host.leading_inset(), 0.0);
        assert!(!host.is_selftest());
        assert_eq!(host.search_engine(), SearchEngine::Google);
    }
}
