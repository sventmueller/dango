//! What the app keeps of its terminals (E97): the registry of views, which ide-ui-terminal reaches through its host, the
//! settings and themes they draw with, the command history, the key monitor of their shortcuts, the Dock icon's
//! progress bar, and for each view its tab, its dev server banner, what its shell reported last, which the
//! suggestions weigh (Tapa's E8), and the dot and the progress its program asked for.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use ide_suggest::{Entry, History};
use ide_terminal::event::Progress;
use ide_terminal_config::Config;
use ide_terminal_config::theme::Themes;
use ide_ui_common::notify::Clicks;
use ide_ui_common::workspace_host::TabId;
use ide_window_model::terminals::allowance::Allowances;
use ide_window_model::terminals::asked::Asks;
use ide_window_model::terminals::marks::Marks;
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;

use crate::terminal_views::{DevServerBanner, DockProgress, HeldCover};

/// The terminals of every window.
#[derive(Default)]
pub(crate) struct Terminals {
    pub(crate) views: Rc<ide_ui_terminal::State>,
    pub(crate) config: RefCell<Option<Rc<Config>>>,
    pub(crate) themes: OnceCell<Rc<Themes>>,
    pub(crate) history: RefCell<Kept>,
    pub(crate) shells: RefCell<HashMap<u64, Shell>>,
    /// The key monitor that runs the terminal's shortcuts.
    pub(crate) monitor: RefCell<Option<Retained<AnyObject>>>,
    /// Whether a menu put the shortcuts on the terminal's items since they were last all taken off.
    pub(crate) shortcuts: Cell<bool>,
    pub(crate) dock: OnceCell<Retained<DockProgress>>,
    /// What hears of clicks on the app's notifications, from launch on; none outside a bundle.
    pub(crate) clicks: OnceCell<Option<Retained<Clicks>>>,
    pub(crate) asks: Asks,
    #[cfg(feature = "selftest")]
    pub(crate) answers: super::heard::Answers,
    pub(crate) allowances: Allowances,
    /// What failed commands mark in the editor (E349).
    pub(crate) problems: Marks,
    #[cfg(feature = "selftest")]
    pub(crate) heard: RefCell<Vec<super::heard::Heard>>,
}

/// The history, read on a thread of its own once the first terminal opens.
#[derive(Default)]
pub(crate) enum Kept {
    #[default]
    Unread,
    /// Being read; the commands that ended meanwhile go in once it is.
    Reading(Vec<Entry>),
    Read(History),
}

/// What the app knows of one terminal view.
pub(crate) struct Shell {
    pub(crate) tab: TabId,
    /// Its tab does not open again after a restart, since it shows a command, not a shell of its own (G30).
    pub(crate) passing: bool,
    pub(crate) banner: Weak<DevServerBanner>,
    /// What covers it while its shell waits for the server's tab.
    pub(crate) cover: Weak<HeldCover>,
    pub(crate) folder: PathBuf,
    pub(crate) branch: Option<String>,
    /// The command that runs now, as the shell integration sent it.
    pub(crate) running: Option<String>,
    pub(crate) previous: Option<String>,
    pub(crate) previous_exit: Option<i32>,
    /// The progress its program reports.
    pub(crate) progress: Option<Progress>,
    /// Whether its tab shows the red dot for a bell or a notification the user has not seen yet.
    pub(crate) waits: bool,
}
