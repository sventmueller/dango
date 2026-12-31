//! What the app keeps of the servers it is a client of: the connection to this Mac's own, the tabs and workspaces the
//! servers keep, and what waits for their answers.

use ide_ui_common::reading::Reading;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use ide_automations::Moment;
use ide_central::model::Page;
use ide_central::model::draft::Editing;
use ide_central::model::talk::Conversation;
use ide_central::wire::{CentralOverview, QuietHours};
use ide_remote::Target;
use ide_remote::restart::Restart;
use ide_server::Question;
use ide_server_sessions::Reconnects;
use ide_server_sessions::tabs::plan::Closing;
use ide_server_sessions::tabs::{Bindings, ListReads, Local};
use ide_servers::failure::Failure;
use ide_ui_settings::model::whereabouts::{Away, Told, Whereabouts};
use ide_wire::{Event, Reply};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::NSObjectProtocol;

use super::reach::Reach;
use super::terminal_starts::TerminalStarts;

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

    /// The connection to the added server `key` was made or ended, or the server was removed.
    fn added_changed(&self, cx: &C, key: &str);

    /// Takes the news of an add-on of the added server `key`.
    fn added_heard(&self, cx: &C, key: &str, event: &Event);
}

pub(crate) enum FirstLook<C> {
    /// It is not over yet; what waits for that, such as the terminals the window restores.
    Runs(Vec<Settled<C>>),
    /// It is over, connected or not.
    Over,
}

/// The connection and what the server said last.
pub(crate) struct Link<C: 'static> {
    pub(crate) hears: OnceCell<&'static dyn HearsServer<C>>,
    pub(crate) reach: RefCell<Reach>,
    pub(crate) fronts: Arc<ide_servers::terminals::Fronts>,
    pub(crate) first_look: RefCell<FirstLook<C>>,
    /// A self-test's server goes on when its app quits.
    pub(crate) keep: Cell<bool>,
    /// The restart of a server of an older build.
    pub(crate) restart: RefCell<Restart>,
    /// Counts the connections, so the end of one the app already gave up on leaves the next alone.
    pub(crate) generation: Cell<u64>,
    pub(crate) looking: Cell<bool>,
    /// The user ended the server, which stays so until they start it or do something that needs it.
    pub(crate) ended: Cell<bool>,
    pub(crate) reconnects: Reconnects,
}

impl<C: 'static> Default for Link<C> {
    fn default() -> Link<C> {
        Link {
            hears: OnceCell::new(),
            reach: RefCell::default(),
            fronts: Arc::default(),
            first_look: RefCell::new(FirstLook::Runs(Vec::new())),
            keep: Cell::default(),
            restart: RefCell::default(),
            generation: Cell::default(),
            looking: Cell::default(),
            ended: Cell::default(),
            reconnects: Reconnects::default(),
        }
    }
}

/// What of the server's central workspace the app read last.
#[derive(Default)]
pub(crate) struct CentralShown {
    /// None while the server has no such workspace; what a server that is away said last.
    pub(crate) overview: RefCell<Option<CentralOverview>>,
    pub(crate) overview_read: OneRead,
    /// None until a tab showed it.
    pub(crate) talk: RefCell<Option<Rc<Conversation>>>,
    pub(crate) talk_read: OneRead,
    /// A tab shows the conversation, so the app reads every change of it.
    pub(crate) follows: Cell<bool>,
    /// The server is there again, and may count the revisions of the conversation from elsewhere.
    pub(crate) talk_anew: Cell<bool>,
    /// Whether that server is away.
    pub(crate) away: Cell<bool>,
    /// Where the views were last told it is, and why they show nothing.
    pub(crate) shown: RefCell<(Whereabouts, Option<Away>)>,
    /// What the user changed in drafts that the server does not have, by the draft's id.
    pub(crate) edits: RefCell<HashMap<String, Editing>>,
    /// When the user wants no notices.
    pub(crate) quiet: Cell<Option<QuietHours>>,
    pub(crate) quiet_read: OneRead,
    /// Which server has it, by what each told last.
    pub(crate) stands: RefCell<Whereabouts>,
    pub(crate) told: RefCell<HashMap<Option<String>, Told>>,
    /// The last look at each server, whose answer alone counts.
    pub(crate) looks: RefCell<HashMap<Option<String>, u64>>,
    pub(crate) look: Cell<u64>,
    /// The server whose content is kept here.
    pub(crate) last: RefCell<Option<Option<String>>>,
    /// What that server has is to be read from the beginning.
    pub(crate) unread: Cell<bool>,
    /// Another server has it now, and nothing of that was read yet.
    pub(crate) switches: Cell<bool>,
    /// It said to be off though the user has it on, so it is looked at once more.
    pub(crate) doubts: Cell<bool>,
    /// The servers connected anew to be offered it, and whether they do not offer it even so.
    pub(crate) renewed: RefCell<HashMap<String, bool>>,
    /// Another look at every server is on the way.
    pub(crate) asks_again: Cell<bool>,
    /// Answers in the server's place in a self-test.
    #[cfg(feature = "selftest")]
    pub(crate) stands_in: RefCell<Option<crate::central::selftest_probe::StandIn>>,
    #[cfg(feature = "selftest")]
    pub(crate) servers_stand_in: RefCell<Option<crate::central::selftest_probe::Servers>>,
}

/// Lets one read of something run at a time, with one more after it where that changed meanwhile.
#[derive(Default)]
pub(crate) struct OneRead {
    runs: Cell<bool>,
    due: Cell<bool>,
}

impl OneRead {
    /// Whether a read may begin now; otherwise [`OneRead::ends`] says that another is due.
    pub(crate) fn begins(&self) -> bool {
        let may = !self.runs.replace(true);
        self.due.set(!may);
        may
    }

    /// The read that ran is through; whether another is due.
    pub(crate) fn ends(&self) -> bool {
        self.runs.set(false);
        self.due.take()
    }

    /// Gives up the read that runs, whose answer may never come.
    pub(crate) fn give_up(&self) {
        self.runs.set(false);
        self.due.set(false);
    }
}

impl CentralShown {
    /// Whether a server has a central workspace that the user did not switch off.
    pub(crate) fn is_there(&self) -> bool {
        self.waits().is_some()
    }

    /// How many entries wait for the user, none while the server that knows is away.
    pub(crate) fn waiting(&self) -> usize {
        self.waits().unwrap_or_default()
    }

    fn waits(&self) -> Option<usize> {
        let is_added = match &*self.stands.borrow() {
            Whereabouts::Nowhere => return None,
            Whereabouts::Unknown => false,
            Whereabouts::At { key, .. } => key.is_some(),
            _ => return Some(0),
        };
        let away = self.away.get();
        match &*self.overview.borrow() {
            Some(overview) => (overview.on).then_some(if away { 0 } else { overview.waiting.len() }),
            None => (self.switches.get() || is_added && away).then_some(0),
        }
    }

    /// Whether the user wants no notices now; what waits shows in the app all the same.
    pub(crate) fn keeps_quiet(&self) -> bool {
        let Some(hours) = self.quiet.get() else { return false };
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.ok().and_then(|now| ide_core::clock::local_tm(now.as_secs()));
        let part = |of: i32| u16::try_from(of).ok();
        let now = now.and_then(|tm| Some(Moment::of(part(tm.tm_hour)?, part(tm.tm_min)?)));
        now.is_some_and(|now| hours.holds(now))
    }

    /// What the central workspace shows.
    pub(crate) fn page(&self) -> Page {
        let overview = self.overview.borrow();
        Page::of(
            overview.as_ref().filter(|_| !self.away.get()),
            ide_session::agents::agent_name,
        )
    }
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
    /// The workspaces whose window opens behind the others now.
    pub(crate) opening: RefCell<HashSet<String>>,
    /// Each remote workspace on its machine's server, by the stand-ins folder.
    pub(crate) there: RefCell<HashMap<PathBuf, There>>,
    pub(crate) starts: TerminalStarts,
    /// The key under which each terminal view without a tab opens its terminal, until the server told what came of it.
    pub(crate) apart: RefCell<HashMap<u64, String>>,
    /// Whether the closes kept on disk were read.
    pub(crate) closes_loaded: Cell<bool>,
    /// A read of the close journal or its retry is on the way.
    pub(crate) closes_reading: Cell<bool>,
    pub(crate) closes_sending: RefCell<HashSet<Closing>>,
}

impl ServerTabs {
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

#[cfg(test)]
mod tests {
    use ide_central::wire::{EntryPlace, WaitingEntry, WaitsFor};

    use super::*;

    #[test]
    fn the_central_workspace_counts_what_waits_and_goes_with_its_switch() {
        let shown = CentralShown::default();
        assert!(!shown.is_there());
        let overview = CentralOverview {
            on: true,
            waiting: vec![WaitingEntry {
                id: "tab:1".into(),
                why: WaitsFor::Question,
                title: "Fix the build".into(),
                detail: String::new(),
                agent: None,
                since: None,
                place: EntryPlace::default(),
            }],
            ..CentralOverview::default()
        };
        shown.stands.replace(Whereabouts::Unknown);
        shown.overview.replace(Some(overview));
        assert_eq!((shown.is_there(), shown.waiting()), (true, 1));
        shown.away.set(true);
        assert_eq!((shown.is_there(), shown.waiting()), (true, 0));
        shown.overview.replace(Some(CentralOverview::default()));
        assert!(!shown.is_there());
    }

    #[test]
    fn a_change_during_a_read_is_read_once_after_it() {
        let read = OneRead::default();
        assert!(read.begins());
        assert!(!read.begins() && !read.begins());
        assert!(read.ends());
        assert!(read.begins());
        assert!(!read.ends());
    }
}
