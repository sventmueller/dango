//! What the app's unit tests of remote workspaces share: a host whose workspaces live on the test's thread.

use std::path::Path;
use std::rc::Rc;

use ide_core::explain::Explained;
use ide_core::lane::Lane;
use ide_remote::Target;
use ide_ui_remote::{Passwords, Read, Remote, Remotes};
use objc2::rc::Retained;
use objc2_app_kit::NSWindow;

thread_local! {
    static REMOTES: Remotes = Remotes::default();
}

/// The host of the tests' remote workspaces: each test thread holds its own, and there are no windows.
struct TestHost;

impl ide_ui_remote::RemotesHost for TestHost {
    fn by_token(&self, token: &str) -> Option<Rc<Remote>> {
        REMOTES.with(|remotes| remotes.by_token(token))
    }

    fn of_folder(&self, folder: &Path) -> Option<Rc<Remote>> {
        REMOTES.with(|remotes| remotes.of_folder(folder))
    }
}

impl ide_ui_remote::WindowsHost for TestHost {
    fn window_of(&self, _base: &Path) -> Option<Retained<NSWindow>> {
        None
    }

    fn front_window(&self) -> Option<Retained<NSWindow>> {
        None
    }
}

impl ide_ui_remote::SecretsHost for TestHost {
    fn passwords(&self) -> &'static dyn Passwords {
        &NoPasswords
    }

    fn keychain_lane(&self) -> &'static Lane {
        ide_secrets::keychain_lane()
    }
}

impl ide_ui_remote::SshHost for TestHost {
    fn ssh_hosts(&self) -> Vec<String> {
        Vec::new()
    }

    fn ssh_options(&self) -> Vec<String> {
        Vec::new()
    }
}

impl ide_ui_remote::EventsHost for TestHost {
    fn changed(&self) {}

    fn resume(&self, _remote: &Rc<Remote>) {}
}

struct NoPasswords;

impl Passwords for NoPasswords {
    fn get(&self, _account: &str) -> Read {
        Ok(None)
    }

    fn set(&self, _account: &str, _password: &str) -> Result<(), Explained> {
        Ok(())
    }

    fn delete(&self, _account: &str) -> Result<(), Explained> {
        Ok(())
    }
}

/// A remote workspace on an unreachable machine whose copy is a folder below `dir`; it never connects.
pub(crate) struct Workspace {
    pub(crate) remote: Rc<Remote>,
}

impl Workspace {
    pub(crate) fn new(dir: &Path, folder: &str) -> Workspace {
        ide_ui_remote::install(&TestHost);
        let target = Target {
            host: "server.invalid".into(),
            port: Some(2222),
            user: Some("dev".into()),
            folder: folder.into(),
        };
        let base = dir.join("remote").join("key").join("app");
        let remote = REMOTES.with(|remotes| remotes.at(target, base));
        Workspace { remote }
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        ide_remote::registry::set(&self.remote.base, None);
        let _ = ide_mirror::remove(&self.remote.base);
    }
}
