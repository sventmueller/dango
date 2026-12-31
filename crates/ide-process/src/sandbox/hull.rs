//! The hull around a whole agent (docs/phase-42.md, E647): it and everything it starts read, write and reach only what
//! the hull names. A gate's [`Profile`](super::Profile) lists what is shut, this one what is open, so a folder nobody
//! thought of stays shut.
//!
//! macOS runs it under `sandbox-exec`, Linux under bubblewrap in namespaces of its own. Two hulls inside each other do
//! not start on macOS (V11), so the agent's own sandbox is switched off there. What the agent leaves running ends with
//! the hull under Linux; on macOS it stays inside the hull, and the supervisor ends it with the process group.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::bwrap::Args;
use super::{all_git_folders, quoted, resolved, secret_paths, subpath};

/// The folders of the system every program needs, of which none holds anything of a user.
const SYSTEM: &[&str] = if cfg!(target_os = "linux") {
    &["/usr"]
} else {
    &["/usr", "/bin", "/sbin", "/System", "/Library/Apple"]
};

/// What programs read below `/etc`: certificates, names of users and hosts, and where libraries lie.
const SYSTEM_FILES: &[&str] = if cfg!(target_os = "linux") {
    &[
        "/etc/ssl",
        "/etc/ca-certificates",
        "/etc/pki",
        "/etc/ld.so.cache",
        "/etc/alternatives",
        "/etc/passwd",
        "/etc/group",
        "/etc/nsswitch.conf",
        "/etc/localtime",
    ]
} else {
    &["/private/etc/ssl", "/private/etc/hosts", "/private/var/db/timezone"]
};

/// Services Apple's base profile opens that read the preferences of other programs on the caller's behalf.
const SHUT_SERVICES: &[&str] = &["com.apple.cfprefsd.agent", "com.apple.cfprefsd.daemon"];

/// What `/usr/bin/security` asks for an entry of the keychain, and to check the vendor's certificate.
const KEYCHAIN_SERVICES: &[&str] = &[
    "com.apple.SecurityServer",
    "com.apple.securityd.xpc",
    "com.apple.trustd.agent",
];

/// The hull of one session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hull {
    /// The files and folders of the agent and its tools, which it reads and starts.
    programs: Vec<PathBuf>,
    /// The session's own folder in place of the home folder, and its temporary one.
    home: PathBuf,
    temp: PathBuf,
    readable: Vec<PathBuf>,
    writable: Vec<PathBuf>,
    /// What stays unwritable inside the writable folders, such as the agent's configuration.
    fixed: Vec<PathBuf>,
    /// What stays unreadable in any case.
    secrets: Vec<PathBuf>,
    sockets: Vec<PathBuf>,
    ports: Vec<u16>,
    /// Folders of which only the entries that begin with one of the names are open, for writing as well.
    parts: Vec<(PathBuf, Vec<String>)>,
    keychain: bool,
    launcher: Option<PathBuf>,
}

impl Hull {
    /// A hull that opens the system's folders, `programs`, and the session's own `home` and `temp`, the last two for
    /// writing as well. Every folder has to exist.
    pub fn new(programs: &[PathBuf], home: &Path, temp: &Path) -> Hull {
        Hull {
            programs: programs.iter().map(|path| resolved(path)).collect(),
            home: resolved(home),
            temp: resolved(temp),
            readable: Vec::new(),
            writable: Vec::new(),
            fixed: Vec::new(),
            secrets: secret_paths(&ide_core::paths::home()),
            sockets: Vec::new(),
            ports: Vec::new(),
            parts: Vec::new(),
            keychain: false,
            launcher: None,
        }
    }

    #[must_use]
    pub fn reads(mut self, paths: &[PathBuf]) -> Hull {
        self.readable.extend(paths.iter().map(|path| resolved(path)));
        self
    }

    /// The same with `folders` writable but their git folders, whose hooks run outside the hull.
    #[must_use]
    pub fn writes(mut self, folders: &[PathBuf]) -> Hull {
        self.fixed.extend(all_git_folders(folders));
        self.writable.extend(folders.iter().map(|path| resolved(path)));
        self
    }

    /// The same with `paths` unwritable although they lie in a writable folder. Each has to exist.
    #[must_use]
    pub fn fixed(mut self, paths: &[PathBuf]) -> Hull {
        self.fixed.extend(paths.iter().map(|path| resolved(path)));
        self
    }

    /// The same with `paths` out of reach whatever else is open, such as where the caller keeps its own secrets.
    #[must_use]
    pub fn hides(mut self, paths: &[PathBuf]) -> Hull {
        self.secrets.extend(paths.iter().map(|path| resolved(path)));
        self
    }

    /// The same with the Unix sockets at `paths` within reach, the only ones besides those in the session's own folders.
    #[must_use]
    pub fn sockets(mut self, paths: &[PathBuf]) -> Hull {
        self.sockets.extend(paths.iter().map(|path| resolved(path)));
        self
    }

    /// The same with these ports of the loopback address within reach. Under Linux every port is one of the hull's own,
    /// as no other can be reached.
    #[must_use]
    pub fn ports(mut self, ports: &[u16]) -> Hull {
        self.ports.extend_from_slice(ports);
        self
    }

    /// The same with those entries of `folder` readable and writable whose names begin with one of `names`, and no other
    /// that is there now. The folder has to exist.
    #[must_use]
    pub fn part(mut self, folder: &Path, names: &[&str]) -> Hull {
        let names = names.iter().map(|name| (*name).to_owned()).collect();
        self.parts.push((resolved(folder), names));
        self
    }

    /// The same with the user's keychain in reach on macOS, for an agent that keeps its sign-in there.
    #[must_use]
    pub fn keychain(mut self) -> Hull {
        self.keychain = true;
        self
    }

    /// The same run by the `bwrap` at `program` under Linux.
    #[must_use]
    pub fn launcher(mut self, program: &Path) -> Hull {
        self.launcher = Some(program.to_path_buf());
        self
    }

    /// `program` in this hull, started in `folder` with no variable of this process but a `PATH` of the system's
    /// folders and the session's own `HOME` and `TMPDIR`; its arguments follow.
    pub fn command(&self, program: &Path, folder: &Path) -> io::Result<Command> {
        let program = resolved(program);
        let mut command = self.launch(&program)?;
        command
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &self.home)
            .env("TMPDIR", &self.temp)
            .current_dir(folder);
        Ok(command)
    }

    #[cfg(not(target_os = "linux"))]
    #[expect(clippy::unnecessary_wraps, reason = "bubblewrap's counterpart can fail")]
    fn launch(&self, program: &Path) -> io::Result<Command> {
        let mut command = Command::new(super::SANDBOX_EXEC);
        command.arg("-p").arg(self.render()).arg(program);
        Ok(command)
    }

    #[cfg(target_os = "linux")]
    fn launch(&self, program: &Path) -> io::Result<Command> {
        let launcher = (self.launcher.clone())
            .or_else(|| super::launcher(std::env::var_os("PATH").as_deref()))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "bubblewrap is not installed"))?;
        let mut command = Command::new(launcher);
        command.args(self.bwrap_args()?).arg("--").arg(program);
        Ok(command)
    }

    /// The profile for `sandbox-exec`.
    pub fn render(&self) -> String {
        let below = |paths: &mut dyn Iterator<Item = &PathBuf>| paths.map(|path| subpath(path)).collect::<Vec<_>>();
        let system: Vec<PathBuf> = SYSTEM.iter().map(PathBuf::from).collect();
        let files: Vec<PathBuf> = SYSTEM_FILES.iter().map(PathBuf::from).collect();
        let own = [self.home.clone(), self.temp.clone()];
        let started = below(&mut system.iter().chain(&self.programs).chain(&self.writable)).join(" ");
        let written = below(&mut own.iter().chain(&self.writable)).join(" ");
        let read = below(&mut files.iter().chain(&self.readable).chain(&own)).join(" ");
        let mut text = format!(
            "(version 1)\n(deny default)\n(import \"system.sb\")\n\
             (allow process-fork)\n(allow process-exec {started})\n(allow signal (target same-sandbox))\n\
             (allow sysctl-read)\n(allow file-ioctl)\n(allow pseudo-tty)\n(allow file-read-metadata)\n\
             (allow file-read* (literal \"/\") {started} {read})\n(allow file-map-executable {started} {written})\n\
             (allow file-write* {written})\n"
        );
        for (folder, names) in &self.parts {
            for name in names {
                text.push_str(&format!(
                    "(allow file-read* file-write* (prefix \"{}\"))\n",
                    quoted(&folder.join(name))
                ));
            }
        }
        let shut = below(&mut self.fixed.iter().chain(&self.secrets));
        if !shut.is_empty() {
            text.push_str(&format!("(deny file-write* {})\n", shut.join(" ")));
        }
        let secrets = below(&mut self.secrets.iter());
        if !secrets.is_empty() {
            text.push_str(&format!("(deny file-read* {})\n", secrets.join(" ")));
        }
        let services: Vec<String> = (SHUT_SERVICES.iter())
            .map(|name| format!("(global-name \"{name}\")"))
            .collect();
        text.push_str(&format!("(deny mach-lookup {})\n", services.join(" ")));
        if self.keychain {
            text.push_str(&keychain(&resolved(&ide_core::paths::home())));
        }
        for socket in &self.sockets {
            text.push_str(&format!(
                "(allow network-outbound (remote unix-socket (path-literal \"{}\")))\n",
                quoted(socket)
            ));
        }
        for folder in &own {
            let inside = subpath(folder);
            text.push_str(&format!(
                "(allow network* (remote unix-socket {inside}) (local unix-socket {inside}))\n"
            ));
        }
        for port in &self.ports {
            text.push_str(&format!(
                "(allow network-outbound (remote ip \"localhost:{port}\"))\n\
                 (allow network-bind network-inbound (local ip \"localhost:{port}\"))\n"
            ));
        }
        text
    }

    /// The arguments of `bwrap` up to the program: a file system that holds only what is bound into it.
    pub fn bwrap_args(&self) -> io::Result<Vec<OsString>> {
        let mut args = Args::default();
        args.flags(&["--unshare-all", "--die-with-parent", "--new-session"]);
        for folder in SYSTEM {
            args.pair("--ro-bind", Path::new(folder), Path::new(folder));
        }
        for (target, link) in system_links() {
            args.pair("--symlink", &target, &link);
        }
        for file in SYSTEM_FILES {
            args.pair("--ro-bind-try", Path::new(file), Path::new(file));
        }
        args.one("--proc", Path::new("/proc"));
        args.one("--dev", Path::new("/dev"));
        args.one("--tmpfs", Path::new("/tmp"));
        let mut binds: Vec<(&Path, &str)> = Vec::new();
        let reads = self.programs.iter().chain(&self.readable);
        binds.extend(reads.map(|path| (path.as_path(), "--ro-bind")));
        let writes = [&self.home, &self.temp].into_iter().chain(&self.writable);
        binds.extend(writes.map(|path| (path.as_path(), "--bind")));
        // A bind of a socket's folder would show the sockets beside it.
        binds.extend(self.sockets.iter().map(|path| (path.as_path(), "--bind")));
        binds.extend(self.parts.iter().map(|(folder, _)| (folder.as_path(), "--bind")));
        binds.sort_by_key(|(path, _)| path.components().count());
        for (path, option) in &binds {
            args.pair(option, path, path);
        }
        let is_open = |path: &Path| binds.iter().any(|(folder, _)| path.starts_with(folder));
        for path in self.fixed.iter().filter(|path| is_open(path)) {
            args.pair("--ro-bind-try", path, path);
        }
        for path in self.secrets.iter().filter(|path| is_open(path)) {
            args.cover(path)?;
        }
        for (folder, names) in &self.parts {
            for path in ide_core::atomic_write::entries(folder)? {
                let name = path.file_name().map(|name| name.to_string_lossy()).unwrap_or_default();
                if !names.iter().any(|open| name.starts_with(open.as_str())) {
                    args.cover(&path)?;
                }
            }
        }
        args.flags(&["--remount-ro", "/"]);
        Ok(args.into_words())
    }
}

/// What opens the login keychain below `home`, whose entries macOS still hands out by their own lists of programs.
fn keychain(home: &Path) -> String {
    let folder = home.join("Library/Keychains");
    let services: Vec<String> = (KEYCHAIN_SERVICES.iter())
        .map(|name| format!("(global-name \"{name}\")"))
        .collect();
    let written: Vec<String> = ["login.keychain-db", ".fl"]
        .iter()
        .map(|name| format!("(prefix \"{}\")", quoted(&folder.join(name))))
        .collect();
    format!(
        "(allow file-read* {} (subpath \"/Library/Keychains\") (subpath \"/private/var/db/mds\"))\n\
         (allow file-write* {})\n(allow mach-lookup {})\n",
        subpath(&folder),
        written.join(" "),
        services.join(" ")
    )
}

/// The links at the root that lead into `/usr`, as this system has them.
fn system_links() -> Vec<(PathBuf, PathBuf)> {
    ["/bin", "/sbin", "/lib", "/lib64"]
        .iter()
        .filter(|link| Path::new(link).is_symlink())
        .filter_map(|link| {
            let target = std::fs::read_link(link)
                .inspect_err(|error| ide_core::diag::report("reading a link of the system", error));
            target.map(|target| (target, PathBuf::from(link))).ok()
        })
        .collect()
}

#[cfg(test)]
mod tests;
