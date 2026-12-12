use std::fs::{File, Permissions};
use std::io;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

/// The longest path of a Unix socket on macOS, without the final NUL.
pub const MAX_SOCKET_PATH: usize = 103;

const SOCKET: &str = "server.sock";
const LOCK: &str = "server.lock";

/// Where a server of one data folder listens: a folder only its user may enter, holding the socket and the lock that
/// makes the server the only one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    dir: PathBuf,
}

impl Endpoint {
    /// The endpoint in `preferred`, or in `fallback` when a socket there would be longer than macOS allows.
    pub fn new(preferred: &Path, fallback: &Path) -> Endpoint {
        let dir = if preferred.join(SOCKET).as_os_str().len() <= MAX_SOCKET_PATH {
            preferred
        } else {
            fallback
        };
        Endpoint { dir: dir.to_path_buf() }
    }

    /// The folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The socket's path.
    pub fn socket(&self) -> PathBuf {
        self.dir.join(SOCKET)
    }

    /// Listens, unless another server holds the lock, which fails with [`io::ErrorKind::AddrInUse`]; a socket a
    /// crashed server left behind is replaced only after the lock is taken, so a second server never removes the
    /// first one's socket.
    pub fn listen(&self) -> io::Result<Listening> {
        std::fs::create_dir_all(&self.dir)?;
        std::fs::set_permissions(&self.dir, Permissions::from_mode(0o700))?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.dir.join(LOCK))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err(io::Error::new(io::ErrorKind::AddrInUse, "another server runs"));
            }
            Err(std::fs::TryLockError::Error(error)) => return Err(error),
        }
        let socket = self.socket();
        if std::fs::symlink_metadata(&socket).is_ok_and(|meta| meta.file_type().is_socket()) {
            std::fs::remove_file(&socket)?;
        }
        let listener = UnixListener::bind(&socket)?;
        std::fs::set_permissions(&socket, Permissions::from_mode(0o600))?;
        Ok(Listening {
            listener,
            _lock: lock,
            socket,
        })
    }

    /// Connects to the server and checks that it runs as this user.
    pub fn connect(&self) -> io::Result<UnixStream> {
        let stream = UnixStream::connect(self.socket())?;
        if !crate::same_user(&stream)? {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the server runs as another user",
            ));
        }
        Ok(stream)
    }
}

/// A listening server, which holds the lock as long as it lives.
#[derive(Debug)]
pub struct Listening {
    pub listener: UnixListener,
    _lock: File,
    socket: PathBuf,
}

impl Drop for Listening {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket);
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
        assert_eq!(mode(endpoint.dir()), 0o700);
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
    }
}
