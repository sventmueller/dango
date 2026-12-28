//! The browser of a coding agent (E583): tabs of its own in each workspace it calls for, that the agent opens, reads,
//! uses and looks at, while the user watches or takes over. Its cookies and storage live in memory with its tabs and are
//! shared with nobody (R217), its files lie in a temporary folder that goes with them, and no page of a site shows, nor
//! sends a download or gets a file, before the app allowed the site. Everything here runs on the main thread, and each `done` is called exactly once, also when the tab closes or
//! its page never answers.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use objc2::DefinedClass;
use objc2::rc::{Retained, Weak};

use crate::trust::Certificates;
use ide_ui_common::workspace_host::{Tabs, Workspace, WorkspaceId};

mod building;
mod calls;
mod console;
mod cookies;
mod delegates;
mod doing;
mod emulate;
mod fault;
mod files;
mod gate;
mod hooks;
mod json;
mod network;
mod page;
mod picture;
mod saving;
mod scripts;
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
mod shield;
mod site;
mod uses;
mod view;
mod wait;
mod way_out;
mod windows;

pub use calls::{Mocking, Sought, Step};
pub use cookies::Storage;
pub use emulate::Emulation;
pub use fault::Fault;
pub use network::Mock;
pub use picture::{Picture, Shot};
pub use scripts::{Click, Direction, Mouse};
pub use uses::*;
pub use view::Dialog;

use view::AgentView;

/// The most tabs an agent has at once.
const TABS: usize = 8;

/// Takes the answer whether a site is allowed; dropped without one, the site is refused.
pub type Decide = Box<dyn FnOnce(bool)>;

/// What of a page wants to show a site.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Page,
    /// A frame in it. Pages bring many the agent never asked for, so the user is not asked about them.
    Frame,
}

/// Asks whether the agent may use the site with this origin, `scheme://host[:port]` in lower case without a default
/// port, now or, for a page, once the user answered.
pub type Allow = Rc<dyn Fn(Part, String, Decide)>;

/// Whose a tab is. An agent's key means something only to the server that gave it, and what the agent may do depends on
/// the project it calls for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Who {
    /// What stands for the machine the agent works on, the same at every connection to it; `None` for this Mac.
    pub machine: Option<PathBuf>,
    pub workspace: WorkspaceId,
    /// The key its server knows the agent by.
    pub agent: String,
}

/// One call of an agent.
#[derive(Clone)]
pub struct Caller {
    pub who: Who,
    /// Names the call, for [`cancel`].
    pub errand: String,
    /// Asked before each page of a site shows, from this call on until the next.
    pub allow: Allow,
    /// The ports of `127.0.0.1` that lead to the machine the agent works on; its pages reach no other server of this
    /// Mac.
    pub ports: Vec<u16>,
}

/// The page a tab shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub title: String,
    pub url: String,
    /// What happened beside it during the call, such as a question it asked, a download or a tab it opened.
    pub notes: Vec<String>,
}

/// The tabs of agents, which their workspaces hold.
pub struct Agents {
    views: RefCell<Vec<Weak<AgentView>>>,
    /// Numbers the calls.
    calls: Cell<u64>,
    /// Those of the development servers the user accepted, which the user's own tabs share.
    certificates: Rc<Certificates>,
}

impl Agents {
    pub(crate) fn new(certificates: Rc<Certificates>) -> Agents {
        Agents {
            views: RefCell::default(),
            calls: Cell::new(0),
            certificates,
        }
    }

    /// The open tabs; forgets closed ones.
    fn open(&self) -> Vec<Retained<AgentView>> {
        let mut views = self.views.borrow_mut();
        views.retain(|view| view.load().is_some());
        views
            .iter()
            .filter_map(Weak::load)
            .filter(|view| view.is_open())
            .collect()
    }

    /// The tabs of `who`, by their numbers.
    fn all_of(&self, who: &Who) -> Vec<Retained<AgentView>> {
        let mut views = self.open();
        views.retain(|view| view.who() == who);
        views.sort_by_key(|view| view.number());
        views
    }

    /// The tab the calls of `who` use: the one it chose last of those still open.
    fn of(&self, who: &Who) -> Option<Retained<AgentView>> {
        self.all_of(who)
            .into_iter()
            .max_by_key(|view| view.ivars().chosen.get())
    }

    fn choose(&self, view: &AgentView) {
        view.ivars().chosen.set(self.next_call());
    }

    /// The open tab with the unchanging id `id`.
    fn with_id(&self, id: u64) -> Option<Retained<AgentView>> {
        self.open().into_iter().find(|view| view.id() == id)
    }

    /// The lowest number no tab of `who` has.
    fn free_number(&self, who: &Who) -> u64 {
        let taken: Vec<u64> = self.all_of(who).iter().map(|view| view.number()).collect();
        (1..).find(|number| !taken.contains(number)).unwrap_or(1)
    }

    /// The tab whose call has the number `call`, also one that closed meanwhile.
    fn calling(&self, call: u64) -> Option<Retained<AgentView>> {
        let views: Vec<_> = self.views.borrow().iter().filter_map(Weak::load).collect();
        views.into_iter().find(|view| view.call() == Some(call))
    }

    /// The tab in front of `workspace`, if it is an agent's.
    pub(crate) fn front(&self, workspace: WorkspaceId) -> Option<Retained<AgentView>> {
        let front = Workspace::new(workspace).selected_tab()?;
        self.open()
            .into_iter()
            .find(|view| view.workspace_id() == workspace && view.tab() == Some(front))
    }

    fn next_call(&self) -> u64 {
        self.calls.set(self.calls.get() + 1);
        self.calls.get()
    }
}
