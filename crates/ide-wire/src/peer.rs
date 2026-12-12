use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;

/// Whether the process at the other end of `stream` runs as the same user as this one (E293).
pub fn same_user(stream: &UnixStream) -> io::Result<bool> {
    // SAFETY: `getuid` has no preconditions and cannot fail.
    let mine = unsafe { libc::getuid() };
    Ok(peer_uid(stream)? == mine)
}

#[cfg(target_vendor = "apple")]
fn peer_uid(stream: &UnixStream) -> io::Result<libc::uid_t> {
    let mut uid: libc::uid_t = 0;
    let mut gid: libc::gid_t = 0;
    // SAFETY: The descriptor is an open socket for the call, and both pointers point at live locals of the right type.
    let result = unsafe { libc::getpeereid(stream.as_raw_fd(), &raw mut uid, &raw mut gid) };
    if result == 0 {
        Ok(uid)
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(target_vendor = "apple"))]
fn peer_uid(stream: &UnixStream) -> io::Result<libc::uid_t> {
    let mut credentials = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut length = libc::socklen_t::try_from(std::mem::size_of::<libc::ucred>()).map_err(io::Error::other)?;
    // SAFETY: The descriptor is an open socket for the call; the buffer is a live `ucred` and `length` holds its size,
    // which is what `SO_PEERCRED` writes.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut credentials).cast(),
            &raw mut length,
        )
    };
    if result == 0 {
        Ok(credentials.uid)
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pair_of_this_process_is_the_same_user() {
        let (a, b) = UnixStream::pair().unwrap();
        assert!(same_user(&a).unwrap());
        assert!(same_user(&b).unwrap());
    }
}
