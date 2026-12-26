//! The app as the crate's tests stand it in: no window, a keychain in memory, every call noted; ssh that fails at once
//! without the network; and a server that is a folder of this Mac with `/bin/sh` as its shell.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_core::explain::Explained;
use ide_core::lane::Lane;
use ide_core::testing::Scratch;
use ide_mirror::{Mirror, Transport, Trigger};
use ide_remote::Target;
use objc2::rc::Retained;
use objc2_app_kit::NSWindow;

use crate::{Passwords, Read, Remote, Remotes};

struct Stub;

/// The keychain, by account.
pub(crate) struct Keychain(Mutex<HashMap<String, String>>);

impl Passwords for Keychain {
    fn get(&self, account: &str) -> Read {
        Ok(self.0.lock_ignoring_poison().get(account).cloned())
    }

    fn set(&self, account: &str, password: &str) -> Result<(), Explained> {
        self.0
            .lock_ignoring_poison()
            .insert(account.to_string(), password.to_string());
        Ok(())
    }

    fn delete(&self, account: &str) -> Result<(), Explained> {
        self.0.lock_ignoring_poison().remove(account);
        Ok(())
    }
}

pub(crate) static KEYCHAIN: std::sync::LazyLock<Keychain> =
    std::sync::LazyLock::new(|| Keychain(Mutex::new(HashMap::new())));
static LANE: Lane = Lane::new("keychain-test", 1, 8);
static STUB: Stub = Stub;

thread_local! {
    static REMOTES: Remotes = Remotes::default();
    static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static QUITTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static WINDOWS_ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl crate::host::RemotesHost for Stub {
    fn by_token(&self, token: &str) -> Option<Rc<Remote>> {
        REMOTES.with(|remotes| remotes.by_token(token))
    }

    fn take_server(&self, token: &str) -> Option<ide_remote::Target> {
        REMOTES.with(|remotes| remotes.take_server(token))
    }

    fn of_folder(&self, folder: &Path) -> Option<Rc<Remote>> {
        REMOTES.with(|remotes| remotes.of_folder(folder))
    }
}

impl crate::host::WindowsHost for Stub {
    fn window_of(&self, _base: &Path) -> Option<Retained<NSWindow>> {
        WINDOWS_ASKED.with(|asked| asked.set(asked.get() + 1));
        None
    }

    fn front_window(&self) -> Option<Retained<NSWindow>> {
        None
    }
}

impl crate::host::SecretsHost for Stub {
    fn passwords(&self) -> &'static dyn Passwords {
        &*KEYCHAIN
    }

    fn keychain_lane(&self) -> &'static Lane {
        &LANE
    }
}

impl crate::host::SshHost for Stub {
    fn ssh_hosts(&self) -> Vec<String> {
        Vec::new()
    }

    fn ssh_options(&self) -> Vec<String> {
        // Without a configuration or questions, and a proxy that ends at once, ssh fails without the network.
        [
            "-F",
            "/dev/null",
            "-o",
            "BatchMode=yes",
            "-o",
            "ProxyCommand=/usr/bin/false",
        ]
        .map(str::to_string)
        .to_vec()
    }
}

impl crate::host::EventsHost for Stub {
    fn changed(&self) {
        note("changed".to_string());
    }

    fn resume(&self, remote: &Rc<Remote>) {
        note(format!("resume {}", remote.target().host));
    }

    fn copy_changed(&self, _remote: &Rc<Remote>, files: &[PathBuf], rescan: bool) {
        note(format!("copy changed {files:?} {rescan}"));
    }

    fn runs_there_changed(&self, remote: &Rc<Remote>) {
        note(format!("runs there changed {}", remote.target().host));
    }

    fn running_allowed(&self, remote: &Rc<Remote>) {
        note(format!("running allowed {}", remote.target().host));
    }

    fn server_removed(&self, account: &str) {
        note(format!("server removed {account}"));
    }

    fn is_quitting(&self) -> bool {
        QUITTING.with(std::cell::Cell::get)
    }
}

/// The token of a new connection to `target` that belongs to no workspace.
pub(crate) fn server_token(target: &Target) -> String {
    REMOTES.with(|remotes| {
        let _unopened = remotes.connection_to(target);
        let servers = remotes.servers.borrow();
        let held = servers.iter().find(|(_, held)| *held == target);
        held.map(|(token, _)| token.clone()).unwrap()
    })
}

/// Has the app quit on this thread from now on, or not.
pub(crate) fn set_quitting(quitting: bool) {
    QUITTING.with(|cell| cell.set(quitting));
}

/// How often the app was asked for a workspace's window on this thread since the last look, then forgets it.
pub(crate) fn windows_asked() -> usize {
    WINDOWS_ASKED.with(|asked| asked.replace(0))
}

fn note(call: String) {
    CALLS.with(|calls| calls.borrow_mut().push(call));
}

/// What the app was asked on this thread since the last look, then forgets it.
pub(crate) fn calls() -> Vec<String> {
    CALLS.with(|calls| std::mem::take(&mut *calls.borrow_mut()))
}

/// A remote workspace of the test, with its folders in a scratch folder that goes with it.
pub(crate) struct Bench {
    pub(crate) remote: Rc<Remote>,
    dir: Scratch,
}

impl Bench {
    pub(crate) fn new(name: &str, host: &str, folder: &str) -> Bench {
        let dir = ide_core::testing::scratch(name);
        let base = dir.join("key").join("app");
        Bench::at(dir, base, host, folder)
    }

    /// The workspace on `host` whose copy is `copy`'s, with the folder of `copy`'s server there.
    pub(crate) fn on(name: &str, copy: &Copy, host: &str) -> Bench {
        let folder = copy.server.to_string_lossy().into_owned();
        let bench = Bench::at(ide_core::testing::scratch(name), copy.root.clone(), host, &folder);
        bench.remote.mirror().close();
        bench
    }

    fn at(dir: Scratch, base: PathBuf, host: &str, folder: &str) -> Bench {
        crate::install(&STUB);
        let target = Target {
            host: host.to_string(),
            port: None,
            user: Some("me".to_string()),
            folder: folder.to_string(),
        };
        let remote = REMOTES.with(|remotes| remotes.at(target, base));
        calls();
        Bench { remote, dir }
    }

    pub(crate) fn token(&self) -> String {
        let command = self.remote.connection().command("true");
        command
            .get_envs()
            .find(|(name, _)| *name == ide_remote::askpass::TOKEN_VAR)
            .and_then(|(_, value)| value)
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.remote.mirror().close();
        let _ = ide_mirror::remove(&self.dir.join("key"));
    }
}

/// A server that is a folder of this Mac, reached through `/bin/sh`.
struct Local {
    cwd: PathBuf,
}

impl Transport for Local {
    fn shell(&self) -> Command {
        let mut command = Command::new("/bin/sh");
        command.current_dir(&self.cwd).env("SHELL", "/usr/bin/false");
        command
    }

    fn host(&self, _limit: Duration) -> io::Result<String> {
        Ok("me@localhost:22".to_string())
    }

    fn label(&self) -> String {
        "local shell (test)".to_string()
    }
}

/// A server folder of this Mac holding `files` and the copy of it, which followed it once.
pub(crate) struct Copy {
    pub(crate) server: PathBuf,
    pub(crate) root: PathBuf,
    pub(crate) mirror: Mirror,
    dir: Scratch,
}

impl Copy {
    pub(crate) fn new(name: &str, files: &[(&str, &str)]) -> Copy {
        let dir = ide_core::testing::scratch(name);
        let server = dir.join("server");
        std::fs::create_dir_all(&server).unwrap();
        for (path, text) in files {
            std::fs::write(server.join(path), text).unwrap();
        }
        let root = dir.join("workspace").join("copy");
        ide_mirror::prepare(&root).unwrap();
        let mirror = Mirror::new(
            root.clone(),
            server.to_string_lossy().into_owned(),
            Arc::new(Local { cwd: server.clone() }),
            |_| {},
        );
        mirror.sync_now(Trigger::Connected);
        Copy {
            server,
            root,
            mirror,
            dir,
        }
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        self.mirror.close();
        let _ = ide_mirror::remove(&self.dir.join("workspace"));
    }
}
