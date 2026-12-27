//! The browser tab of a window (E17) as the app reaches it: `ide_ui_browser` by the window's id, and the app as that
//! crate's `Host`.

use ide_browser::SearchEngine;
use ide_core::settings::Settings;
use ide_keymap::Keymap;
use ide_ui_browser::{FilesRead, Host, Keys, Limits};
use ide_ui_common::workspace_host::{TabKind, WorkspaceId};
use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::NSView;

use crate::window::{TabId, WindowController};
#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;

/// A browser tab as the layout keeps it: the page it showed.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct KeptPage {
    pub(crate) url: String,
}

impl ide_layout::Kind for KeptPage {
    const NAME: &'static str = "browser";
}

/// Opens a browser tab at `url`, or empty. A URL whose tab is open selects that tab instead; a tab of a local server
/// reloads, since a dev server that called it has new content. A tab the window restores loads once it first shows.
pub(crate) fn open_tab(controller: &WindowController, url: Option<&str>) {
    let state = controller.context().browser();
    match url {
        Some(url) if controller.restoring().is_restoring() => {
            let _ = ide_ui_browser::open_restored_tab(state, controller.mtm(), controller.handle().id(), url);
        }
        _ => {
            let _ = ide_ui_browser::open_tab(state, controller.mtm(), controller.handle().id(), url);
        }
    }
}

/// Reloads the open tabs of `controller`'s window that show a page of `origin`, such as `http://localhost:5173`,
/// for a dev server that does not reload by itself after a file was saved.
#[expect(
    dead_code,
    reason = "the editor calls it after saving, once it knows the project's dev servers"
)]
pub(crate) fn reload_matching(controller: &WindowController, origin: &str) {
    ide_ui_browser::reload_matching(controller.context().browser(), controller.handle().id(), origin);
}

/// The address the browser tab `tab` of `controller`'s window shows, for opening it again.
pub(crate) fn url_of_tab(controller: &WindowController, tab: TabId) -> Option<String> {
    ide_ui_browser::url_of_tab(controller.context().browser(), controller.handle().id(), tab)
}

impl Host for crate::app_host::AppHost {
    fn search_engine(&self) -> SearchEngine {
        Settings::load_user().get(&ide_browser::SEARCH_ENGINE)
    }

    fn keys(&self) -> Keys {
        let (keymap, _) = Keymap::load(&Keymap::user_path());
        let key = |command| keymap.key(command).map(str::to_string);
        Keys {
            focus_address: key("browser.focusAddress"),
            reload: key("browser.reload"),
            back: key("browser.back"),
            forward: key("browser.forward"),
        }
    }

    fn limits(&self) -> Limits {
        Limits {
            files_read: FilesRead::Workspace,
            scripts_need_trust: false,
            only_pages_open_outside: false,
            one_save_panel: false,
        }
    }

    fn leading_inset(&self) -> f64 {
        8.0
    }

    fn add_agent_tab(&self, workspace: WorkspaceId, key: &str, title: &str, view: Retained<NSView>) -> Option<TabId> {
        let controller = self.window(workspace)?;
        let tabs = controller.tabs();
        Some(tabs.open_quietly(|| tabs.add(TabKind::Browser, Some(key.to_string()), title, view)))
    }

    fn is_selftest(&self) -> bool {
        cfg!(feature = "selftest") && std::env::var_os("IDE_SELFTEST").is_some()
    }
}
