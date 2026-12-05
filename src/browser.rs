//! The browser tab of a window (E17) as the app reaches it: `ide_ui_browser` by the window's id, and the app as that
//! crate's `Host`.

use std::rc::Rc;

use ide_core::keymap::Keymap;
use ide_core::search_engine::SearchEngine;
use ide_core::settings::{Settings, keys};
use ide_ui_browser::{FilesRead, Host, Keys, Limits, State};
use objc2::MainThreadOnly;

use crate::window::{TabId, WindowController};
#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;

/// A browser tab as the layout keeps it: the page it showed.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct KeptPage {
    /// The page.
    pub(crate) url: String,
}

impl ide_core::layout::Kind for KeptPage {
    const NAME: &'static str = "browser";
}

/// Opens a browser tab at `url`, or empty. A URL whose tab is open selects that tab instead; a tab of a local server
/// reloads, since a dev server that called it has new content. A tab the window restores loads once it first shows.
pub(crate) fn open_tab(controller: &WindowController, url: Option<&str>) {
    match url {
        Some(url) if controller.restoring_editor_tabs() => {
            let _ = ide_ui_browser::open_restored_tab(controller.mtm(), controller.handle().id(), url);
        }
        _ => {
            let _ = ide_ui_browser::open_tab(controller.mtm(), controller.handle().id(), url);
        }
    }
}

/// Reloads the open tabs of `controller`'s window that show a page of `origin`, such as `http://localhost:5173`,
/// for a dev server that does not reload by itself after a file was saved (I7).
#[expect(
    dead_code,
    reason = "the editor calls it after saving, once it knows the project's dev servers"
)]
pub(crate) fn reload_matching(controller: &WindowController, origin: &str) {
    ide_ui_browser::reload_matching(controller.context().browser(), controller.handle().id(), origin);
}

/// The address the browser tab `tab` of `controller`'s window shows, for opening it again.
pub(crate) fn url_of_tab(controller: &WindowController, tab: TabId) -> Option<String> {
    ide_ui_browser::url_of_tab(controller.handle().id(), tab)
}

/// Runs a browser command of the menu bar on the browser tab in front, wherever the focus is.
pub(crate) fn perform(controller: &WindowController, action: objc2::runtime::Sel) {
    ide_ui_browser::perform(controller.handle().id(), action);
}

/// Whether the browser command `action` of the menu bar applies to the tab in front.
pub(crate) fn validate(controller: &WindowController, action: objc2::runtime::Sel) -> bool {
    ide_ui_browser::validate(controller.context().browser(), controller.handle().id(), action)
}

impl Host for crate::host::AppHost {
    fn state(&self) -> Rc<State> {
        self.context().browser().clone()
    }

    fn search_engine(&self) -> SearchEngine {
        Settings::load_user().get(&keys::SEARCH_ENGINE)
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

    fn is_selftest(&self) -> bool {
        cfg!(feature = "selftest") && std::env::var_os("IDE_SELFTEST").is_some()
    }
}
