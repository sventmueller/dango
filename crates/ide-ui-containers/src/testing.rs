//! What the unit tests of a remote workspace's `docker` share: a copy whose server is a `/bin/sh` of this Mac.

use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use ide_ui_remote::{Mirror, Trigger};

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
            .env("PATH", std::env::var("PATH").unwrap_or_default());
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
pub(crate) struct Bench {
    /// The folder there, with its links resolved.
    pub(crate) server: PathBuf,
    /// The copy.
    pub(crate) root: PathBuf,
    pub(crate) mirror: Mirror,
    _dir: ide_core::testing::Scratch,
}

impl Bench {
    pub(crate) fn new(name: &str) -> Bench {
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
    pub(crate) fn synced(&self) {
        self.mirror.sync_now(Trigger::Connected);
    }

    /// The copy knows the folder there and the user let it run programs there.
    pub(crate) fn allowed(&self) {
        self.synced();
        self.mirror.allow_running();
        self.mirror.wait();
    }

    /// Writes an executable `name` into the folder `bin` there.
    pub(crate) fn program(&self, name: &str, script: &str) -> PathBuf {
        let bin = self.server.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let file = bin.join(name);
        std::fs::write(&file, script).unwrap();
        std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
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
