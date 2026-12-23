//! What the app keeps of its browser tabs, whose views reach it as they keep it.

use std::cell::{Cell, RefCell};

use objc2::rc::{Retained, Weak};
use objc2_foundation::NSURL;
use objc2_web_kit::WKWebView;

use super::BrowserView;
use crate::{downloads, trust};

/// The browser tabs of every workspace, the downloads that run and the certificates of development servers.
#[derive(Default)]
pub struct State {
    pub(crate) tabs: BrowserTabs,
    pub(super) downloads: downloads::Downloading,
    pub(super) certificates: trust::Certificates,
    #[cfg(feature = "selftest")]
    pub(crate) dialogs: crate::dialogs::Dialogs,
}

/// The browser tabs of every workspace.
#[derive(Default)]
pub(crate) struct BrowserTabs {
    pub(crate) tabs: RefCell<Vec<Weak<BrowserView>>>,
    /// Numbers the keys of tabs that show no particular address.
    pub(crate) serial: Cell<u64>,
}

impl downloads::Tabs for State {
    fn downloaded(&self, page: &WKWebView, file: &NSURL) {
        if let Some(tab) = tab_of(&self.tabs, page) {
            tab.downloaded(file);
        }
    }
}

/// The tab of `tabs` whose page is `web`.
fn tab_of(tabs: &BrowserTabs, web: &WKWebView) -> Option<Retained<BrowserView>> {
    tabs.tabs
        .borrow()
        .iter()
        .filter_map(Weak::load)
        .find(|view| view.shows_web(web))
}
