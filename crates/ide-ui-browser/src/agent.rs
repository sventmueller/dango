//! The browser of a coding agent (E583): one tab for each agent in each workspace it calls for, that the agent opens,
//! reads, clicks, types into, scrolls and looks at, while the user watches or takes over. Its cookies and storage live
//! in memory with the tab and are shared with nobody (R217), and no page of a site shows before the app allowed the
//! site. Everything here runs on the main thread, and each `done` is called exactly once, also when the tab closes or
//! its page never answers.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::{Retained, Weak};

use crate::trust::Certificates;
use ide_ui_common::workspace_host::{Tabs, Workspace, WorkspaceId};

mod building;
mod calls;
mod console;
mod delegates;
mod fault;
mod page;
mod picture;
mod shield;
mod site;
mod view;
mod wait;

pub use fault::Fault;
pub use page::Direction;
pub use picture::Picture;

use calls::{Reply, Work};
use page::Script;
use view::AgentView;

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
}

/// The page a tab shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub title: String,
    pub url: String,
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

    fn of(&self, who: &Who) -> Option<Retained<AgentView>> {
        self.open().into_iter().find(|view| view.who() == who)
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

/// Opens `url`, a full `http` or `https` address or `about:blank`, in the one tab of the caller, which is made beside the
/// tabs of its workspace where there is none. `done` gets the page once it loaded, at most 30 seconds later, not counting
/// the time the user is asked.
pub fn open(
    agents: &Rc<Agents>,
    mtm: MainThreadMarker,
    caller: &Caller,
    url: &str,
    done: impl FnOnce(Result<Page, Fault>) + 'static,
) {
    let Some(address) = site::address(url) else {
        return done(Err(Fault::Address(page::cut(url, 200))));
    };
    let there = agents.of(&caller.who);
    let Some(view) = there.or_else(|| AgentView::open(agents, mtm, caller)) else {
        return done(Err(Fault::NoWorkspace));
    };
    view.start(
        caller,
        Work::Load(address.to_string()),
        Box::new(move |reply| done(reply.and_then(Reply::page))),
    );
}

/// Takes the call `errand` of `who` back, if it still runs: it is answered with [`Fault::Cancelled`], and a page it has
/// load stops.
pub fn cancel(agents: &Agents, who: &Who, errand: &str) {
    if let Some(view) = agents.of(who) {
        view.call_off(errand);
    }
}

/// Reads the caller's page as text: headings, links and its elements as lines such as
/// `[e12] button "Save"`, whose ids hold until the page is read again or changes to another.
pub fn read(agents: &Rc<Agents>, caller: &Caller, done: impl FnOnce(Result<String, Fault>) + 'static) {
    start(agents, caller, Work::Read, move |reply| {
        done(reply.and_then(Reply::text))
    });
}

/// Clicks `element`, such as `e12`; `done` gets the page the tab shows once it settled.
pub fn click(agents: &Rc<Agents>, caller: &Caller, element: &str, done: impl FnOnce(Result<Page, Fault>) + 'static) {
    let work = Work::Act(Script::click(element));
    start(agents, caller, work, move |reply| done(reply.and_then(Reply::page)));
}

/// Replaces what the field `element` holds with `text`, or picks the option named `text` of a list, and with `submit`
/// presses Return in it; `done` gets the page the tab shows once it settled.
pub fn type_text(
    agents: &Rc<Agents>,
    caller: &Caller,
    element: &str,
    text: &str,
    submit: bool,
    done: impl FnOnce(Result<Page, Fault>) + 'static,
) {
    let work = Work::Act(Script::type_text(element, text, submit));
    start(agents, caller, work, move |reply| done(reply.and_then(Reply::page)));
}

/// Scrolls the page by most of a screen; `done` gets which part of it shows then.
pub fn scroll(
    agents: &Rc<Agents>,
    caller: &Caller,
    direction: Direction,
    done: impl FnOnce(Result<String, Fault>) + 'static,
) {
    start(agents, caller, Work::Scroll(direction), move |reply| {
        done(reply.and_then(Reply::text));
    });
}

/// Takes a picture of what the tab shows, whose longest side has at most 1568 pixels.
pub fn screenshot(agents: &Rc<Agents>, caller: &Caller, done: impl FnOnce(Result<Picture, Fault>) + 'static) {
    start(agents, caller, Work::Picture, move |reply| {
        done(reply.and_then(Reply::picture));
    });
}

/// The last 200 messages, uncaught errors and unhandled rejections of the page since it loaded, one below the other,
/// each cut to 2,000 characters.
pub fn console(agents: &Rc<Agents>, caller: &Caller, done: impl FnOnce(Result<String, Fault>) + 'static) {
    start(agents, caller, Work::Console, move |reply| {
        done(reply.and_then(Reply::text))
    });
}

fn start(agents: &Agents, caller: &Caller, work: Work, finish: impl FnOnce(Result<Reply, Fault>) + 'static) {
    match agents.of(&caller.who) {
        Some(view) => view.start(caller, work, Box::new(finish)),
        None => finish(Err(Fault::NoTab)),
    }
}
