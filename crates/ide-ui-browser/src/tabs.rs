//! The browser tabs of every window, by the id of the window each lives in: opening, finding and closing them.

use std::cell::{Cell, RefCell};

use ide_core::settings::{Settings, keys};
use objc2::rc::{Retained, Weak};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_web_kit::{WKWebView, WKWebViewConfiguration};
use splat_i18n::t;

use super::address::{self, Address};
use super::host::state;
use super::view::{BrowserView, Loader, TITLE_LIMIT, Wake};
use ide_ui_common::util::main_soon;
use ide_ui_common::workspace_host::{TabId, TabKind, Tabs, Workspace, WorkspaceId};
#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;

/// The browser tabs of every window.
#[derive(Default)]
pub(crate) struct BrowserTabs {
    /// The open browser tabs of all windows.
    tabs: RefCell<Vec<Weak<BrowserView>>>,
    /// Numbers the keys of tabs that show no particular address.
    serial: Cell<u64>,
}

/// Opens a browser tab at `url`, or empty, in `window`. A URL whose tab is open selects that tab instead; a tab of a
/// local server reloads, since a dev server that called it has new content.
pub fn open_tab(mtm: MainThreadMarker, window: WorkspaceId, url: Option<&str>) {
    let state = state();
    let tabs = &state.tabs;
    let engine = Settings::load_user().get(&keys::SEARCH_ENGINE);
    let Some(address) = url.and_then(|url| address::resolve(url, engine)) else {
        let view = BrowserView::new(mtm, window, None, unique_key(tabs));
        if attach(tabs, &view, t("Browser")) {
            view.start_empty();
        }
        return;
    };
    let key = address.key();
    let open = tabs_of(tabs, window)
        .into_iter()
        .find(|view| view.key() == key || view.current_url().is_some_and(|url| address::key_of(&url) == key));
    if let Some(view) = open {
        Workspace::new(window).select_tab(view.key());
        view.revisit(address);
        return;
    }
    let view = BrowserView::new(mtm, window, None, key);
    if attach(tabs, &view, t("Browser")) {
        view.go(address);
    }
}

/// Opens a browser tab at `url` in `window` that builds its page and loads it only once it first shows, as a tab the
/// window restores behind others.
pub fn open_restored_tab(mtm: MainThreadMarker, window: WorkspaceId, url: &str) {
    let engine = Settings::load_user().get(&keys::SEARCH_ENGINE);
    let Some(address) = address::resolve(url, engine) else {
        return open_tab(mtm, window, Some(url));
    };
    let title = address::title_before_load(&address, TITLE_LIMIT).unwrap_or_else(|| t("Browser").to_string());
    let view = BrowserView::waiting(mtm, window, address.key(), address.clone(), Wake::Go(address));
    attach(&state().tabs, &view, &title);
}

/// Opens a browser tab titled `title` in `window` that keeps `url` as its address until it first shows; `shown` then
/// gets what loads a page into it, for a page whose server starts only then.
pub fn open_restored_page(
    mtm: MainThreadMarker,
    window: WorkspaceId,
    title: &str,
    url: &str,
    shown: impl FnOnce(Loader) + 'static,
) {
    let state = state();
    let asked = Address::Url(url.to_string());
    let view = BrowserView::waiting(mtm, window, unique_key(&state.tabs), asked, Wake::Run(Box::new(shown)));
    attach(&state.tabs, &view, title);
}

/// Reloads the open tabs of `window` that show a page of `origin`, such as `http://localhost:5173`, for a dev server
/// that does not reload by itself after a file was saved (I7).
pub fn reload_matching(window: WorkspaceId, origin: &str) {
    let Some(origin) = address::origin(origin) else { return };
    let views = tabs_of(&state().tabs, window);
    for view in views {
        if view.current_url().and_then(|url| address::origin(&url)).as_deref() == Some(origin.as_str()) {
            view.reload_page();
        }
    }
}

/// The addresses the browser tabs of `window` show.
pub fn urls(window: WorkspaceId) -> Vec<String> {
    tabs_of(&state().tabs, window)
        .into_iter()
        .filter_map(|view| view.current_url())
        .collect()
}

/// The address the browser tab `tab` of `window` shows, for opening it again.
pub fn url_of_tab(window: WorkspaceId, tab: TabId) -> Option<String> {
    tabs_of(&state().tabs, window)
        .into_iter()
        .find(|view| view.tab() == Some(tab))
        .and_then(|view| view.current_url())
}

/// Opens `url` from a link of `opener`'s page in a new tab beside it.
pub(super) fn open_tab_beside(opener: &BrowserView, url: &str) {
    let state = state();
    let view = BrowserView::new(opener.mtm(), opener.window_id(), None, unique_key(&state.tabs));
    if attach(&state.tabs, &view, t("Browser")) {
        view.go(Address::Url(url.to_string()));
    }
}

/// A tab for a page that `opener`'s page opens with `window.open` or `target=_blank`; WebKit loads it into the web
/// view this returns, which keeps the page's link to its opener.
pub(super) fn open_popup(opener: &BrowserView, configuration: &WKWebViewConfiguration) -> Option<Retained<WKWebView>> {
    let state = state();
    let view = BrowserView::new(
        opener.mtm(),
        opener.window_id(),
        Some(configuration),
        unique_key(&state.tabs),
    );
    attach(&state.tabs, &view, t("Browser")).then(|| view.web_view())
}

/// Closes the tab of `view` once WebKit is done with the call that asked for it.
pub(super) fn close_later(view: &BrowserView) {
    let address = std::ptr::from_ref(view) as usize;
    main_soon(move || {
        let view = state()
            .tabs
            .tabs
            .borrow()
            .iter()
            .filter_map(Weak::load)
            .find(|view| std::ptr::from_ref::<BrowserView>(view) as usize == address);
        if let Some((view, tab)) = view.and_then(|view| view.tab().map(|tab| (view, tab))) {
            Workspace::new(view.window_id()).close_tab(tab);
        }
    });
}

/// Adds `view` as a tab titled `title` of its window to `tabs`; whether the window was still open.
fn attach(tabs: &BrowserTabs, view: &Retained<BrowserView>, title: &str) -> bool {
    let added = Workspace::new(view.window_id()).add_tab(
        TabKind::Browser,
        Some(view.key().to_string()),
        title,
        Retained::into_super(view.clone()),
    );
    let Some(id) = added else { return false };
    view.set_tab(id);
    tabs.tabs.borrow_mut().push(Weak::from_retained(view));
    true
}

/// The tab of `tabs` whose page is `web`.
pub(super) fn tab_of(tabs: &BrowserTabs, web: &WKWebView) -> Option<Retained<BrowserView>> {
    tabs.tabs
        .borrow()
        .iter()
        .filter_map(Weak::load)
        .find(|view| view.shows_web(web))
}

/// The browser tab of `tabs` in front in `window`.
fn front(tabs: &BrowserTabs, window: WorkspaceId) -> Option<Retained<BrowserView>> {
    let selected = Workspace::new(window).selected_tab()?;
    tabs_of(tabs, window)
        .into_iter()
        .find(|view| view.tab() == Some(selected))
}

/// Runs a browser command of the menu bar on the browser tab in front of `window`, wherever the focus is.
pub fn perform(window: WorkspaceId, action: objc2::runtime::Sel) {
    if let Some(view) = front(&state().tabs, window) {
        view.perform(action);
    }
}

/// Whether the browser command `action` of the menu bar applies to the tab in front of `window`.
pub fn validate(window: WorkspaceId, action: objc2::runtime::Sel) -> bool {
    front(&state().tabs, window).is_some_and(|view| view.validate(Some(action)))
}

/// The open browser tabs of `window` among `tabs`; forgets closed ones.
fn tabs_of(tabs: &BrowserTabs, window: WorkspaceId) -> Vec<Retained<BrowserView>> {
    let mut tabs = tabs.tabs.borrow_mut();
    tabs.retain(|tab| tab.load().is_some());
    tabs.iter()
        .filter_map(Weak::load)
        .filter(|view| view.window_id() == window)
        .collect()
}

/// A key for a tab of `tabs` that shows no particular address, which no address ever has.
fn unique_key(tabs: &BrowserTabs) -> String {
    tabs.serial.set(tabs.serial.get() + 1);
    format!("browser:{}", tabs.serial.get())
}
