//! Workspaces on another machine (Tapa's E25, E217): their terminals and agents run there over the system's OpenSSH.
//! Each has a folder on this Mac, the read-only copy of the files there (E207), which its tabs and agents start in, and
//! beside it a folder of stand-ins for the agent programs installed there; one connection carries everything. The app
//! keeps its [`Remotes`] and is reached as [`Host`].

mod ask;
mod copy;
mod host;
#[cfg(feature = "selftest")]
pub mod probe;
mod remote;
mod sheet;
mod store;
#[cfg(test)]
mod testing;
mod workspace;

pub use host::{EventsHost, Host, Passwords, Read, RemotesHost, SecretsHost, SshHost, WindowsHost, install};
pub use ide_mirror::{Mirror, Platform, Start, Started, Trigger};
pub use remote::{PathsHere, Remotes, carried_server};
pub use workspace::{Remote, WatcherHook};

/// What writes the file or folder `path` of a remote workspace's copy on its server (E211); `None` for a path of this
/// Mac.
pub fn store_of(path: &std::path::Path) -> Option<std::sync::Arc<dyn ide_document::Store>> {
    host::remotes_host().of_folder(path).map(|remote| remote.store())
}

/// The folder of the copy `folder` lies in, with the system and processor there once the connection looked at the
/// machine, for the language servers that run here on the copy (E213); `None` for a folder of this Mac.
pub fn copy_of(folder: &std::path::Path) -> Option<(std::path::PathBuf, Option<Platform>)> {
    host::remotes_host()
        .of_folder(folder)
        .map(|remote| (remote.base.clone(), remote.mirror().platform()))
}

/// Where git runs for `folder`: on this Mac for a folder of this Mac, else as [`Remote::git_place`] says (E212).
pub fn git_place(folder: &std::path::Path) -> ide_git::Where {
    host::remotes_host()
        .of_folder(folder)
        .map_or(ide_git::Where::Here, |remote| remote.git_place())
}

/// The server git runs on for the remote workspace `folder` belongs to, whatever copy it has then and refusing until
/// the user let it run programs there, as [`Remote::current_git_server`] says; `None` for a folder of this Mac.
pub fn git_server_of(folder: &std::path::Path) -> Option<std::sync::Arc<dyn ide_git::Server>> {
    host::remotes_host()
        .of_folder(folder)
        .map(|remote| remote.current_git_server())
}

/// The remote workspace `folder` belongs to; `None` for a folder of this Mac.
pub fn remote_of(folder: &std::path::Path) -> Option<std::rc::Rc<Remote>> {
    host::remotes_host().of_folder(folder)
}

/// Asks whether the remote workspace `folder` belongs to may run programs on its server (E209).
pub fn ask_run_there(folder: &std::path::Path) {
    if let Some(remote) = host::remotes_host().of_folder(folder) {
        remote.ask_run_there();
    }
}

/// The files there of the remote workspace `folder` belongs to may have changed, as `trigger` says (E210); nothing
/// for a folder of this Mac.
pub fn sync_in(folder: &std::path::Path, trigger: Trigger) {
    if let Some(remote) = host::remotes_host().of_folder(folder) {
        remote.sync(trigger);
    }
}
