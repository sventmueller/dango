//! What the app keeps of its terminals (E97): the registry of views, which ide-ui-terminal reaches through its host, the
//! settings and themes they draw with, the command history, the key monitor of their shortcuts, the Dock icon's
//! progress bar, and for each view its tab, its dev server banner, what its shell reported last, which the
//! suggestions weigh (Tapa's E8), and the dot and the progress its program asked for.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use ide_suggest::{Context, Entry, History};
use ide_terminal::event::Progress;
use ide_terminal_config::Config;
use ide_terminal_config::theme::Themes;
use ide_ui_common::notify::Clicks;
use objc2::MainThreadMarker;
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;

use super::dev_server::DevServerBanner;
use super::dock::DockProgress;
use super::held::HeldCover;
use crate::leitstand::Back;
use crate::window::TabId;
use ide_window_model::terminals::allowance::Allowances;
use ide_window_model::terminals::asked::Asks;
use ide_window_model::terminals::marks::Marks;
use ide_window_model::terminals::progress::Ring;

/// The terminals of every window.
#[derive(Default)]
pub(crate) struct Terminals {
    views: Rc<ide_ui_terminal::State>,
    config: RefCell<Option<Rc<Config>>>,
    themes: OnceCell<Rc<Themes>>,
    history: RefCell<Kept>,
    shells: RefCell<HashMap<u64, Shell>>,
    /// The key monitor that runs the terminal's shortcuts.
    monitor: RefCell<Option<Retained<AnyObject>>>,
    /// Whether a menu put the shortcuts on the terminal's items since they were last all taken off.
    shortcuts: Cell<bool>,
    dock: OnceCell<Retained<DockProgress>>,
    /// What hears of clicks on the app's notifications, from launch on; none outside a bundle.
    clicks: OnceCell<Option<Retained<Clicks>>>,
    asks: Asks,
    #[cfg(feature = "selftest")]
    answers: super::selftest_probe::Answers,
    allowances: Allowances,
    /// What failed commands mark in the editor (E349).
    problems: Marks,
    #[cfg(feature = "selftest")]
    heard: RefCell<Vec<selftest_probe::Heard>>,
}

/// The history, read on a thread of its own once the first terminal opens.
#[derive(Default)]
enum Kept {
    #[default]
    Unread,
    /// Being read; the commands that ended meanwhile go in once it is.
    Reading(Vec<Entry>),
    Read(History),
}

/// What the app knows of one terminal view.
struct Shell {
    tab: TabId,
    /// Its tab does not open again after a restart, since it shows a command, not a shell of its own (G30).
    passing: bool,
    banner: Weak<DevServerBanner>,
    /// What covers it while its shell waits for the server's tab.
    cover: Weak<HeldCover>,
    folder: PathBuf,
    branch: Option<String>,
    /// The command that runs now, as the shell integration sent it.
    running: Option<String>,
    previous: Option<String>,
    previous_exit: Option<i32>,
    /// The progress its program reports.
    progress: Option<Progress>,
    /// Whether its tab shows the red dot for a bell or a notification the user has not seen yet.
    waits: bool,
}

impl Terminals {
    pub(crate) fn views(&self) -> &Rc<ide_ui_terminal::State> {
        &self.views
    }

    /// The terminal's settings in force.
    pub(crate) fn config(&self) -> Rc<Config> {
        if let Some(config) = self.config.borrow().as_ref() {
            return Rc::clone(config);
        }
        self.reload_config()
    }

    /// Makes the terminal's settings anew from the user's.
    pub(crate) fn reload_config(&self) -> Rc<Config> {
        let settings = ide_core::settings::Settings::load_user();
        ide_ui_terminal::set_option_as_meta(settings.get(&ide_terminal_config::keys::OPTION_AS_META));
        let config = Rc::new(super::config::of(&settings));
        *self.config.borrow_mut() = Some(Rc::clone(&config));
        config
    }

    pub(super) fn keep_monitor(&self, monitor: Option<Retained<AnyObject>>) {
        *self.monitor.borrow_mut() = monitor;
    }

    /// Notes whether the terminal's menu items may carry their shortcuts; whether they might before.
    pub(super) fn note_shortcuts(&self, shown: bool) -> bool {
        self.shortcuts.replace(shown)
    }

    /// The terminal's own light and dark themes, named after the app (`ide_terminal_config::theme::builtin_name`).
    pub(crate) fn themes(&self) -> Rc<Themes> {
        Rc::clone(self.themes.get_or_init(|| Rc::new(Themes::load(&[]))))
    }

    /// Keeps view `view`, which shows in tab `tab` with `banner` above it and `cover` over it and starts in `folder`.
    pub(super) fn add(
        &self,
        view: u64,
        tab: TabId,
        (banner, cover): (&DevServerBanner, &HeldCover),
        folder: PathBuf,
        back: Back,
    ) {
        read_branch(back, view, folder.clone());
        let mut shells = self.shells.borrow_mut();
        shells.retain(|id, _| ide_ui_terminal::find(*id).is_some());
        shells.insert(
            view,
            Shell {
                tab,
                passing: false,
                banner: Weak::from(banner),
                cover: Weak::from(cover),
                folder,
                branch: None,
                running: None,
                previous: None,
                previous_exit: None,
                progress: None,
                waits: false,
            },
        );
    }

    pub(super) fn set_passing(&self, view: u64) {
        if let Some(shell) = self.shells.borrow_mut().get_mut(&view) {
            shell.passing = true;
        }
    }

    pub(crate) fn tab_of(&self, view: u64) -> Option<TabId> {
        self.shells.borrow().get(&view).map(|shell| shell.tab)
    }

    /// The shell of tab `tab`: the command that runs now, the exit code of the one before and its folder.
    pub(crate) fn shell_of_tab(&self, tab: TabId) -> Option<(Option<String>, Option<i32>, PathBuf)> {
        self.shells
            .borrow()
            .values()
            .find(|shell| shell.tab == tab)
            .map(|shell| (shell.running.clone(), shell.previous_exit, shell.folder.clone()))
    }

    /// Keeps `progress` as what the program of `view` reports; whether that changed.
    pub(super) fn set_progress(&self, view: u64, progress: Option<Progress>) -> bool {
        let mut shells = self.shells.borrow_mut();
        let Some(shell) = shells.get_mut(&view) else {
            return false;
        };
        std::mem::replace(&mut shell.progress, progress) != progress
    }

    /// Keeps whether the tab of `view` shows the red dot; whether that changed.
    pub(super) fn set_waits(&self, view: u64, waits: bool) -> bool {
        let mut shells = self.shells.borrow_mut();
        let Some(shell) = shells.get_mut(&view) else {
            return false;
        };
        std::mem::replace(&mut shell.waits, waits) != waits
    }

    /// The views of the window `window` whose tabs show the red dot.
    pub(super) fn waiting_in(&self, window: u64) -> Vec<u64> {
        self.shells
            .borrow()
            .iter()
            .filter(|(id, shell)| {
                shell.waits && ide_ui_terminal::find(**id).is_some_and(|view| view.window_id().get() == window)
            })
            .map(|(id, _)| *id)
            .collect()
    }

    /// Forgets the views in tab `tab` of the window `window`, which closes; whether one of them reported progress.
    pub(super) fn forget_tab(&self, window: u64, tab: TabId) -> bool {
        let mut shells = self.shells.borrow_mut();
        let mut had_progress = false;
        shells.retain(|id, shell| {
            let closes =
                shell.tab == tab && ide_ui_terminal::find(*id).is_none_or(|view| view.window_id().get() == window);
            had_progress |= closes && shell.progress.is_some();
            !closes
        });
        had_progress
    }

    /// Shows on the Dock icon the progress of every terminal's program, or the icon alone when none reports any.
    pub(super) fn show_progress_on_dock(&self, mtm: MainThreadMarker) {
        let rings: Vec<Ring> = self
            .shells
            .borrow()
            .iter()
            .filter(|(id, _)| ide_ui_terminal::find(**id).is_some())
            .filter_map(|(_, shell)| shell.progress.map(Ring::of))
            .collect();
        DockProgress::show(&self.dock, mtm, Ring::combined(&rings));
    }

    /// Keeps what `make` makes to hear of clicks on notifications, unless one was made already.
    pub(super) fn keep_clicks(&self, make: impl FnOnce() -> Option<Retained<Clicks>>) {
        self.clicks.get_or_init(make);
    }

    /// What the programs were answered, for the self-test.
    #[cfg(feature = "selftest")]
    pub(super) fn answers(&self) -> &super::selftest_probe::Answers {
        &self.answers
    }

    /// What the programs asked of their notifications of OSC 99 that still show.
    pub(super) fn asks(&self) -> &Asks {
        &self.asks
    }

    /// How many notifications each terminal may still send to macOS.
    pub(super) fn allowances(&self) -> &Allowances {
        &self.allowances
    }

    /// What failed commands of the terminals mark in the editor.
    pub(crate) fn problems(&self) -> &Marks {
        &self.problems
    }

    pub(super) fn banner_of(&self, view: u64) -> Option<Retained<DevServerBanner>> {
        self.shells.borrow().get(&view)?.banner.load()
    }

    pub(super) fn cover_of(&self, view: u64) -> Option<Retained<HeldCover>> {
        self.shells.borrow().get(&view)?.cover.load()
    }

    /// The shell of `view` works in `folder` now.
    pub(super) fn moved(&self, view: u64, folder: PathBuf, back: Back) {
        if let Some(shell) = self.shells.borrow_mut().get_mut(&view) {
            if shell.folder != folder {
                shell.branch = None;
            }
            shell.folder = folder.clone();
            read_branch(back, view, folder);
        }
    }

    /// The shell of `view` prompts again, perhaps on another branch.
    pub(super) fn prompted(&self, view: u64, back: Back) {
        if let Some(shell) = self.shells.borrow().get(&view) {
            read_branch(back, view, shell.folder.clone());
        }
    }

    /// The branch of `folder` came for the shell of `view`, which takes it while it still works there.
    fn branch_read(&self, view: u64, folder: &Path, branch: Option<String>) {
        if let Some(shell) = self.shells.borrow_mut().get_mut(&view)
            && shell.folder == folder
        {
            shell.branch = branch;
        }
    }

    pub(super) fn started(&self, view: u64, line: Option<String>) {
        if let Some(shell) = self.shells.borrow_mut().get_mut(&view) {
            shell.running = line;
        }
    }

    /// The command of `view` ended with `code`: it goes into the history as the one before the next.
    pub(super) fn finished(&self, view: u64, code: Option<i32>) {
        let entry = {
            let mut shells = self.shells.borrow_mut();
            let Some(shell) = shells.get_mut(&view) else { return };
            let Some(line) = shell.running.take() else { return };
            let line = line.trim().to_string();
            let entry = Entry {
                line: line.clone(),
                folder: shell.folder.clone(),
                branch: shell.branch.clone(),
                previous: shell.previous.clone(),
                exit_code: code,
                started: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |since| since.as_secs()),
            };
            shell.previous = Some(line);
            shell.previous_exit = code;
            entry
        };
        match &mut *self.history.borrow_mut() {
            Kept::Read(history) => history.record(entry),
            Kept::Reading(waiting) => waiting.push(entry),
            Kept::Unread => {}
        }
    }

    /// Where the user types in view `view`, while the settings want suggestions.
    pub(crate) fn context(&self, view: u64) -> Option<Context> {
        if !self.config().input.suggestions {
            return None;
        }
        let shells = self.shells.borrow();
        let shell = shells.get(&view)?;
        Some(Context {
            folder: shell.folder.clone(),
            branch: shell.branch.clone(),
            previous: shell.previous.clone(),
            exit_code: shell.previous_exit,
        })
    }

    /// The command the history suggests after `prefix` in view `view`, or without one the command most likely next.
    pub(crate) fn suggest(&self, view: u64, prefix: &str) -> Option<String> {
        let context = self.context(view)?;
        match &*self.history.borrow() {
            Kept::Read(history) if prefix.is_empty() => history.next_command(&context),
            Kept::Read(history) => history.suggest(prefix, &context),
            Kept::Unread | Kept::Reading(_) => None,
        }
    }

    /// Reads the history on a thread of its own unless that began already; `back` brings it to the main thread.
    pub(super) fn read_history(&self, back: Back) {
        let mut kept = self.history.borrow_mut();
        if !matches!(*kept, Kept::Unread) {
            return;
        }
        *kept = Kept::Reading(Vec::new());
        drop(kept);
        let path = ide_core::paths::data_dir().join("terminal-history.sqlite");
        let started = crate::util::spawn("terminal-history", move || {
            let history = History::open(&path);
            crate::util::main_soon(move || {
                back.with(|cx| cx.terminals().history_read(history));
            });
        });
        if let Err(why) = started {
            crate::diag::report("reading the terminal history", why);
            self.history_read(History::in_memory());
        }
    }

    fn history_read(&self, mut history: History) {
        let waiting = match std::mem::take(&mut *self.history.borrow_mut()) {
            Kept::Reading(waiting) => waiting,
            Kept::Unread | Kept::Read(_) => Vec::new(),
        };
        for entry in waiting {
            history.record(entry);
        }
        *self.history.borrow_mut() = Kept::Read(history);
    }

    /// The view in tab `tab` of the window `window`, unless it shows a command that does not open again.
    pub(super) fn kept_in(&self, window: u64, tab: TabId) -> Option<Retained<ide_ui_terminal::TerminalView>> {
        self.in_tab(window, tab, |shell| !shell.passing).into_iter().next()
    }

    /// The views in tab `tab` of the window `window`.
    pub(super) fn shown_in(&self, window: u64, tab: TabId) -> Vec<Retained<ide_ui_terminal::TerminalView>> {
        self.in_tab(window, tab, |_| true)
    }

    fn in_tab(
        &self,
        window: u64,
        tab: TabId,
        wanted: impl Fn(&Shell) -> bool,
    ) -> Vec<Retained<ide_ui_terminal::TerminalView>> {
        let ids: Vec<u64> = self
            .shells
            .borrow()
            .iter()
            .filter(|(_, shell)| shell.tab == tab && wanted(shell))
            .map(|(id, _)| *id)
            .collect();
        ids.into_iter()
            .filter_map(ide_ui_terminal::find)
            .filter(|view| view.window_id().get() == window)
            .collect()
    }
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

#[cfg(test)]
mod tests;

/// Reads the branch of `folder` for the shell of `view` off the main thread, for what the suggestions weigh.
fn read_branch(back: Back, view: u64, folder: PathBuf) {
    let asked = folder.clone();
    ide_ui_terminal::git::branch_soon(&folder, move |branch| {
        back.with(|cx| cx.terminals().branch_read(view, &asked, branch));
    });
}
