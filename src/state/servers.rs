//! What the app keeps of the servers it is a client of: the connection to this Mac's own, the tabs and workspaces the
//! servers keep, and what waits for their answers.

use ide_ui_common::reading::Reading;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use ide_core::explain::Explained;
use ide_remote::Target;
use ide_server::{Client, Question};
use ide_server_sessions::Reconnects;
use ide_server_sessions::tabs::plan::Closing;
use ide_server_sessions::tabs::{Bindings, ListReads, Local};
use ide_servers::failure::Failure;
use ide_wire::{DeviceInfo, Event, NetworkState, Reply, Status};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::NSObjectProtocol;

/// What waits for the first look for the server, run with the app context `C`.
pub(crate) type Settled<C> = Box<dyn FnOnce(&C)>;

/// What takes the answer of a server, run with the app context `C`.
pub(crate) type Answered<C> = Box<dyn FnOnce(&Rc<C>, Result<Reply, Failure>)>;

/// What takes an event on the connection's own thread and says whether it did.
pub(crate) type AtOnce = Box<dyn Fn(Option<&Event>) -> bool + Send + Sync>;

/// The parts of the app that live on this Mac's server, as they hear of the connection to it; `C` is the app context.
pub(crate) trait HearsServer<C> {
    /// What takes the events of the connection that opens, before the main thread hears of them.
    fn at_once(&self, cx: &C) -> AtOnce;

    /// Takes `event`, if one of the parts lives by it, and says whether one did.
    fn heard(&self, cx: &C, event: Option<&Event>) -> bool;

    /// What carries out the questions of the server's add-on `addon`, none for one this build does not know.
    fn taker(&self, addon: &str) -> Option<fn(&C, Question)>;

    fn connected(&self, cx: &C);

    fn disconnected(&self, cx: &C);
}

/// The connection and what the server said last.
pub(crate) struct Link<C: 'static> {
    pub(crate) hears: OnceCell<&'static dyn HearsServer<C>>,
    pub(crate) client: RefCell<Option<Arc<Client>>>,
    pub(crate) status: RefCell<Option<Status>>,
    pub(crate) fronts: Arc<ide_servers::terminals::Fronts>,
    /// The first look for the server at launch is over, connected or not.
    pub(crate) settled: Cell<bool>,
    /// What waits for that, such as the terminals the window restores.
    pub(crate) waiting: RefCell<Vec<Settled<C>>>,
    /// A self-test's server goes on when its app quits.
    pub(crate) keep: Cell<bool>,
    /// The network listener and the paired devices, as the server reported them last.
    pub(crate) network: RefCell<Option<Network>>,
    /// The user was asked to restart a server of an older build, and the app waits for it if they chose so.
    pub(crate) restart_due: Cell<bool>,
    /// Why the last look found no server to talk to, when more went wrong than none running.
    pub(crate) failure: RefCell<Option<Explained>>,
    /// A server of 1.0.48 still runs, with the status kept here, and nothing in it is reached until it restarted.
    pub(crate) older: Cell<bool>,
    /// The server that runs speaks no protocol of this app, so one of the two has to be updated.
    pub(crate) mismatch: Cell<bool>,
    /// Counts the connections, so the end of one the app already gave up on leaves the next alone.
    pub(crate) generation: Cell<u64>,
    /// A look for the server is under way.
    pub(crate) looking: Cell<bool>,
    pub(crate) reconnects: Reconnects,
}

impl<C: 'static> Default for Link<C> {
    fn default() -> Link<C> {
        Link {
            hears: OnceCell::new(),
            client: RefCell::default(),
            status: RefCell::default(),
            fronts: Arc::default(),
            settled: Cell::default(),
            waiting: RefCell::default(),
            keep: Cell::default(),
            network: RefCell::default(),
            restart_due: Cell::default(),
            failure: RefCell::default(),
            older: Cell::default(),
            mismatch: Cell::default(),
            generation: Cell::default(),
            looking: Cell::default(),
            reconnects: Reconnects::default(),
        }
    }
}

/// The listener and the devices as the server reported them last.
#[derive(Debug, Clone)]
pub(crate) struct Network {
    pub(crate) state: NetworkState,
    pub(crate) devices: Vec<DeviceInfo>,
}

/// What the Mac keeps of the server's tabs while it runs.
#[derive(Default)]
pub(crate) struct ServerTabs {
    pub(crate) bindings: Bindings,
    /// Opens and starts of tabs whose answers are on the way; a list read meanwhile may lack them.
    pub(crate) busy: Cell<usize>,
    /// A read is due once the busy starts are over.
    pub(crate) due: Cell<bool>,
    /// The read of the lists that runs, by the connection it asks.
    pub(crate) reading: RefCell<Reading<u64>>,
    /// Counts the reads of the remote workspaces' lists.
    pub(crate) turns: Cell<u64>,
    /// The workspaces whose window opens behind the others now (R161).
    pub(crate) opening: RefCell<HashSet<String>>,
    /// Each remote workspace on its machine's server, by the stand-ins folder.
    pub(crate) there: RefCell<HashMap<PathBuf, There>>,
    /// The terminal views whose tab's open or start is on the way.
    pub(crate) starting: RefCell<HashSet<u64>>,
    /// The server's terminal each view joins as it starts, as its tab answered.
    pub(crate) prepared: RefCell<HashMap<u64, u64>>,
    /// The terminal views that wait for their folder to be trusted (E441).
    pub(crate) locked: RefCell<HashSet<u64>>,
    /// The terminal views whose open got no answer, which start again under the same key as the lists are read (F4).
    pub(crate) unanswered: RefCell<HashSet<u64>>,
    /// The restored terminal views whose terminal the server lost, as it does when it restarts with the Mac: they start
    /// once its list, which may keep their tab, was followed.
    pub(crate) lost: RefCell<HashSet<u64>>,
    /// The key under which each terminal view without a tab opens its terminal, until the server told what came of it.
    pub(crate) apart: RefCell<HashMap<u64, String>>,
    /// Whether the closes kept on disk were read (C11).
    pub(crate) closes_loaded: Cell<bool>,
    /// A read of the close journal or its retry is on the way.
    pub(crate) closes_reading: Cell<bool>,
    /// The closes on their way to a server.
    pub(crate) closes_sending: RefCell<HashSet<Closing>>,
}

impl ServerTabs {
    /// The server's terminal view `view` starts in, taken once: the one its tab answered with.
    pub(crate) fn take_prepared(&self, view: u64) -> Option<u64> {
        self.prepared.borrow_mut().remove(&view)
    }

    /// The title of the server's tab that terminal view `view` shows, which its tab carries until the shell names it.
    pub(crate) fn title_of(&self, view: u64) -> Option<String> {
        let kept = self.bindings.kept();
        let id = kept.tab_of(&Local::Terminal(view))?;
        kept.titles.get(&id).cloned()
    }
}

/// A remote workspace on its machine's server.
pub(crate) struct There {
    /// Its id there.
    pub(crate) workspace: String,
    /// The machine, for a window opened behind the others.
    pub(crate) target: Target,
    /// Its copy on this Mac.
    pub(crate) base: PathBuf,
    pub(crate) reads: RefCell<ListReads>,
}

/// The list of this Mac's server, whose folders the disk resolves off the main thread.
pub(crate) type Lists = ide_servers::listed::Lists<Disk>;

/// Resolves the links of folders on a lane of its own.
#[derive(Default)]
pub(crate) struct Disk(pub(crate) ide_ui_common::disk::RealPaths);

impl ide_servers::listed::Resolve for Disk {
    fn resolve(&self, folder: &Path) -> PathBuf {
        self.0.resolve(folder)
    }
}

/// The answers the app waits for, by id.
pub(crate) struct Asks<C> {
    pub(crate) waiting: RefCell<HashMap<u64, Answered<C>>>,
    pub(crate) next: Cell<u64>,
}

impl<C> Default for Asks<C> {
    fn default() -> Asks<C> {
        Asks {
            waiting: RefCell::default(),
            next: Cell::default(),
        }
    }
}

/// The sheet that picks a new workspace's folder on an added server, while it shows.
#[derive(Default)]
pub(crate) struct Browsing(pub(crate) RefCell<Option<Retained<ide_ui_workspaces::browse::FolderBrowser>>>);

/// The observer of the Mac's wake, after which every connection is asked at once.
#[derive(Default)]
pub(crate) struct Wake(pub(crate) RefCell<Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>>);

impl Drop for Wake {
    fn drop(&mut self) {
        if let Some(observer) = self.0.borrow_mut().take() {
            let center = NSWorkspace::sharedWorkspace().notificationCenter();
            // SAFETY: The token came from this center's block-based `addObserverForName` and is removed only here.
            unsafe { center.removeObserver(observer.as_ref()) };
        }
    }
}
