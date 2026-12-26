//! What the unit tests of the app and the UI crates share of remote workspaces: a host whose workspaces live on the
//! test's thread, and a copy whose server is a `/bin/sh` of this Mac.
#![expect(clippy::unwrap_used, reason = "a test that cannot make its folders fails")]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ide_core::explain::Explained;
use ide_core::lane::Lane;
use ide_remote::Target;
use ide_ui_remote::{Mirror, Passwords, Read, Remote, Remotes, Trigger};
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

    fn take_server(&self, _token: &str) -> Option<Target> {
        None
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

    fn copy_changed(&self, _remote: &Rc<Remote>, _files: &[std::path::PathBuf], _rescan: bool) {}

    fn runs_there_changed(&self, _remote: &Rc<Remote>) {}

    fn running_allowed(&self, _remote: &Rc<Remote>) {}

    fn server_removed(&self, _account: &str) {}

    fn is_quitting(&self) -> bool {
        false
    }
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
pub struct Workspace {
    pub remote: Rc<Remote>,
}

impl Workspace {
    pub fn new(dir: &Path, folder: &str) -> Workspace {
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

/// The server is this Mac: a `/bin/sh` in a folder of its own.
struct Local {
    cwd: PathBuf,
}

impl ide_mirror::Transport for Local {
    fn shell(&self) -> Command {
        let mut command = Command::new("/bin/sh");
        // Without a login shell's `PATH`, so the probe keeps the one of the test.
        command
            .current_dir(&self.cwd)
            .env("SHELL", "/usr/bin/false")
            .envs(std::env::var_os("PATH").map(|path| ("PATH", path)));
        command
    }

    fn host(&self, _limit: Duration) -> std::io::Result<String> {
        Ok("me@localhost:22".into())
    }

    fn label(&self) -> String {
        "local shell (unit tests)".into()
    }
}

/// A copy of the folder `server` on this Mac, which may run programs there once [`Bench::allowed`].
pub struct Bench {
    /// The folder there, with its links resolved.
    pub server: PathBuf,
    /// The copy.
    pub root: PathBuf,
    pub mirror: Mirror,
    _dir: ide_core::testing::Scratch,
}

impl Bench {
    pub fn new(name: &str) -> Bench {
        let dir = ide_core::testing::scratch(name);
        let server = dir.join("server");
        std::fs::create_dir_all(&server).unwrap();
        let root = dir.join("workspace").join("copy");
        ide_mirror::prepare(&root).unwrap();
        let local = Arc::new(Local { cwd: server.clone() });
        let mirror = Mirror::new(root.clone(), server.to_string_lossy().into_owned(), local, |_| {});
        Bench {
            server: server.canonicalize().unwrap(),
            root,
            mirror,
            _dir: dir,
        }
    }

    /// The copy knows the folder there.
    pub fn synced(&self) {
        self.mirror.sync_now(Trigger::Connected);
    }

    /// The copy knows the folder there and the user let it run programs there.
    pub fn allowed(&self) {
        self.synced();
        self.mirror.allow_running();
        self.mirror.wait();
    }

    /// Writes an executable `name` into the folder `bin` there; that folder.
    pub fn program(&self, name: &str, script: &str) -> PathBuf {
        let bin = self.server.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        ide_core::testing::script(&bin, name, script);
        bin
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.mirror.close();
        if let Some(dir) = self.root.parent() {
            let _ = ide_mirror::remove(dir);
        }
    }
}

/// Waits until `done`, at most 20 seconds.
pub fn until(what: &str, done: impl Fn() -> bool) {
    ide_core::testing::eventually(Duration::from_secs(20), what, done);
}
