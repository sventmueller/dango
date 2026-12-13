//! The app as remote workspaces see it: the windows that show them, the keychain, and the machines it holds.

use std::path::Path;
use std::rc::Rc;
use std::sync::OnceLock;

use ide_core::explain::Explained;
use ide_core::lane::Lane;
use objc2::rc::Retained;
use objc2_app_kit::NSWindow;

use crate::Remote;

/// What reading a password gave: it, none kept, or why the keychain refused.
pub type Read = Result<Option<String>, Explained>;

/// Where passwords are kept.
pub trait Passwords: Send + Sync {
    /// The password kept for `account`.
    fn get(&self, account: &str) -> Read;
    /// Keeps `password` for `account`, in place of what was there.
    fn set(&self, account: &str, password: &str) -> Result<(), Explained>;
    /// Forgets the password of `account`; nothing to forget is no error.
    fn delete(&self, account: &str) -> Result<(), Explained>;
}

/// What a remote workspace asks of the app.
pub trait Host {
    /// The remote workspace whose questions come with `token`, if the app still holds it.
    fn by_token(&self, token: &str) -> Option<Rc<Remote>>;
    /// The remote workspace `folder` on this Mac belongs to, if it belongs to one.
    fn of_folder(&self, folder: &Path) -> Option<Rc<Remote>>;
    /// The window that shows the workspace whose folder on this Mac is `base`, else the one in front.
    fn window_of(&self, base: &Path) -> Option<Retained<NSWindow>>;
    /// The window in front.
    fn front_window(&self) -> Option<Retained<NSWindow>>;
    /// Shows that a workspace's connection or its agents changed.
    fn changed(&self);
    /// Starts the terminals of `remote` again that ended with the connection, and has its agents continue.
    fn resume(&self, remote: &Rc<Remote>);
    /// Where passwords are kept.
    fn passwords(&self) -> &'static dyn Passwords;
    /// The lane that asks the keychain, which may ask the user first.
    fn keychain_lane(&self) -> &'static Lane;
    /// The hosts of `~/.ssh/config`, which the sheet offers.
    fn ssh_hosts(&self) -> Vec<String>;
    /// Options before ssh's others, as the self-test gives it a configuration of its own.
    fn ssh_options(&self) -> Vec<String>;
    /// The copy of `remote`'s files changed: `files` changed or went, and with `rescan` so many that whatever read the
    /// copy reads it again (E210).
    fn copy_changed(&self, _remote: &Rc<Remote>, _files: &[std::path::PathBuf], _rescan: bool) {}
    /// Whether `remote` may run programs on its server changed or became known (E209): its Git panel looks again.
    fn runs_there_changed(&self, _remote: &Rc<Remote>) {}
    /// The user just let `remote` run programs on its server (E209).
    fn running_allowed(&self, _remote: &Rc<Remote>) {}
    /// Whether the app is quitting, which ends every connection without the user losing one.
    fn is_quitting(&self) -> bool {
        false
    }
}

static HOST: OnceLock<&'static (dyn Host + Sync)> = OnceLock::new();

/// Makes `host` the app remote workspaces belong to; once, before the first one opens.
pub fn install(host: &'static (dyn Host + Sync)) {
    let _ = HOST.set(host);
}

#[expect(
    clippy::expect_used,
    reason = "the app installs its host at startup, before any view of this crate exists"
)]
pub(crate) fn host() -> &'static (dyn Host + Sync) {
    *HOST
        .get()
        .expect("the app installs its host before the first remote workspace")
}
