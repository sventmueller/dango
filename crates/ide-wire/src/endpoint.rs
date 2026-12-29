use std::fs::{DirBuilder, File, Permissions};
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

use ide_process::private_dir::PrivateDir;
use ide_process::sandbox;

/// The longest path of a Unix socket on macOS, without the final NUL.
pub const MAX_SOCKET_PATH: usize = 103;

const SOCKET: &str = "server.sock";
const LOCK: &str = "server.lock";
/// The file in the preferred folder that names the folder the socket is in, where its path is too long for one.
const PLACE: &str = "socket-folder";

/// Where a server of one data folder listens: a folder only its user may enter, holding the socket and the lock that
/// makes the server the only one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    preferred: PathBuf,
    /// Where the socket goes instead when its path in `preferred` would be too long.
    short: Option<Short>,
}

/// The folders for a socket whose own folder has too long a path.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Short {
    /// Beside which a folder of a random name is taken when someone else made this one.
    fallback: PathBuf,
    /// Taken before `fallback`.
    runtime: Option<PathBuf>,
}

impl Endpoint {
    /// The endpoint in `preferred`, or in `fallback` when a socket there would be longer than macOS allows.
    pub fn new(preferred: &Path, fallback: &Path) -> Endpoint {
        let short = (!fits(preferred)).then(|| Short {
            fallback: fallback.to_path_buf(),
            runtime: None,
        });
        Endpoint {
            preferred: preferred.to_path_buf(),
            short,
        }
    }

    /// Where the server of the data folder `data` listens: `server` in it, or, when that path is too long for a socket,
    /// a folder in the user's temporary one.
    pub fn of_data(data: &Path) -> Endpoint {
        Endpoint::new(
            &data.join("server"),
            &sandbox::user_temp_dir().join(Endpoint::fallback_name(data)),
        )
    }

    /// The name of the folder that stands in for the one in `data`. Self-tests run apps of several homes at once, so it
    /// names the data folder it stands for.
    pub fn fallback_name(data: &Path) -> String {
        let mut hasher = std::hash::DefaultHasher::new();
        std::hash::Hash::hash(data, &mut hasher);
        // The data folder's hash, not the bundle id, keeps the name short enough for a socket below `/var/folders`.
        let hash = std::hash::Hasher::finish(&hasher) >> 16;
        format!("{}{hash:012x}", sandbox::SERVER_FALLBACK_PREFIX)
    }

    /// The endpoint with `runtime` taken before the fallback, a folder in one only the user may enter, such as
    /// `$XDG_RUNTIME_DIR`.
    #[must_use]
    pub fn with_runtime(mut self, runtime: Option<PathBuf>) -> Endpoint {
        if let Some(short) = &mut self.short {
            short.runtime = runtime;
        }
        self
    }

    /// The folder the server's socket is in, as the server that listens or listened last said.
    pub fn dir(&self) -> PathBuf {
        match &self.short {
            None => self.preferred.clone(),
            Some(short) => self.recorded().unwrap_or_else(|| short.fallback.clone()),
        }
    }

    pub fn socket(&self) -> PathBuf {
        self.dir().join(SOCKET)
    }

    /// Listens, unless another server holds the lock, which fails with [`io::ErrorKind::AddrInUse`]; a socket a
    /// crashed server left behind is replaced only after the lock is taken, so a second server never removes the
    /// first one's socket.
    pub fn listen(&self) -> io::Result<Listening> {
        std::fs::create_dir_all(&self.preferred)?;
        std::fs::set_permissions(&self.preferred, Permissions::from_mode(0o700))?;
        let lock = lock(&self.preferred)?;
        let Some(short) = &self.short else {
            let socket = self.preferred.join(SOCKET);
            return Ok(Listening {
                listener: bind(&socket)?,
                sockets: vec![socket],
                _folder: None,
                _locks: vec![lock],
            });
        };
        let mut locks = vec![lock];
        // A server of an older version knows only the fallback's lock and socket, and so do its clients.
        let older = own(&short.fallback);
        if older {
            locks.push(self::lock(&short.fallback)?);
        }
        let mut folder = None;
        let dir = match &short.runtime {
            Some(runtime) if fits(runtime) && runtime.parent().is_some_and(is_own) && own(runtime) => runtime.clone(),
            _ if older => short.fallback.clone(),
            _ => folder.insert(beside(&short.fallback)?).path().to_path_buf(),
        };
        let socket = dir.join(SOCKET);
        let mut listening = Listening {
            listener: bind(&socket)?,
            sockets: vec![socket.clone()],
            _folder: folder,
            _locks: locks,
        };
        if older && dir != short.fallback {
            let link = short.fallback.join(SOCKET);
            remove_socket(&link)?;
            std::os::unix::fs::symlink(&socket, &link)?;
            listening.sockets.push(link);
        }
        self.record(&dir)?;
        Ok(listening)
    }

    /// Connects to the server and checks that it runs as this user.
    pub fn connect(&self) -> io::Result<UnixStream> {
        let Some(short) = &self.short else {
            return connect_in(&self.preferred);
        };
        let recorded = self.recorded().filter(|dir| *dir != short.fallback);
        let Some(recorded) = recorded else {
            return connect_in(&short.fallback);
        };
        // A server of an older version listens in the fallback without saying so, so the record may name one that is gone.
        connect_in(&recorded).or_else(|error| connect_in(&short.fallback).map_err(|_| error))
    }

    /// The folder the last server to listen put its socket in.
    fn recorded(&self) -> Option<PathBuf> {
        let place = self.preferred.join(PLACE);
        let named = ide_core::diag::unless_missing("server socket", &place, std::fs::read(&place))?;
        let dir = PathBuf::from(std::ffi::OsString::from_vec(named));
        (dir.is_absolute() && fits(&dir)).then_some(dir)
    }

    /// Names `dir` as the socket's folder; only the holder of the lock in the preferred folder writes it.
    fn record(&self, dir: &Path) -> io::Result<()> {
        let new = self.preferred.join(format!("{PLACE}.new"));
        std::fs::write(&new, dir.as_os_str().as_bytes())?;
        std::fs::set_permissions(&new, Permissions::from_mode(0o600))?;
        std::fs::rename(&new, self.preferred.join(PLACE))
    }
}

/// Whether the path of a socket in `dir` is short enough.
fn fits(dir: &Path) -> bool {
    dir.join(SOCKET).as_os_str().len() <= MAX_SOCKET_PATH
}

/// Takes the lock in `dir`, which fails with [`io::ErrorKind::AddrInUse`] while another server holds it.
fn lock(dir: &Path) -> io::Result<File> {
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(dir.join(LOCK))?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(std::fs::TryLockError::WouldBlock) => Err(io::Error::new(io::ErrorKind::AddrInUse, "another server runs")),
        Err(std::fs::TryLockError::Error(error)) => Err(error),
    }
}

/// Makes `dir` a folder only this user may enter; false where it is none to use, as when someone else made it first.
fn own(dir: &Path) -> bool {
    match DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => true,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            is_own(dir) && std::fs::set_permissions(dir, Permissions::from_mode(0o700)).is_ok()
        }
        Err(_) => false,
    }
}

/// Whether `dir` is a folder of this user, not a link to one, into which nobody else may put anything.
fn is_own(dir: &Path) -> bool {
    std::fs::symlink_metadata(dir).is_ok_and(|meta| {
        meta.is_dir() && meta.uid() == rustix::process::geteuid().as_raw() && meta.mode() & 0o022 == 0
    })
}

/// A new folder beside `taken`, which someone else made, named as that one with a random end.
fn beside(taken: &Path) -> io::Result<PrivateDir> {
    let parent = taken.parent().unwrap_or(Path::new("/"));
    let name = taken.file_name().unwrap_or_default().to_string_lossy();
    let name = name.rsplit_once('-').map_or(&*name, |(name, _)| name);
    let folder = PrivateDir::new_in(parent, name)?;
    if fits(folder.path()) {
        return Ok(folder);
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidFilename,
        "no folder is short enough for the server's socket",
    ))
}

/// Listens at `socket`, replacing what a crashed server left there; for the holder of the folder's lock.
fn bind(socket: &Path) -> io::Result<UnixListener> {
    remove_socket(socket)?;
    let listener = UnixListener::bind(socket)?;
    std::fs::set_permissions(socket, Permissions::from_mode(0o600))?;
    Ok(listener)
}

/// Removes the socket at `path` or the link to one.
fn remove_socket(path: &Path) -> io::Result<()> {
    let found = std::fs::symlink_metadata(path).map(|meta| meta.file_type());
    if found.is_ok_and(|found| found.is_socket() || found.is_symlink()) {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

fn connect_in(dir: &Path) -> io::Result<UnixStream> {
    let stream = UnixStream::connect(dir.join(SOCKET))?;
    if !crate::same_user(&stream)? {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the server runs as another user",
        ));
    }
    Ok(stream)
}

/// A listening server, which holds the lock as long as it lives.
#[derive(Debug)]
pub struct Listening {
    pub listener: UnixListener,
    /// The socket and, where an older version looks for it elsewhere, the link to it there.
    sockets: Vec<PathBuf>,
    _folder: Option<PrivateDir>,
    _locks: Vec<File>,
}

impl Drop for Listening {
    fn drop(&mut self) {
        for socket in &self.sockets {
            let _ = std::fs::remove_file(socket);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint() -> (ide_core::testing::Scratch, Endpoint) {
        let dir = ide_core::testing::Scratch::new("wire-endpoint");
        let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        (dir, endpoint)
    }

    #[test]
    fn a_second_server_is_refused_and_leaves_the_first_socket() {
        let (_dir, endpoint) = endpoint();
        let first = endpoint.listen().unwrap();
        let second = endpoint.listen().unwrap_err();
        assert_eq!(second.kind(), io::ErrorKind::AddrInUse);
        assert!(endpoint.connect().is_ok());
        drop(first);
        assert!(!endpoint.socket().exists());
    }

    #[test]
    fn only_the_user_may_enter_the_folder_or_use_the_socket() {
        let (_dir, endpoint) = endpoint();
        let _listening = endpoint.listen().unwrap();
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&endpoint.dir()), 0o700);
        assert_eq!(mode(&endpoint.socket()), 0o600);
    }

    #[test]
    fn a_socket_left_by_a_crash_is_replaced() {
        let (_dir, endpoint) = endpoint();
        std::fs::create_dir_all(endpoint.dir()).unwrap();
        let stale = UnixListener::bind(endpoint.socket()).unwrap();
        drop(stale);
        let _listening = endpoint.listen().unwrap();
        assert!(endpoint.connect().is_ok());
    }

    #[test]
    fn a_path_too_long_for_a_socket_falls_back() {
        let dir = ide_core::testing::Scratch::new("wire-long");
        let long = dir.path().join("x".repeat(120));
        let endpoint = Endpoint::new(&long, &dir.path().join("f"));
        assert_eq!(endpoint.dir(), dir.path().join("f"));
        let listening = endpoint.listen().unwrap();
        assert!(dir.path().join("f").join(SOCKET).exists());
        assert!(endpoint.connect().is_ok());
        drop(listening);
        assert!(endpoint.connect().is_err());
    }

    /// The folders of a server whose data folder has too long a path, in one short enough for sockets.
    struct Places {
        dir: PrivateDir,
        long: PathBuf,
        fallback: PathBuf,
    }

    impl Places {
        fn new(name: &str) -> Places {
            let dir = PrivateDir::new_in(Path::new("/tmp"), name).unwrap();
            let (long, fallback) = (dir.path().join("x".repeat(120)), dir.path().join("f"));
            Places { dir, long, fallback }
        }

        fn endpoint(&self) -> Endpoint {
            Endpoint::new(&self.long, &self.fallback)
        }

        /// The endpoint as a version before knew it, with nothing but the fallback.
        fn older(&self) -> Endpoint {
            Endpoint::new(&self.fallback, &self.fallback)
        }

        fn runtime(&self) -> PathBuf {
            let parent = self.dir.path().join("r");
            let _ = DirBuilder::new().mode(0o700).create(&parent);
            parent.join("s")
        }
    }

    #[test]
    fn a_folder_someone_else_may_write_or_links_elsewhere_is_stepped_aside_for() {
        let open: fn(&Places) = |places| {
            std::fs::create_dir(&places.fallback).unwrap();
            std::fs::set_permissions(&places.fallback, Permissions::from_mode(0o777)).unwrap();
        };
        let linked: fn(&Places) = |places| {
            let elsewhere = places.dir.path().join("elsewhere");
            std::fs::create_dir(&elsewhere).unwrap();
            std::os::unix::fs::symlink(&elsewhere, &places.fallback).unwrap();
        };
        for (name, plant) in [("w-open", open), ("w-link", linked)] {
            let places = Places::new(name);
            plant(&places);
            let endpoint = places.endpoint();
            let listening = endpoint.listen().unwrap();
            let dir = endpoint.dir();
            assert_ne!(dir, places.fallback, "{name}");
            assert!(is_own(&dir), "{name}");
            assert!(!places.fallback.join(SOCKET).exists(), "nothing of ours is left there");
            assert!(places.endpoint().connect().is_ok(), "a client finds it, {name}");
            let second = places.endpoint().listen().unwrap_err();
            assert_eq!(second.kind(), io::ErrorKind::AddrInUse, "{name}");
            drop(listening);
            assert!(!dir.exists(), "the folder goes with the server, {name}");
        }
    }

    #[test]
    fn the_runtime_folder_holds_the_socket_and_clients_of_both_versions_find_it() {
        let places = Places::new("wire-runtime");
        let runtime = places.runtime();
        let endpoint = places.endpoint().with_runtime(Some(runtime.clone()));
        let listening = endpoint.listen().unwrap();
        assert!(runtime.join(SOCKET).exists());
        assert!(
            places.endpoint().connect().is_ok(),
            "a client that does not know the runtime folder"
        );
        assert!(places.older().connect().is_ok(), "and one of a version before");
        assert_eq!(
            places.older().listen().unwrap_err().kind(),
            io::ErrorKind::AddrInUse,
            "a server of the version before stays out"
        );
        drop(listening);
        assert!(std::fs::symlink_metadata(places.fallback.join(SOCKET)).is_err());
    }

    #[test]
    fn a_server_of_a_version_before_is_found_and_keeps_the_place() {
        let places = Places::new("wire-older");
        drop(places.endpoint().with_runtime(Some(places.runtime())).listen().unwrap());
        let _older = places.older().listen().unwrap();
        assert!(
            places.endpoint().connect().is_ok(),
            "although the last newer server named another folder"
        );
        assert_eq!(places.endpoint().listen().unwrap_err().kind(), io::ErrorKind::AddrInUse);
    }

    #[test]
    fn a_runtime_folder_others_may_write_is_not_taken() {
        let places = Places::new("wire-runtime-open");
        let runtime = places.runtime();
        let parent = runtime.parent().unwrap();
        std::fs::set_permissions(parent, Permissions::from_mode(0o777)).unwrap();
        let endpoint = places.endpoint().with_runtime(Some(runtime.clone()));
        let _listening = endpoint.listen().unwrap();
        assert!(!runtime.exists());
        assert_eq!(endpoint.dir(), places.fallback);
    }
}
