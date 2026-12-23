//! What the terminal views need of the app (E3): the registry of open views, kept in the app's state, the settings,
//! the spawner for shells, the window a view belongs to, which it names by the window's id and asks to show what it
//! opened, and what a session reports, which the app shows in its tabs and sidebar.

use ide_ui_common::workspace_host::WindowId;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use ide_core::{Ending, Spawner};
use ide_terminal::Event;
use ide_terminal_config::Config;
use ide_terminal_config::theme::Themes;
use objc2::DefinedClass;
use objc2::rc::{Retained, Weak};
use objc2::runtime::Sel;

use super::view::TerminalView;
use ide_ui_common::util::main_soon;

/// Something the user opened from a terminal, which the app shows where it belongs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    /// A web address, for a browser tab.
    Url(String),
    /// A file at a line and column, both counted from 1.
    File { path: PathBuf, line: usize, column: usize },
    /// A new terminal in this folder.
    TerminalHere(PathBuf),
    /// The pane of the session view with this id closes, as the user asked in its context menu.
    ClosePane(u64),
}

/// What a session reported that the app shows outside the view: in its tab, the sidebar or the Dock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// The title the program set, or none for the default; at most every `TITLE_GAP`.
    Title(Option<String>),
    /// The shell's working directory on this Mac (OSC 7).
    Directory(PathBuf),
    /// The shell's working directory on another machine, at the other end of ssh (OSC 7).
    Elsewhere(PathBuf),
    /// The shell shows its prompt (OSC 133 A).
    Prompt,
    /// The user's input begins after the prompt (OSC 133 B).
    Input,
    /// A command started (OSC 133 C), with its text where the integration sent it.
    CommandStarted(Option<String>),
    /// The command ended with its exit code (OSC 133 D).
    CommandFinished(Option<i32>),
    /// The program rang the bell while the view was not in front.
    Bell,
    /// A program reported its progress (OSC 9;4), or `None` that it is done.
    Progress(Option<ide_terminal::event::Progress>),
    /// A program asked for a notification (OSC 9, OSC 777, OSC 99).
    Notification(ide_terminal::event::Notification),
    /// A program closed its notification with this identifier (OSC 99).
    NotificationClose(String),
    /// A program asked which of its notifications still show (OSC 99), the answer to carry this identifier.
    NotificationsAlive(String),
    /// The programs' status records changed (OSC 7501).
    ProgramStatus(Vec<ide_terminal::event::Record>),
    /// A development server the program started listens at this address, for the app's browser.
    DevServer(String),
    /// The program in the view ended.
    Exited(Ending),
    /// The view took the keyboard focus, as a click into its pane does.
    Focused,
    /// What the input field's switch shows changed (`TerminalView::field_look`).
    Field,
}

/// The registry of the open views, which the app keeps.
pub trait StateHost {
    /// The terminal views of the running app.
    fn state(&self) -> Rc<State>;
    /// The terminal views unless the app has none (yet), for code such as `Drop` that must not fail.
    fn try_state(&self) -> Option<Rc<State>>;
}

/// The terminals' settings.
pub trait SettingsHost {
    /// The settings in force.
    fn config(&self) -> Rc<Config>;
    /// The themes the settings can name.
    fn themes(&self) -> Rc<Themes>;
    /// Switches off the setting at `path` in the settings file, as a warning's "do not ask again" asks.
    fn switch_off(&self, path: &[&str]) {
        let _ = path;
    }
}

/// What a session runs with.
pub trait SessionsHost {
    /// Keeps the shells the views start.
    fn spawner(&self) -> Arc<dyn Spawner>;
    /// Starts the program `options` describes in the app's server so it outlives the app, or joins terminal `known`
    /// the server already holds (E290); `None` keeps the program in the view, as without a server.
    fn relay(&self, options: &ide_terminal::Options, env: &[(String, String)], known: Option<u64>) -> Option<Relay> {
        let _ = (options, env, known);
        None
    }
    /// [`SessionsHost::relay`] for the program of view `view`, which an app that keeps track of its views' places in the
    /// server tells apart.
    fn relay_view(
        &self,
        view: u64,
        options: &ide_terminal::Options,
        env: &[(String, String)],
        known: Option<u64>,
    ) -> Option<Relay> {
        let _ = view;
        self.relay(options, env, known)
    }
    /// The budget the images of all terminals share (E27, E202), usually `State::image_budget`; without one each
    /// terminal keeps to its own quota alone.
    fn image_budget(&self) -> Option<ide_terminal::graphics::ImageBudget> {
        None
    }
    /// Runs `job`, an update that may wait while the user gives input, in place of one of `key` that has not run yet
    /// (E331); at once where the app has no such queue.
    fn defer(&self, key: ide_ui_common::defer::Key, job: Box<dyn FnOnce()>) {
        let _ = key;
        job();
    }
}

/// What the app hears of a view and shows for it.
pub trait EventsHost {
    /// Shows what the user opened from a terminal in window `window`.
    fn opened(&self, window: WindowId, what: Opened);
    /// Tells the app what the session of view `view` reported.
    fn changed(&self, view: u64, change: Change);
    /// A command in view `view` finished, with the problems it printed if it failed, for marks in the editor (E349);
    /// an app without an editor ignores it.
    fn command_finished(&self, view: u64, finished: Finished) {
        let _ = (view, finished);
    }
}

/// What the input field completes from.
pub trait SuggestHost {
    /// The command the history suggests after `prefix` in view `view`'s folder, or without a prefix the command most
    /// likely to come next (E8).
    fn suggest(&self, view: u64, prefix: &str) -> Option<String>;
    /// Where the user types in view `view`, for the delayed stage's next command (F210); none while suggestions are
    /// off.
    fn context(&self, view: u64) -> Option<ide_suggest::Context> {
        let _ = view;
        None
    }
}

/// What the app adds to the context menu.
pub trait MenuHost {
    /// Entries the app adds below the terminal's own in the context menu of view `view`.
    fn context_items(&self, view: u64) -> Vec<ContextItem> {
        let _ = view;
        Vec::new()
    }
}

/// The programs that hold a port.
pub trait PortsHost {
    /// Finds the program that listens on `port` of this Mac and hands it to `answer` on the main thread, for the
    /// suggestion after a command found the port taken (E348); `None` where the app does not look.
    fn port_holder(&self, port: u16, answer: Box<dyn FnOnce(Option<PortHolder>)>) {
        let _ = port;
        answer(None);
    }
}

/// The app the terminal views live in, as far as they need it.
pub trait Host: StateHost + SettingsHost + SessionsHost + EventsHost + SuggestHost + MenuHost + PortsHost {}

impl<T: StateHost + SettingsHost + SessionsHost + EventsHost + SuggestHost + MenuHost + PortsHost> Host for T {}

/// A command that finished, as `Host::command_finished` hears of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finished {
    /// The program of the terminal it ran in, counted up with each start of one, as after a restart.
    pub session: u64,
    /// The id of its block, which grows with each command of the terminal's program.
    pub block: u64,
    pub command: String,
    /// The folder it ran in, on this Mac.
    pub folder: PathBuf,
    /// It ended with an exit code other than 0.
    pub failed: bool,
    /// The problems of a failed command, in files that exist.
    pub problems: Vec<FileProblem>,
}

/// A problem a command printed, in a file found on this Mac.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileProblem {
    /// The file as editor tabs know it: absolute, with links resolved.
    pub path: PathBuf,
    pub problem: ide_terminal::problems::Problem,
}

/// The program that listens on a port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortHolder {
    pub pid: u32,
    pub name: String,
}

/// A terminal whose program runs in the app's server.
pub struct Relay {
    /// The server's id of the terminal.
    pub terminal: u64,
    /// What the view runs to join it.
    pub program: ide_terminal::Program,
    /// What is known there of the program in front.
    pub front: ide_terminal::Relayed,
}

/// An entry of a terminal's context menu that the app adds.
#[derive(Clone, Debug)]
pub struct ContextItem {
    /// What the entry says.
    pub title: String,
    /// The action it sends through the responder chain; the entry's tag is the id of the view it was opened on.
    pub action: Sel,
}

ide_ui_common::host_slot! {
    /// Makes `host` the app the terminal views belong to; once, before the first terminal opens.
    pub fn install(Host);
    fn host() expects "the app installs its host before the first terminal opens";
}

pub(crate) fn settings_host() -> &'static dyn SettingsHost {
    host()
}

pub(crate) fn sessions_host() -> &'static dyn SessionsHost {
    host()
}

pub(crate) fn events_host() -> &'static dyn EventsHost {
    host()
}

pub(crate) fn suggest_host() -> &'static dyn SuggestHost {
    host()
}

pub(crate) fn menu_host() -> &'static dyn MenuHost {
    host()
}

pub(crate) fn ports_host() -> &'static dyn PortsHost {
    host()
}

/// The terminal views of every window by id.
#[derive(Default)]
pub struct State {
    views: RefCell<HashMap<u64, Weak<TerminalView>>>,
    /// The command palette while it shows.
    pub(crate) palette: RefCell<Option<crate::palette::Palette>>,
    pub(crate) hidden: RefCell<crate::metal::Hidden>,
    images: ide_terminal::graphics::ImageBudget,
}

impl State {
    /// The one limit on the pixels of every terminal's images, which a host hands out as `Host::image_budget`.
    pub fn image_budget(&self) -> &ide_terminal::graphics::ImageBudget {
        &self.images
    }

    /// What the terminals hold, for the app's account of its memory (E315): each history, read off the main thread,
    /// copy mode's copy of it while that is on, and the images and transmissions under way of all terminals together.
    /// A hidden terminal's surface and atlas need no relief under pressure, since it parks them within
    /// `metal::warm::KEEP_WARM` anyway.
    pub fn held(&self) -> Vec<ide_core::memory::held::Part> {
        use ide_core::memory::held::{Kind, Part};
        let views: Vec<Retained<TerminalView>> = self.views.borrow().values().filter_map(Weak::load).collect();
        let mut parts: Vec<Part> = views
            .iter()
            .filter_map(|view| view.with_session(ide_terminal::Session::history_bytes))
            .map(|bytes| Part::later(Kind::TerminalHistory, move || bytes() as u64))
            .collect();
        parts.extend(
            views
                .iter()
                .map(|view| Part::own(Kind::TerminalHistory, view.ivars().copy.held())),
        );
        parts.push(Part::own(Kind::Images, self.images.used()));
        parts.push(Part::own(Kind::Transfers, self.images.loading()));
        parts
    }
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Whether ⌥ sends Meta for every key in all terminals, or only where it types no character; from the settings.
static OPTION_AS_META: AtomicBool = AtomicBool::new(false);

/// Makes ⌥ Meta for every key in all terminals, or only where it types no character.
pub fn set_option_as_meta(on: bool) {
    OPTION_AS_META.store(on, Ordering::Relaxed);
}

pub(super) fn option_as_meta() -> bool {
    OPTION_AS_META.load(Ordering::Relaxed)
}

/// The app's terminal views and what belongs to them.
pub(crate) fn state() -> Rc<State> {
    host().state()
}

pub(super) fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

pub(super) fn register(view: &TerminalView) {
    state().views.borrow_mut().insert(view.id(), Weak::from(view));
}

pub(super) fn forget(id: u64) {
    if let Some(state) = HOST.get().and_then(|host| host.try_state()) {
        state.views.borrow_mut().remove(&id);
    }
}

/// The terminal view `id`, while it is open.
pub fn find(id: u64) -> Option<Retained<TerminalView>> {
    state().views.borrow().get(&id).and_then(Weak::load)
}

/// The terminals open now, in every window.
pub fn all_views() -> Vec<Retained<TerminalView>> {
    state().views.borrow().values().filter_map(Weak::load).collect()
}

/// Hands the session's events, which arrive on its reader thread, to the view on the main thread; the new screen of a
/// view without the keyboard focus may wait while the user gives input elsewhere (E331).
pub(super) fn listener(id: u64) -> impl Fn(Event) + Send + Sync + 'static {
    move |event| {
        main_soon(move || {
            let Some(view) = find(id) else { return };
            if event == Event::Redraw && !view.ivars().presence.focused() {
                let view = Weak::from(&*view);
                let redraw = move || {
                    if let Some(view) = view.load() {
                        view.ivars().process.handle(&view, Event::Redraw);
                    }
                };
                return host().defer(ide_ui_common::defer::Key::Terminal(id), Box::new(redraw));
            }
            view.ivars().process.handle(&view, event);
        });
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
