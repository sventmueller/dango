//! The profiles under Linux, through bubblewrap: the whole file system read-only, the writable folders bound writable,
//! a gate's hidden folders covered by empty ones with what stays readable bound back in, unreadable files covered by
//! `/dev/null`, and the network off by a network namespace of its own, which also shuts abstract Unix sockets. A gate
//! also runs in a process namespace of its own that ends with it.
//!
//! Every profile binds the git folders of its writable folders and of the repositories nested in them back read-only
//! and covers the credential files and key folders that exist, also where a link leads, with read-only ones (E357). A credential file that does not exist yet is kept out by sealing the folder it would lie in (`Args::seal`), so one
//! written there later stays out too. Where the kernel has Landlock's scopes (Linux 6.12), a sandboxed program also reaches no abstract Unix socket
//! and signals no process outside, which matters with the network on (`landlock`).
//!
//! What `sandbox-exec` filters by rule, bubblewrap can only show or hide, so some rules differ: with the network off
//! the loopback address of the sandbox's own namespace works, which reaches nothing outside; new pseudo-terminals
//! always work; a Unix socket in a visible folder, as in a gate's worktree, can be reached. There are no Mach services
//! and no Apple events to close, and the programs that hand work outside reach it through sockets below `/run`, which
//! a gate's profile hides.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::{Network, Profile, SERVER_FALLBACK_PREFIX, SERVER_FOLDERS, user_temp_dir};

/// Where distributions install bubblewrap, looked at when the `PATH` has none.
pub const BWRAP: &str = "/usr/bin/bwrap";

/// The folders a gate's profile hides under Linux besides the home folder: other users' folders, mounted volumes, the
/// shared temporary folders and `/run`, which holds the sockets of the user's session, D-Bus and systemd.
pub const BWRAP_HIDDEN: &[&str] = &["/home", "/root", "/media", "/mnt", "/run", "/tmp", "/var/tmp"];

/// The program sandboxed commands run under on this host: `sandbox-exec` on macOS; under Linux the first `bwrap` in
/// `path`, such as the login shell's `PATH`, or [`BWRAP`]. `None` where there is none, so nothing may run sandboxed.
pub fn launcher(path: Option<&OsStr>) -> Option<PathBuf> {
    if cfg!(target_os = "linux") {
        find_bwrap(path)
    } else {
        Some(PathBuf::from(super::SANDBOX_EXEC)).filter(|program| executable(program))
    }
}

/// The first executable `bwrap` in the folders of `path`, or [`BWRAP`].
fn find_bwrap(path: Option<&OsStr>) -> Option<PathBuf> {
    path.into_iter()
        .flat_map(std::env::split_paths)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join("bwrap"))
        .chain(std::iter::once(PathBuf::from(BWRAP)))
        .find(|program| executable(program))
}

fn executable(program: &Path) -> bool {
    std::fs::metadata(program).is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

/// A command that exits with 0 when `launcher` can run a sandboxed command on this host; bubblewrap fails, saying why
/// on its standard error, where the kernel or a security module refuses it the namespaces it needs.
pub fn probe(launcher: &Path) -> io::Result<Command> {
    let mut command = Profile::writes_only(&[])
        .launcher(launcher)
        .command(Path::new("/bin/sh"))?;
    command.args(["-c", "exit 0"]);
    Ok(command)
}

impl Profile {
    /// The arguments of `bwrap` that run a command under this profile, up to the command itself, which follows a `--`.
    /// Paths are looked at as they are now: bubblewrap cannot cover what does not exist. An error where a folder that
    /// has to be sealed cannot be listed, so nothing runs with a credential file within reach.
    pub fn bwrap_args(&self) -> io::Result<Vec<OsString>> {
        let mut args = Args::default();
        args.flags(&["--die-with-parent", "--new-session", "--unshare-pid", "--unshare-ipc"]);
        if self.network == Network::Off {
            args.flags(&["--unshare-net"]);
        }
        args.pair("--ro-bind", Path::new("/"), Path::new("/"));
        args.one("--dev", Path::new("/dev"));
        args.one("--proc", Path::new("/proc"));
        let hidden = self.hidden();
        for folder in &hidden {
            args.one("--tmpfs", folder);
        }
        let below_hidden = |path: &Path| hidden.iter().any(|folder| path.starts_with(folder));
        let mut binds: Vec<(&Path, bool)> = self.writable.iter().map(|path| (path.as_path(), true)).collect();
        if let Some(confined) = &self.confined {
            binds.extend(
                confined
                    .readable
                    .iter()
                    .filter(|path| below_hidden(path))
                    .map(|path| (path.as_path(), false)),
            );
        }
        binds.extend(
            self.sockets
                .iter()
                .flatten()
                .filter(|path| below_hidden(path))
                .map(|path| (path.as_path(), true)),
        );
        binds.sort_by_key(|(path, _)| path.components().count());
        let mut unreadable: Vec<PathBuf> = self.secrets.clone();
        unreadable.extend(
            self.confined
                .iter()
                .flat_map(|confined| confined.unreadable.iter().cloned()),
        );
        let unreadable = unreadable.as_slice();
        // What exists is covered below; a missing credential file could appear later, so its folder is sealed.
        let sealed = |path: &Path| {
            (unreadable.iter()).any(|file| file.parent() == Some(path) && std::fs::symlink_metadata(file).is_err())
        };
        for (path, writable) in &binds {
            if !*writable && sealed(path) {
                args.seal(path, unreadable)?;
            } else {
                args.pair(if *writable { "--bind-try" } else { "--ro-bind-try" }, path, path);
            }
        }
        let bound = |path: &Path| binds.iter().any(|(folder, _)| path.starts_with(folder));
        let visible = |path: &Path| !below_hidden(path) || bound(path);
        let in_writable = |path: &Path| {
            (self.writable.iter()).any(|folder| path.starts_with(folder) || path.starts_with(super::resolved(folder)))
        };
        // A git folder outside the writable folders is unwritable anyway, and binding it would show it where hidden.
        for pointer in self.pointers.iter().filter(|pointer| in_writable(pointer)) {
            args.pair("--ro-bind-try", pointer, pointer);
        }
        let in_sealed = |path: &Path| path.parent().is_some_and(|folder| sealed(folder) && bound(folder));
        for path in unreadable.iter().filter(|path| visible(path) && !in_sealed(path)) {
            args.cover(path)?;
        }
        if let Some(confined) = &self.confined {
            for link in &confined.links {
                if below_hidden(link)
                    && !link.parent().is_some_and(bound)
                    && let Ok(target) = std::fs::read_link(link)
                {
                    args.pair("--symlink", &target, link);
                }
            }
        }
        if let Some(data) = &self.server {
            for folder in SERVER_FOLDERS {
                args.cover(&data.join(folder))?;
            }
            let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
            for parent in std::iter::once(user_temp_dir()).chain(runtime) {
                for fallback in server_fallbacks(&super::resolved(&parent)) {
                    args.cover(&fallback)?;
                }
            }
        }
        Ok(args.0)
    }

    /// The hidden folders that exist, without those inside another.
    fn hidden(&self) -> Vec<PathBuf> {
        let Some(confined) = &self.confined else {
            return Vec::new();
        };
        let mut folders: Vec<PathBuf> = confined
            .hidden
            .iter()
            .filter(|folder| folder.is_dir())
            .cloned()
            .collect();
        folders.sort();
        let mut kept: Vec<PathBuf> = Vec::new();
        for folder in folders {
            if !kept.iter().any(|outer| folder.starts_with(outer)) {
                kept.push(folder);
            }
        }
        kept
    }
}

/// The server's socket folders that took the fallback name in `parent`.
fn server_fallbacks(parent: &Path) -> Vec<PathBuf> {
    let Some(entries) = ide_core::diag::unless_missing("sandbox", parent, std::fs::read_dir(parent)) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(SERVER_FALLBACK_PREFIX))
        .map(|entry| entry.path())
        .collect()
}

/// The arguments as they are added.
#[derive(Default)]
pub(super) struct Args(Vec<OsString>);

impl Args {
    pub(super) fn into_words(self) -> Vec<OsString> {
        self.0
    }

    pub(super) fn flags(&mut self, flags: &[&str]) {
        self.0.extend(flags.iter().map(OsString::from));
    }

    pub(super) fn one(&mut self, option: &str, path: &Path) {
        self.0.extend([OsString::from(option), path.as_os_str().to_os_string()]);
    }

    pub(super) fn pair(&mut self, option: &str, from: &Path, to: &Path) {
        self.0.extend([
            OsString::from(option),
            from.as_os_str().to_os_string(),
            to.as_os_str().to_os_string(),
        ]);
    }

    /// Shows the folder at `path` as an unwritable copy of what it holds now, without `unreadable`: an empty folder with
    /// each entry bound in, so a credential file that appears in it later stays out of reach, which binding the folder
    /// itself and covering the file could not do. A folder that is not there stays out of the sandbox.
    fn seal(&mut self, path: &Path, unreadable: &[PathBuf]) -> io::Result<()> {
        let listed = std::fs::read_dir(path).and_then(|entries| {
            entries
                .map(|entry| Ok(entry?.path()))
                .collect::<io::Result<Vec<PathBuf>>>()
        });
        let mut entries = match listed {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotADirectory => {
                self.pair("--ro-bind-try", path, path);
                return Ok(());
            }
            Err(error) => {
                let why = format!("{} cannot be sealed: {error}", path.display());
                return Err(io::Error::new(error.kind(), why));
            }
        };
        entries.sort();
        self.one("--tmpfs", path);
        for entry in entries.iter().filter(|entry| !unreadable.contains(entry)) {
            match std::fs::read_link(entry) {
                Ok(target) => self.pair("--symlink", &target, entry),
                Err(_) => self.pair("--ro-bind-try", entry, entry),
            }
        }
        self.one("--remount-ro", path);
        Ok(())
    }

    /// Makes what is at `path` unreadable: a folder by an empty read-only one, anything else but a link by
    /// `/dev/null`; nothing when nothing is there. An error when nobody can tell, as it would stay readable.
    pub(super) fn cover(&mut self, path: &Path) -> io::Result<()> {
        match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.is_dir() => {
                self.one("--tmpfs", path);
                self.one("--remount-ro", path);
            }
            Ok(meta) if !meta.file_type().is_symlink() => self.pair("--ro-bind", Path::new("/dev/null"), path),
            Ok(_) => {}
            Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {}
            Err(error) => {
                let why = format!("{} cannot be covered: {error}", path.display());
                return Err(io::Error::new(error.kind(), why));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
