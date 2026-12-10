//! The app as the browser sees it beside the workspaces its tabs belong to, which it reaches through
//! `ide_ui_common::workspace_host`: the state of every tab, download and accepted certificate, which the app holds, and
//! the settings and limits the tabs follow.

use std::rc::Rc;
use std::sync::OnceLock;

use ide_core::search_engine::SearchEngine;

/// What the browser asks of the app beside its workspaces.
pub trait Host {
    /// The browser's state in the running app.
    fn state(&self) -> Rc<State>;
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
    /// Whether a self-test drives the app, which asks nothing and keeps nothing; asked only with the feature `selftest`.
    fn is_selftest(&self) -> bool {
        false
    }
}

/// The shortcuts of a browser tab, each such as `cmd+r`; `None` for a command without one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keys {
    /// Focuses the address field.
    pub focus_address: Option<String>,
    /// Reloads the page.
    pub reload: Option<String>,
    /// Goes a page back.
    pub back: Option<String>,
    /// Goes a page forward.
    pub forward: Option<String>,
}

impl Default for Keys {
    fn default() -> Keys {
        let key = |text: &str| Some(text.to_string());
        Keys {
            focus_address: key("cmd+l"),
            reload: key("cmd+r"),
            back: key("cmd+["),
            forward: key("cmd+]"),
        }
    }
}

/// The files a file page may read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilesRead {
    /// Those in the folder it sits in.
    OwnFolder,
    /// Those of the whole workspace.
    Workspace,
}

/// What an app allows file pages and downloads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// The files a file page may read; one beyond them loads anew as a page of its own.
    pub files_read: FilesRead,
    /// Whether file pages run scripts only in a workspace the user trusts.
    pub scripts_need_trust: bool,
    /// Whether only web pages and HTML files open in another app, rather than every file.
    pub only_pages_open_outside: bool,
    /// Whether a tab has one save panel open at most and drops the downloads its page starts meanwhile.
    pub one_save_panel: bool,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            files_read: FilesRead::OwnFolder,
            scripts_need_trust: true,
            only_pages_open_outside: true,
            one_save_panel: true,
        }
    }
}

static HOST: OnceLock<&'static (dyn Host + Sync)> = OnceLock::new();

/// Makes `host` the app the browser tabs belong to; once, before the first tab opens.
pub fn install(host: &'static (dyn Host + Sync)) {
    let _ = HOST.set(host);
}

#[expect(
    clippy::expect_used,
    reason = "the app installs its host at startup, before any view of this crate exists"
)]
pub(super) fn host() -> &'static (dyn Host + Sync) {
    *HOST
        .get()
        .expect("the app installs its host before the first browser tab")
}

pub(super) fn state() -> Rc<State> {
    host().state()
}

/// The browser tabs of every workspace, the downloads that run and the certificates of development servers.
#[derive(Default)]
pub struct State {
    pub(super) tabs: super::tabs::BrowserTabs,
    pub(super) downloads: super::downloads::Downloading,
    pub(super) certificates: super::trust::Certificates,
    #[cfg(feature = "selftest")]
    pub(super) dialogs: super::dialogs::Dialogs,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An app that says nothing beyond what it must.
    struct Plain;

    impl Host for Plain {
        fn state(&self) -> Rc<State> {
            Rc::new(State::default())
        }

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
        assert_eq!(
            Rc::strong_count(&state()),
            1,
            "the state is the host's, which keeps no other hold on it"
        );
    }
}
