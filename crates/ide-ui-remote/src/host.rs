//! The app as remote workspaces see it: the windows that show them, the keychain, and the machines it holds.

use std::path::Path;
use std::rc::Rc;

use ide_core::explain::Explained;
use ide_core::lane::Lane;
use objc2::rc::Retained;
use objc2_app_kit::NSWindow;

use crate::workspace::Remote;
use ide_remote::Target;

/// What reading a password gave: it, none kept, or why the keychain refused.
pub type Read = Result<Option<String>, Explained>;

pub trait Passwords: Send + Sync {
    fn get(&self, account: &str) -> Read;
    /// Keeps `password` for `account`, in place of what was there.
    fn set(&self, account: &str, password: &str) -> Result<(), Explained>;
    /// Forgets the password of `account`; nothing to forget is no error.
    fn delete(&self, account: &str) -> Result<(), Explained>;
}

/// The machines the app holds.
pub trait RemotesHost {
    /// The remote workspace whose questions come with `token`, if the app still holds it.
    fn by_token(&self, token: &str) -> Option<Rc<Remote>>;
    /// The machine of a server connection without a workspace whose questions come with `token`, given out once, so
    /// that a wrong kept password is not tried again and again.
    fn take_server(&self, token: &str) -> Option<Target>;
    /// The remote workspace `folder` on this Mac belongs to, if it belongs to one.
    fn of_folder(&self, folder: &Path) -> Option<Rc<Remote>>;
}

pub trait WindowsHost {
    /// The window that shows the workspace whose folder on this Mac is `base`, else the one in front.
    fn window_of(&self, base: &Path) -> Option<Retained<NSWindow>>;
    fn front_window(&self) -> Option<Retained<NSWindow>>;
}

/// The app's keychain.
pub trait SecretsHost {
    fn passwords(&self) -> &'static dyn Passwords;
    /// The lane that asks the keychain, which may ask the user first.
    fn keychain_lane(&self) -> &'static Lane;
}

pub trait SshHost {
    /// The hosts of `~/.ssh/config`, which the sheet offers.
    fn ssh_hosts(&self) -> Vec<String>;
    /// Options before ssh's others, as the self-test gives it a configuration of its own.
    fn ssh_options(&self) -> Vec<String>;
}

/// What the app hears of a remote workspace, and whether it quits.
pub trait EventsHost {
    /// Shows that a workspace's connection or its agents changed.
    fn changed(&self);
    /// Starts the terminals of `remote` again that ended with the connection, and has its agents continue.
    fn resume(&self, remote: &Rc<Remote>);
    /// The copy of `remote`'s files changed: `files` changed or went, and with `rescan` so many that whatever read the
    /// copy reads it again.
    fn copy_changed(&self, remote: &Rc<Remote>, files: &[std::path::PathBuf], rescan: bool);
    /// Whether `remote` may run programs on its server changed or became known: its Git panel looks again.
    fn runs_there_changed(&self, remote: &Rc<Remote>);
    /// The user just let `remote` run programs on its server.
    fn running_allowed(&self, remote: &Rc<Remote>);
    /// The user removed the server from the machine of `account`.
    fn server_removed(&self, account: &str);
    /// Whether the app is quitting, which ends every connection without the user losing one.
    fn is_quitting(&self) -> bool;
}

/// What a remote workspace asks of the app.
pub trait Host: RemotesHost + WindowsHost + SecretsHost + SshHost + EventsHost {}

impl<T: RemotesHost + WindowsHost + SecretsHost + SshHost + EventsHost> Host for T {}

ide_ui_common::host_slot! {
    /// Makes `host` the app remote workspaces belong to; once, before the first one opens.
    pub fn install(Host);
    fn host() expects "the app installs its host before the first remote workspace";
}

pub(crate) fn remotes_host() -> &'static dyn RemotesHost {
    host()
}

pub(crate) fn windows_host() -> &'static dyn WindowsHost {
    host()
}

pub(crate) fn secrets_host() -> &'static dyn SecretsHost {
    host()
}

pub(crate) fn ssh_host() -> &'static dyn SshHost {
    host()
}

pub(crate) fn events_host() -> &'static dyn EventsHost {
    host()
}
