//! The project symbol search of each folder: the servers it holds and what it found.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use ide_lsp::symbol_search::Planned;
use ide_lsp::{Language, ProjectSymbol, Server, Ticket};

use super::servers::Follower;

/// A symbol a search found, with the server that knows more about it.
#[derive(Clone)]
pub struct FoundSymbol {
    pub symbol: ProjectSymbol,
    pub path: PathBuf,
    /// Whether it belongs to other people's code, such as a standard library or an installed package.
    pub dependency: bool,
    pub(crate) server: Server,
}

/// What a search has found so far.
pub struct SymbolAnswer {
    pub symbols: Vec<FoundSymbol>,
    /// Whether a server still starts or indexes, so that finding nothing may change.
    pub indexing: bool,
    /// Whether the folder is not trusted, so no server runs for it.
    pub untrusted: bool,
}

pub(crate) enum Plan {
    Surveying,
    Ready(Vec<Planned>),
}

/// The servers the search of one folder holds, and the query it waits on.
pub(crate) struct Lease {
    pub(crate) plan: Plan,
    /// Hears of the servers the search starts.
    pub(crate) follower: Follower,
    pub(crate) queue: VecDeque<(Language, PathBuf)>,
    /// Slots that were new when the search made them and have not finished starting.
    pub(crate) starting: Vec<u64>,
    pub(crate) slots: Vec<u64>,
    pub(crate) last: Instant,
    pub(crate) generation: u64,
    pub(crate) tickets: Vec<Ticket>,
    pub(crate) waiting: usize,
    pub(crate) found: Vec<FoundSymbol>,
    pub(crate) query: String,
    /// The language of the file the user works on, whose symbols come first among equal matches.
    pub(crate) prefer: Option<Language>,
    pub(crate) answer: Option<Rc<dyn Fn(SymbolAnswer)>>,
    /// Files the search opened on a server, by slot, which it closes when it ends.
    pub(crate) seeded: Vec<Opened>,
    /// Slots whose files are being read to open them.
    pub(crate) seeding: Vec<u64>,
}

/// The language servers lent to the project symbol search, by folder.
#[derive(Default)]
pub(crate) struct Leases {
    pub(crate) leases: RefCell<HashMap<PathBuf, Lease>>,
}

/// Files a search opened on the server of slot `slot`.
pub(crate) struct Opened {
    pub(crate) slot: u64,
    pub(crate) server: Server,
    pub(crate) paths: Vec<PathBuf>,
}
