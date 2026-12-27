//! What the app keeps of its browser tabs, whose views reach it as they keep it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::{Retained, Weak};
use objc2_foundation::NSURL;
use objc2_web_kit::WKWebView;

use super::BrowserView;
use crate::agent::Agents;
use crate::{downloads, trust};

/// The browser tabs of every workspace and those of agents, the downloads that run and the certificates of development
/// servers.
pub struct State {
    pub(crate) tabs: BrowserTabs,
    pub(super) downloads: downloads::Downloading,
    pub(crate) certificates: Rc<trust::Certificates>,
    pub(crate) agents: Rc<Agents>,
    #[cfg(feature = "selftest")]
    pub(crate) dialogs: Rc<crate::dialogs::Dialogs>,
}

impl Default for State {
    fn default() -> State {
        let certificates = Rc::<trust::Certificates>::default();
        State {
            tabs: BrowserTabs::default(),
            downloads: downloads::Downloading::default(),
            agents: Rc::new(Agents::new(Rc::clone(&certificates))),
            certificates,
            #[cfg(feature = "selftest")]
            dialogs: Rc::default(),
        }
    }
}

impl State {
    /// The tabs of agents, which the calls in [`crate::agent`] take.
    pub fn agents(&self) -> &Rc<Agents> {
        &self.agents
    }
}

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

fn tab_of(tabs: &BrowserTabs, web: &WKWebView) -> Option<Retained<BrowserView>> {
    tabs.tabs
        .borrow()
        .iter()
        .filter_map(Weak::load)
        .find(|view| view.shows_web(web))
}
