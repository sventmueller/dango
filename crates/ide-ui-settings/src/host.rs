//! The app as the settings window reaches it: the settings it declares itself, the windows and terminals that follow a
//! switch, the settings sync, the agents' environment, the CI panels, the Leitstand's defaults and, with the feature,
//! the dictation's choices (E99).

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use ide_core::settings::Key;
use ide_factory::models::Catalog;
use ide_factory::routing::Agent;
use ide_factory::workflow::UserDefaults;
use ide_keymap::Keymap;
use ide_peering::wire::{CentralPlace, CentralStep, ServerGrant};
use ide_terminal_config::Chord;
use objc2::rc::Retained;
use objc2_app_kit::{NSEvent, NSView};

use crate::model::kept::Answer;
use crate::model::links::{Introduction, Place};
use crate::model::server::ServerView;
use crate::model::sync::Status;
use crate::state::State;

/// The settings window's state in the running app.
pub trait StateHost {
    /// The settings window's state, for callers that only have an id or a worker thread's answer.
    fn state(&self) -> Rc<State>;
}

/// The parts of the app whose settings the pages show and change while they run.
pub trait PartsHost {
    /// The open editors with their edit prediction.
    fn editor(&self) -> ide_ui_editor::State;
    /// The language servers of the open folders and the tools they come from.
    fn language_servers(&self) -> ide_ui_lsp::LspState;
    /// The dictations and the keys of their providers.
    #[cfg(feature = "dictation")]
    fn dictation(&self) -> Rc<ide_ui_dictation::State>;
}

/// A page of the settings that another crate builds and reads anew whenever it comes into view.
pub trait OutsidePage {
    fn view(&self) -> Retained<NSView>;
    /// Turns the page to the added server `server`, none for this Mac's; a page of this Mac's server alone stays.
    fn show_server(&self, server: Option<&str>) {
        let _ = server;
    }
    /// Turns the page to the models of `server`, none for this Mac's, where it lists any.
    fn show_models(&self, server: Option<&str>) {
        self.show_server(server);
    }
}

/// The page of the services the servers connect.
pub trait ConnectorsHost {
    fn connectors(&self, mtm: objc2::MainThreadMarker) -> Box<dyn OutsidePage>;
}

/// The page of the workspace that looks into every project.
pub trait CentralHost {
    fn central(&self, mtm: objc2::MainThreadMarker) -> Box<dyn OutsidePage>;
}

/// The page of what the central workspace reads of this Mac.
pub trait MacSourcesHost {
    fn mac_sources(&self, mtm: objc2::MainThreadMarker) -> Box<dyn OutsidePage>;
}

/// The page of how agents use other apps of this Mac.
pub trait MacControlHost {
    fn mac_control(&self, mtm: objc2::MainThreadMarker) -> Box<dyn OutsidePage>;
}

/// How a program in the bundle that has rights of its own stands to macOS, which starts it when it is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setup {
    /// This build has none in its bundle.
    Missing,
    Off,
    /// The user does not let it run in the background.
    NeedsApproval,
    On,
}

/// What the General and Terminal tabs change beyond the settings file.
pub trait GeneralHost {
    /// The setting of the AI tabs' text size, which the app declares.
    fn chat_font_size(&self) -> &'static Key<f64>;
    /// The setting that lets the iPhone app see and steer this Mac, which the app declares; `None` in a build that may
    /// not use iCloud.
    fn iphone(&self) -> Option<&'static Key<bool>>;
    /// Every window's file tree shows ignored and hidden files, or stops showing them.
    fn show_ignored_files(&self, on: bool);
    /// The open terminals take the font size `size`.
    fn set_terminal_font_size(&self, size: f64);
}

/// The app's shortcut table, which the Shortcuts tab changes.
pub trait ShortcutsHost {
    /// The table in force.
    fn keymap(&self) -> Keymap;
    /// What the key press `event` is as a shortcut; `None` for a key no shortcut can have.
    fn chord_of(&self, event: &NSEvent) -> Option<Chord>;
    /// `chord` as the menus write it, such as `⇧⌘P`.
    fn glyphs(&self, chord: &Chord) -> String;
    /// Writes `changes` to the user's file, `Some("")` for no shortcut and `None` for the default, and has the menus
    /// take them up; why it failed.
    fn change_shortcuts(&self, changes: &[(&'static str, Option<String>)]) -> Result<(), ide_core::explain::Explained>;
}

/// The app's server, which the Server page shows and steers.
pub trait ServerHost {
    /// The server's state as it reported it last, while the app is connected to it.
    fn server(&self) -> Option<ServerView>;
    /// Why the app found no server it could talk to, when more went wrong than none running; `None` while connected.
    fn server_failure(&self) -> Option<ide_core::explain::Explained>;
    /// Whether no server answers and none is looked for, so the user may start one.
    fn can_start_server(&self) -> bool;
    /// Restarts the server, or starts it where [`ServerHost::can_start_server`] says so.
    fn restart_server(&self);
    /// Asks the server to quit; running work ends with it.
    fn quit_server(&self);
    /// Shows the folder of the logs, the server's among them.
    fn show_server_log(&self);
    /// Has `then` know on the main thread whether the server starts when the user logs in; macOS may take a moment to
    /// say.
    fn ask_server_starts_at_login(&self, mtm: objc2::MainThreadMarker, then: Box<dyn FnOnce(bool)>);
    /// Lets the server start when the user logs in, or no longer, which ends a running server; why it failed.
    fn set_server_starts_at_login(&self, on: bool) -> Result<(), ide_core::explain::Explained>;
    /// The server's network listener and its paired devices as the server reported them last, while connected.
    fn server_network(&self) -> Option<crate::model::server::NetworkView>;
    /// Asks the server for a new pairing code; the page hears of it with the next change.
    fn open_pairing(&self);
    /// Asks the server to forget the paired device `id`, which loses its connection.
    fn revoke_device(&self, id: &str);
    /// Lets the iPhone `id` connect after all, which the user had refused.
    fn allow_device(&self, id: &str);
    /// Allows the network listener, or turns it off for good.
    fn allow_network(&self, allowed: bool);
    /// Has the network listener take connections in the local network as well, or no longer.
    fn allow_local_network(&self, allowed: bool);
}

/// The servers on other machines, each with a window for the accounts it keeps.
pub trait KeptHost {
    /// Whether `server` keeps accounts; not known while the app is not connected to it.
    fn has_accounts(&self, server: &str) -> bool;
    /// Asks `server` off the main thread and hands on its answer, or why there is none.
    fn ask_kept(
        &self,
        server: &str,
        ask: ide_accounts::wire::Call,
        then: Box<dyn FnOnce(Result<Answer, ide_core::explain::Explained>)>,
    );
    /// Opens a terminal on `server` that runs `line`, which signs in to a new account.
    fn sign_in_on(&self, server: &str, line: &str);
}

/// The servers that are connected with each other, each asked where the app is signed in at it.
pub trait LinksHost {
    /// Asks every server which others it is connected with; this Mac's first.
    fn read_links(&self, then: Box<dyn FnOnce(Vec<Place>)>);
    /// Makes two servers known to each other, or neither.
    fn introduce_servers(&self, introduction: Introduction, then: Told);
    /// What `server` may do at `place` from now on.
    fn allow_server(&self, place: Option<&str>, server: &str, allowed: Vec<ServerGrant>, then: Told);
    /// Disconnects at each of `ends`, a place and the server it forgets; one of them is enough to part the two.
    fn part_servers(&self, ends: Vec<(Option<String>, String)>, then: Told);
    /// Has the server at `place` do `step` with its central workspace.
    fn central_step(&self, place: Option<&str>, step: CentralStep, then: ToldPlace);
}

/// Takes how the central workspace of a server stands now, on the main thread.
pub type ToldPlace = Box<dyn FnOnce(Result<CentralPlace, ide_core::explain::Explained>)>;

/// Takes what became of a change, on the main thread.
pub type Told = Box<dyn FnOnce(Result<(), ide_core::explain::Explained>)>;

/// The settings sync between the user's Macs, which the General tab switches.
pub trait SyncHost {
    fn sync_enabled(&self) -> bool;
    /// Whether the sync can be turned on: iCloud Drive is on, or the user picked a folder.
    fn sync_available(&self) -> bool;
    fn sync_status(&self) -> Status;
    /// Turns the sync on or off and remembers it.
    fn set_sync_enabled(&self, on: bool);
    /// Uses `folder` in place of iCloud Drive's folder.
    fn use_sync_folder(&self, folder: &Path);
}

/// What the Agents tab needs of the app beyond the agents' own crates.
pub trait AgentsHost {
    /// Has agents ask again for everything the user allowed them for good.
    fn forget_agent_permits(&self);
    /// The agents changed, such as an installation that finished: the windows offer them anew.
    fn agents_changed(&self);
    /// The login shell's environment, once it was read.
    fn environment(&self) -> Option<&'static [(String, String)]>;
    /// Waits up to `limit` for the login shell's environment; called off the main thread.
    fn wait_for_environment(&self, limit: Duration);
    /// The folders open in the app's windows.
    fn open_projects(&self) -> Vec<PathBuf>;
    /// The setting that turns on switching between agent accounts, which the app declares.
    fn agent_accounts(&self) -> &'static ide_core::settings::Key<bool>;
    /// The user changed who gets the app's tools or which of them: the app follows, and registers itself with the
    /// agents outside it or takes that back.
    fn app_tools_changed(&self);
}

/// The CI panels, whose settings the CI tab edits.
pub trait CiHost {
    /// The setting with the user's host rules.
    fn ci_hosts(&self) -> &'static Key<Vec<String>>;
    /// The setting with the user's OAuth apps by host.
    fn ci_oauth_clients(&self) -> &'static Key<Vec<String>>;
    /// The CI settings changed: the panels read them again.
    fn ci_changed(&self);
}

/// The Leitstand's defaults for every project, which the Software Factory tab edits.
pub trait OrdersHost {
    /// The user's defaults, as stored per Mac.
    fn order_defaults(&self) -> UserDefaults;
    /// Stores `defaults` and hands them to every factory.
    fn set_order_defaults(&self, defaults: &UserDefaults);
    /// The models and efforts `agent` offers for a role's entry, from its CLI's files.
    fn models(&self, agent: &Agent) -> Catalog;
}

/// The dictation's choices in the app's settings, which the Dictation tab edits.
#[cfg(feature = "dictation")]
pub trait DictationHost {
    fn dictation_choices(&self, settings: &ide_core::settings::Settings) -> lowspeak::dictation::Choices;
    fn change_dictation(&self, change: Box<dyn FnOnce(&mut lowspeak::dictation::Choices) + '_>) -> std::io::Result<()>;
    /// Whether Lowspeak's choices `lowspeak` wait to be offered for taking over.
    fn lowspeak_offered(
        &self,
        settings: &ide_core::settings::Settings,
        lowspeak: &lowspeak::dictation::Choices,
    ) -> bool;
    /// Answers the offer of Lowspeak's choices: `take` copies them into `settings`.
    fn answer_lowspeak_offer(
        &self,
        settings: &mut ide_core::settings::Settings,
        lowspeak: &lowspeak::dictation::Choices,
        take: bool,
    ) -> std::io::Result<()>;
    /// The setting that dictates with fn while Lowspeak does not run.
    fn dictate_with_fn(&self) -> &'static Key<bool>;
}

/// What the settings window needs of the app, which it reaches only through this host.
#[cfg(feature = "dictation")]
pub trait Host:
    StateHost
    + PartsHost
    + ConnectorsHost
    + CentralHost
    + MacSourcesHost
    + MacControlHost
    + GeneralHost
    + ShortcutsHost
    + ServerHost
    + KeptHost
    + LinksHost
    + SyncHost
    + AgentsHost
    + CiHost
    + OrdersHost
    + DictationHost
{
}

#[cfg(feature = "dictation")]
impl<T> Host for T where
    T: StateHost
        + PartsHost
        + ConnectorsHost
        + CentralHost
        + MacSourcesHost
        + MacControlHost
        + GeneralHost
        + ShortcutsHost
        + ServerHost
        + KeptHost
        + LinksHost
        + SyncHost
        + AgentsHost
        + CiHost
        + OrdersHost
        + DictationHost
{
}

/// What the settings window needs of the app, which it reaches only through this host.
#[cfg(not(feature = "dictation"))]
pub trait Host:
    StateHost
    + PartsHost
    + ConnectorsHost
    + CentralHost
    + MacSourcesHost
    + MacControlHost
    + GeneralHost
    + ShortcutsHost
    + ServerHost
    + KeptHost
    + LinksHost
    + SyncHost
    + AgentsHost
    + CiHost
    + OrdersHost
{
}

#[cfg(not(feature = "dictation"))]
impl<T> Host for T where
    T: StateHost
        + PartsHost
        + ConnectorsHost
        + CentralHost
        + MacSourcesHost
        + MacControlHost
        + GeneralHost
        + ShortcutsHost
        + ServerHost
        + KeptHost
        + LinksHost
        + SyncHost
        + AgentsHost
        + CiHost
        + OrdersHost
{
}

ide_ui_common::host_slot! {
    /// Makes `host` the app the settings window belongs to; once, before the window first opens.
    pub fn install(Host);
    pub(crate) fn host() expects "the app installs its host before the settings open";
}
