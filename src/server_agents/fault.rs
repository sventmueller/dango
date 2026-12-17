//! The fault test of the server's sessions (E435, docs/phase-29.md and docs/phase-30.md stage 5): the Mac's agent tabs
//! as `ide_ui_agent` runs them, without their windows (`ide_ui_agent::headless`), on the app's mirrors, lanes, calls
//! and starts, and the Mac's following of the server's tab list as `server_tabs::plan` works it out, against the real
//! `ide_server` hub on its socket, over a network that loses replies, delivers calls late and closes, with kills of the
//! server over a copy of its state folder and restarts of the app over the tabs' outbox files.
//!
//! What runs on the main thread in the app runs here on the test's thread: a worker's answer comes back over the
//! [`Pump`] instead of `on_main`, and news of a session or of the tabs is what the connection heard. Where the app
//! takes its context (`Served`, `Routed`, `server_agents::read`, `rejoin`, `server_tabs::apply`), the harness does the
//! same few steps over the same parts (`registry`, `mac`).

mod mac;
mod net;
mod pump;
mod registry;
mod restart;
mod server;
mod stand_in;
mod tests;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use ide_core::testing::Scratch;
use ide_session::{Command, HandleCall, HandleReply, Reply, SessionId, SubscriberId};
use ide_thread::{Attachment, Entry, Lane, Thread, ThreadId, UserMessage};
use ide_ui_agent::headless::Headless;
use ide_ui_agent::{Link, Unreached};

use super::way::Way;
use super::{Agents, calls, mirror};
use crate::server_tabs::{Local, ServerTabs};
use net::{Net, News};
use pump::Pump;
use registry::Registry;
use server::Server;
use stand_in::StandIn;

/// How long the harness waits for an answer or news before the test fails.
const WAIT: Duration = Duration::from_secs(20);

/// A tab of the Mac's windows, in their order.
struct Win {
    local: Local,
    /// The server's workspace whose window shows it, empty where the server keeps no tabs of its folder.
    workspace: String,
    title: String,
    view: View,
}

enum View {
    Agent {
        tab: Rc<Headless>,
        folder: PathBuf,
        outbox: PathBuf,
    },
    Terminal {
        terminal: Option<u64>,
        started: bool,
    },
}

/// The Mac as one run of the app holds it.
struct Mac {
    agents: Rc<Agents>,
    tabs: Rc<ServerTabs>,
    registry: Rc<Registry>,
    windows: Vec<Win>,
    /// Whether a workspace's tabs changed since the Mac read them.
    tabs_due: bool,
}

struct World {
    dir: Scratch,
    server: Option<Server>,
    runs: usize,
    net: Arc<Net>,
    news: Receiver<News>,
    pump: Rc<Pump>,
    mac: Mac,
    agent: StandIn,
    /// How many gaps a read found and filled with the whole thread (E427).
    gaps: usize,
    /// How many agent tabs the Mac opened, which names their outbox files.
    opened: usize,
}

impl World {
    /// A server with one session of the stand-in, which a tab started and follows.
    fn new(name: &str) -> World {
        let mut world = World::bare(name);
        world.open_tab(None);
        world
    }

    /// A server and the Mac connected to it, without tabs.
    fn bare(name: &str) -> World {
        ide_core::paths::set_home(home());
        let dir = Scratch::new(name);
        let server = Server::start(dir.path(), 0, dir.path().join("state0"));
        let (net, news) = Net::new();
        net.connect(&server.endpoint);
        let agent = StandIn::new(dir.path());
        let pump = Rc::new(Pump::default());
        let mac = Mac::new(&net, &pump);
        World {
            dir,
            server: Some(server),
            runs: 1,
            net,
            news,
            pump,
            mac,
            agent,
            gaps: 0,
            opened: 0,
        }
    }

    fn server(&self) -> &Server {
        self.server.as_ref().expect("a server runs")
    }

    /// The first agent tab.
    fn tab(&self) -> Rc<Headless> {
        self.agent_tabs().into_iter().next().expect("an agent tab")
    }

    fn agent_tabs(&self) -> Vec<Rc<Headless>> {
        (self.mac.windows.iter())
            .filter_map(|win| match &win.view {
                View::Agent { tab, .. } => Some(Rc::clone(tab)),
                View::Terminal { .. } => None,
            })
            .collect()
    }

    /// Opens an agent tab in `folder`, the stand-in's own by default, and starts its session there.
    fn open_tab(&mut self, folder: Option<&Path>) -> Rc<Headless> {
        let folder = folder.map_or_else(|| self.agent.folder(), Path::to_path_buf);
        let thread = ThreadId::new();
        let tab = self.agent_tab(thread.clone(), &folder);
        tab.start();
        self.pump.drain();
        let workspace = (self.mac.registry.workspaces.borrow().get(&folder).cloned()).unwrap_or_default();
        let title = (self.mac.tabs.tab_of(&Local::Agent(thread.to_string())))
            .and_then(|id| self.mac.tabs.kept().titles.get(&id).cloned())
            .unwrap_or_else(|| "claude".into());
        self.push_agent(thread, &folder, workspace, title, &tab);
        tab.take_feed();
        tab
    }

    /// The headless tab of `thread` in `folder`, its outbox read back.
    fn agent_tab(&mut self, thread: ThreadId, folder: &Path) -> Rc<Headless> {
        let launch = self.agent.tab_launch(folder);
        let sessions: Rc<dyn ide_ui_agent::Sessions> = self.mac.registry.clone();
        Headless::open(
            thread.clone(),
            folder.to_path_buf(),
            sessions,
            launch,
            self.outbox_of(&thread),
        )
    }

    fn outbox_of(&self, thread: &ThreadId) -> PathBuf {
        self.dir.path().join(format!("outbox-{thread}.json"))
    }

    fn push_agent(&mut self, thread: ThreadId, folder: &Path, workspace: String, title: String, tab: &Rc<Headless>) {
        self.opened += 1;
        let outbox = self.outbox_of(&thread);
        self.mac.windows.push(Win {
            local: Local::Agent(thread.to_string()),
            workspace,
            title,
            view: View::Agent {
                tab: Rc::clone(tab),
                folder: folder.to_path_buf(),
                outbox,
            },
        });
    }

    /// The server's number of the session `tab` runs now.
    fn there(&self, tab: &Headless) -> Option<u64> {
        let session = tab.session()?;
        Some((self.mac.agents.moved.borrow().get(&session).copied()).unwrap_or(session.get()))
    }

    /// The user sends `text` in the first tab.
    fn send(&mut self, text: &str) {
        let tab = self.tab();
        self.send_in(&tab, text, Vec::new());
    }

    /// The user sends `text` with `attachments` in `tab`, and what the tab does comes back.
    fn send_in(&mut self, tab: &Headless, text: &str, attachments: Vec<Attachment>) {
        tab.dispatch(message(text, attachments));
        self.pump.drain();
    }

    /// Runs `work` on `session`'s lane, after the calls before it, and what it found.
    fn on_lane<R: Send + 'static>(
        &self,
        session: SessionId,
        work: impl FnOnce(&dyn Way, u64) -> Result<R, Unreached> + Send + 'static,
    ) -> Result<R, Unreached> {
        let slot = Rc::new(RefCell::new(None));
        let into = Rc::clone(&slot);
        self.mac
            .registry
            .run(session, work, move |found| *into.borrow_mut() = Some(found));
        self.pump.drain();
        slot.take().expect("the lane answered")
    }

    /// The agent tabs on `session`.
    fn tabs_on(&self, session: SessionId) -> Vec<Rc<Headless>> {
        let on = |tab: &Rc<Headless>| tab.session() == Some(session);
        self.agent_tabs().into_iter().filter(on).collect()
    }

    /// Reads what every session's feeds hold, as on the news of each (E430).
    fn read_all(&mut self) {
        for session in self.mac.agents.mirrors.sessions(|_| true) {
            self.read(session, Vec::new());
        }
    }

    /// Reads what `session`'s feeds hold, the whole thread for those in `whole` (E427), and hands it to its tabs, as
    /// `server_agents::read` does.
    fn read(&mut self, session: SessionId, whole: Vec<SubscriberId>) {
        let agents = Rc::clone(&self.mac.agents);
        if !agents
            .mirrors
            .with(session, mirror::Mirror::begin_read)
            .unwrap_or(false)
        {
            return;
        }
        let feeds = agents
            .mirrors
            .with(session, |mirror| mirror.feeds())
            .unwrap_or_default();
        let resynced = !whole.is_empty();
        let found = self.on_lane(session, move |way, id| Ok(calls::read(way, id, &feeds, &whole)));
        let next = agents
            .mirrors
            .with(session, |mirror| mirror.end_read(found.unwrap_or_default()));
        for tab in self.tabs_on(session) {
            tab.take_feed();
            if resynced || next.as_ref().is_some_and(|next| next.lost) {
                tab.resynced();
            }
        }
        self.pump.drain();
        match next {
            Some(next) if next.unknown => self.rejoin(session),
            Some(next) if !next.gaps.is_empty() => {
                self.gaps += 1;
                self.read(session, next.gaps);
            }
            Some(next) if next.again => self.read(session, Vec::new()),
            _ => {}
        }
    }

    /// Joins `session` again on the new connection with a whole snapshot, or shows it missing, as
    /// `server_agents::rejoin` does (E425, E426).
    fn rejoin(&mut self, session: SessionId) {
        let agents = Rc::clone(&self.mac.agents);
        let Some((resume, keys, left)) = agents.mirrors.with(session, |mirror| {
            mirror.link = Link::Reconnecting;
            let left: Vec<_> = mirror.feeds().into_iter().map(|(_, there)| there).collect();
            (mirror.resume(), mirror.keys(), left)
        }) else {
            return;
        };
        self.link_changed(session);
        let work = move |way: &dyn Way, id| {
            let older = !way.keeps_ids();
            calls::rejoin(way, id, resume.as_deref(), &keys, &left).map(|(id, rejoined)| (id, rejoined, older))
        };
        match self.on_lane(session, work) {
            Ok((there, rejoined, older)) => {
                agents.moved_to(session, there);
                agents.mirrors.with(session, |mirror| mirror.rejoined(rejoined, older));
            }
            Err(Unreached::Gone) => {
                agents.mirrors.with(session, mirror::Mirror::missing);
            }
            Err(Unreached::Mismatch) => {}
            Err(_) => {
                agents.mirrors.with(session, |mirror| mirror.link = Link::Lost);
            }
        }
        let tabs = self.tabs_on(session);
        self.link_changed(session);
        for tab in tabs {
            tab.take_feed();
        }
        self.pump.drain();
    }

    /// Shows the tabs on `session` how the app reaches it now.
    fn link_changed(&mut self, session: SessionId) {
        for tab in self.tabs_on(session) {
            tab.link_changed();
        }
        self.pump.drain();
    }

    /// The connection closes and the tabs show that the app connects again.
    fn cut(&mut self) {
        self.net.cut();
        for session in self.mac.agents.mirrors.sessions(|_| true) {
            (self.mac.agents.mirrors).with(session, |mirror| mirror.link = Link::Reconnecting);
            self.link_changed(session);
        }
    }

    /// The app finds its server again: every session is joined anew, the queues catch up, and the Mac follows the
    /// server's tabs, the closes it kept first.
    fn reconnect(&mut self) {
        let endpoint = self.server().endpoint.clone();
        self.net.connect(&endpoint);
        self.connected();
    }

    fn connected(&mut self) {
        for session in self.mac.agents.mirrors.sessions(|_| true) {
            self.rejoin(session);
        }
        self.follow();
    }

    /// The server is killed and starts again over a copy of its state folder as the kill left it, which `crash`
    /// may change into what a kill at another moment would have left; the Mac connects again.
    fn restart_server(&mut self, crash: impl FnOnce(&Path)) {
        self.cut();
        self.server_again(crash);
        self.reconnect();
    }

    /// The server is killed and starts again as [`World::restart_server`] has it, while the Mac stays cut off.
    fn server_again(&mut self, crash: impl FnOnce(&Path)) {
        let state = self.dir.path().join(format!("state{}", self.runs));
        if let Some(server) = self.server.take() {
            server.kill(&state);
        }
        crash(&state);
        self.server = Some(Server::start(self.dir.path(), self.runs, state));
        self.runs += 1;
    }

    /// Asks after the unclear prompts of every tab, as the heartbeat does (E424).
    fn heartbeat(&mut self) {
        for tab in self.agent_tabs() {
            tab.retry_unclear();
        }
        self.pump.drain();
    }

    /// Reads until `done` holds, waking on the news the connection hears.
    fn settle(&mut self, what: &str, done: impl Fn(&World) -> bool) {
        loop {
            self.pump.drain();
            self.read_all();
            if std::mem::take(&mut self.mac.tabs_due) {
                self.follow();
            }
            if done(self) {
                return;
            }
            match self.news.recv_timeout(WAIT) {
                Ok(News::Tabs) => self.mac.tabs_due = true,
                Ok(News::Fed(_)) => {}
                Err(_) => panic!("no news while waiting for {what}"),
            }
        }
    }

    /// Whether the thread `tab` shows is the server's, with the same model and mode.
    fn converged(&self, tab: &Headless) -> bool {
        let shown = tab.thread();
        let Some(there) = self.there(tab).and_then(|id| self.server().thread(id)) else {
            return false;
        };
        entries(&shown) == entries(&there) && shown.mode() == there.mode() && shown.model() == there.model()
    }

    /// Waits until every tab rests with nothing on its way and shows the server's thread.
    fn settle_all(&mut self) {
        self.settle("the tabs to rest on the server's threads", |world| {
            world.agent_tabs().iter().all(|tab| {
                !tab.is_live() || (!tab.running() && !tab.handed() && tab.sending().is_empty() && world.converged(tab))
            })
        });
    }

    /// Every prompt `texts` names reached the agent at most once, and none is lost unseen: it ran once and left the
    /// tab, waits in its queue or as unclear without having run twice, or went back to the user.
    fn verdict(&self, texts: &[&str]) {
        let tabs = self.agent_tabs();
        for text in texts {
            let ran = self.agent.prompted(text);
            assert!(ran <= 1, "{text} reached the agent {ran} times");
            let held = |of: &dyn Fn(&Headless) -> Vec<String>| tabs.iter().any(|tab| of(tab).iter().any(|t| t == text));
            let given = tabs
                .iter()
                .any(|tab| tab.shown().given_back.iter().any(|m| m.text == *text));
            if held(&|tab| tab.queued()) {
                assert_eq!(ran, 0, "{text} waits in the queue");
            } else if !held(&|tab| tab.unclear()) && !held(&|tab| tab.sending()) && !given {
                assert_eq!(ran, 1, "{text} left the tab as gone out");
            }
        }
    }

    /// A setting the user picked, under an id of its own, on the first tab's session.
    fn pick(&self, command: Command) -> Result<Reply, Unreached> {
        let tab = self.tab();
        let session = tab.session().expect("a session");
        let once = format!("pick-{}", ThreadId::new());
        self.on_lane(session, move |way, id| {
            let mut asked = Ok(Reply::Done);
            for _ in 0..calls::ASKS {
                match calls::command(way, id, &command, Some(&once)) {
                    Some(reply) => return reply,
                    None => asked = Err(Unreached::Unanswered),
                }
            }
            asked
        })
    }

    /// The first tab's handle of its session, on the session's lane (E424).
    fn handle(&self) -> super::handle::ServerHandle {
        let session = self.tab().session().expect("a session");
        self.mac
            .registry
            .server_handle(session)
            .expect("the session's handle")
            .1
    }

    /// Sends the handle's `call`, which changes the session, as the tab's handle does.
    fn handle_call(&self, call: HandleCall) -> Receiver<Option<HandleReply>> {
        let (tell, heard) = mpsc::channel();
        let done = Box::new(move |reply| {
            let _ = tell.send(reply);
        });
        ide_session::HandleLink::call_then(&self.handle(), call, done);
        heard
    }

    /// Waits until the calls on the first tab's lane so far ran.
    fn drain(&self) {
        let session = self.tab().session().expect("a session");
        let _ = self.on_lane(session, |way, id| way.plain(id, &Command::State, calls::READ));
    }
}

impl Drop for World {
    fn drop(&mut self) {
        self.agent.hold(false);
        if let Some(server) = self.server.take() {
            server.stop();
        }
    }
}

/// The home the harness's server keeps its trust in, the same for every test of the run.
fn home() -> PathBuf {
    let home = std::env::temp_dir().join(format!("dango-fault-home-{}", std::process::id()));
    std::fs::create_dir_all(&home).expect("the harness's home");
    home
}

/// A message the user typed.
fn message(text: &str, attachments: Vec<Attachment>) -> UserMessage {
    UserMessage {
        text: text.to_owned(),
        attachments,
        message_id: None,
    }
}

/// A picture to attach, of `bytes`.
fn image(bytes: &[u8]) -> Attachment {
    Attachment::Image {
        name: None,
        media_type: "image/png".into(),
        data: bytes.into(),
    }
}

fn entries(thread: &Thread) -> Vec<Entry> {
    thread
        .entries(&Lane::Main)
        .iter()
        .map(|entry| (**entry).clone())
        .collect()
}
