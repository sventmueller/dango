//! What an app lets its browser tabs do: their shortcuts, and the limits of file pages and downloads.

use ide_browser::SearchEngine;

/// The shortcuts of a browser tab, each such as `cmd+r`; `None` for a command without one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keys {
    pub focus_address: Option<String>,
    pub reload: Option<String>,
    pub back: Option<String>,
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

/// What the parts of a tab ask of the app about how they behave.
pub(crate) trait Rules {
    /// The engine that gets words typed into the address field.
    fn search_engine(&self) -> SearchEngine;
    /// The shortcuts a tab answers while it shows.
    fn keys(&self) -> Keys;
    /// What file pages and downloads may do.
    fn limits(&self) -> Limits;
    /// The space before the back button.
    fn leading_inset(&self) -> f64;
}
