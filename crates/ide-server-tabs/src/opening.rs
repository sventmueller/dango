//! How opening or starting a tab ends, for whoever asked for it.

use ide_core::explain::Explained;
use ide_wire::TabEntry;

/// A tab that was opened or started, with what runs in it.
#[derive(Debug, Clone)]
pub struct Opened {
    pub entry: TabEntry,
    /// The server's number of its agent session.
    pub session: Option<u64>,
    /// The server's id of its terminal.
    pub terminal: Option<u64>,
}

/// Why a tab was not opened or started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotOpened {
    Refused(Explained),
    /// The tab or its workspace is gone.
    Gone(Explained),
    /// Its folder is not trusted.
    Untrusted(Explained),
    NotStarted(Explained),
    /// Whether it started is unknown, as its answer did not come in time; the tab stays and a repeat starts it.
    Unclear(Explained),
}

impl NotOpened {
    pub fn reason(&self) -> &str {
        match self {
            NotOpened::Refused(why)
            | NotOpened::Gone(why)
            | NotOpened::Untrusted(why)
            | NotOpened::NotStarted(why)
            | NotOpened::Unclear(why) => &why.0,
        }
    }
}

impl From<Explained> for NotOpened {
    fn from(why: Explained) -> NotOpened {
        NotOpened::Refused(why)
    }
}
