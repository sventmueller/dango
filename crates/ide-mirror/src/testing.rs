//! A transport for the tests: a `/bin/sh` of this Mac stands for the server.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

use ide_core::LockIgnoringPoison;

use crate::Transport;

/// The server is this Mac; `host` says who it is, which a test changes.
pub(crate) struct Local {
    pub(crate) host: Mutex<String>,
    /// A script that stands for the shell, such as one that cuts its output short.
    pub(crate) shell: Mutex<Option<String>>,
    /// Variables the shell gets, such as a `PATH` of its own.
    pub(crate) env: Mutex<Vec<(String, String)>>,
    cwd: PathBuf,
}

impl Local {
    pub(crate) fn new(cwd: &Path) -> Local {
        Local {
            host: Mutex::new("me@localhost:22".into()),
            shell: Mutex::new(None),
            env: Mutex::new(Vec::new()),
            cwd: cwd.to_path_buf(),
        }
    }
}

impl Transport for Local {
    fn shell(&self) -> Command {
        let mut command = Command::new("/bin/sh");
        if let Some(shell) = self.shell.lock_ignoring_poison().clone() {
            command.args(["-c", &shell]);
        }
        // Without a login shell's `PATH`, so the probe keeps the one of the test.
        command.current_dir(&self.cwd).env("SHELL", "/usr/bin/false");
        for (name, value) in self.env.lock_ignoring_poison().iter() {
            command.env(name, value);
        }
        command
    }

    fn host(&self, _limit: Duration) -> io::Result<String> {
        Ok(self.host.lock_ignoring_poison().clone())
    }

    fn label(&self) -> String {
        "local shell (copy)".into()
    }
}

/// A server that breaks off at a chosen step (E211, stage 3): each program a script there runs counts as a step, and
/// at the chosen one the shell and the job die at once, as when the connection drops there.
pub(crate) struct Faults {
    dir: PathBuf,
}

/// The programs whose start counts as a step.
const STEPS: [&str; 16] = [
    "cat",
    "cp",
    "mv",
    "rm",
    "ln",
    "ls",
    "awk",
    "cut",
    "id",
    "date",
    "stat",
    "readlink",
    "sha256sum",
    "shasum",
    "mkdir",
    "wc",
];

impl Faults {
    /// Makes `local` such a server, with its counters in `dir`.
    pub(crate) fn install(local: &Local, dir: &Path) -> Faults {
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let path = std::env::var("PATH").unwrap_or_default();
        for name in STEPS {
            let Some(real) = std::env::split_paths(&path)
                .map(|folder| folder.join(name))
                .find(|candidate| candidate.is_file())
            else {
                continue;
            };
            let wrapper = format!(
                "#!/bin/sh\ni=0\nwhile ! /bin/mkdir \"$FAULT/lock\" 2>/dev/null;do i=$((i+1));\
                 h=$(/bin/cat \"$FAULT/lock/pid\" 2>/dev/null);\
                 if {{ [ -n \"$h\" ]&&! kill -0 \"$h\" 2>/dev/null;}}||[ $i -gt 200 ];then /bin/rm -rf \"$FAULT/lock\";i=0;fi;done\n\
                 echo $$ >\"$FAULT/lock/pid\"\n\
                 n=$(($(/bin/cat \"$FAULT/count\")+1));echo $n >\"$FAULT/count\";/bin/rm -rf \"$FAULT/lock\"\n\
                 if [ \"$n\" = \"$(/bin/cat \"$FAULT/at\")\" ];then kill -9 \"$(/bin/cat \"$FAULT/shell\")\" 2>/dev/null;kill -9 0;fi\n\
                 exec {} \"$@\"\n",
                crate::scripts::quote(&real.to_string_lossy())
            );
            let file = bin.join(name);
            std::fs::write(&file, wrapper).unwrap();
            std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        }
        *local.env.lock_ignoring_poison() = vec![
            ("FAULT".into(), dir.to_string_lossy().into_owned()),
            ("PATH".into(), format!("{}:{path}", bin.display())),
            ("TMPDIR".into(), dir.to_string_lossy().into_owned()),
        ];
        *local.shell.lock_ignoring_poison() = Some("echo $$ >\"$FAULT/shell\";exec /bin/sh".into());
        let faults = Faults { dir: dir.to_path_buf() };
        faults.at(0);
        faults
    }

    /// Breaks off at the `step`th program from now on, none for 0.
    pub(crate) fn at(&self, step: usize) {
        let _ = std::fs::remove_dir_all(self.dir.join("lock"));
        std::fs::write(self.dir.join("count"), "0\n").unwrap();
        std::fs::write(self.dir.join("at"), format!("{step}\n")).unwrap();
    }

    /// The `PATH` that finds the counting programs first, for channels that keep the one the server reported.
    pub(crate) fn path(&self) -> String {
        format!(
            "{}:{}",
            self.dir.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        )
    }

    /// How many programs ran since `at`.
    pub(crate) fn count(&self) -> usize {
        std::fs::read_to_string(self.dir.join("count"))
            .ok()
            .and_then(|count| count.trim().parse().ok())
            .unwrap_or(0)
    }
}
