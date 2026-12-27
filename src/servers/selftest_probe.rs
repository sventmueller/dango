//! What the self-test reads from and does with the added servers, kept out of their production code.

use super::*;

/// Server `key` connected through `client`, as if it had been reached over ssh.
pub(crate) fn connect_server_through(cx: &AppContext, key: &str, client: Arc<Client>) {
    reached(cx, key, Ok(client));
}

/// The keys of the added servers the app's state keeps.
pub(crate) fn kept_server_keys() -> Vec<String> {
    added::stored().iter().map(|kept| kept.target.account()).collect()
}

/// The sheet that picks a new workspace's folder on an added server, while it shows.
pub(crate) fn server_folder_browser(
    cx: &AppContext,
) -> Option<objc2::rc::Retained<ide_ui_workspaces::browse::FolderBrowser>> {
    cx.server_browsing().0.borrow().clone()
}

/// Shows the window with what server `key` keeps, as its heading's menu does.
pub(crate) fn show_kept(key: &str) {
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        ide_ui_settings::show_kept(crate::window::app().settings(), key, mtm);
    }
}
