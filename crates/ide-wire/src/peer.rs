use std::io;
use std::os::unix::net::UnixStream;

/// Whether the process at the other end of `stream` runs as the same user as this one.
pub fn same_user(stream: &UnixStream) -> io::Result<bool> {
    let mine = rustix::process::getuid().as_raw();
    Ok(peer_uid(stream)? == mine)
}

#[cfg(target_vendor = "apple")]
fn peer_uid(stream: &UnixStream) -> io::Result<libc::uid_t> {
    let nobody = libc::xucred {
        cr_version: 0,
        cr_uid: libc::uid_t::MAX,
        cr_ngroups: 0,
        cr_groups: [0; 16],
    };
    let peer = local_option(stream, libc::LOCAL_PEERCRED, nobody)?;
    if peer.cr_version == libc::XUCRED_VERSION {
        Ok(peer.cr_uid)
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}

/// The socket's local option `name`, read over `value`, whose type has to be the option's: a plain C structure or
/// number.
#[cfg(target_vendor = "apple")]
fn local_option<T: Copy>(stream: &UnixStream, name: libc::c_int, mut value: T) -> io::Result<T> {
    use std::os::fd::AsRawFd;
    let mut size = libc::socklen_t::try_from(size_of::<T>()).map_err(io::Error::other)?;
    // SAFETY: The descriptor is an open socket for the call, and both pointers point at live locals, of which `size`
    // says how many bytes the first takes; every bit pattern is a value of the two types this is used with.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_LOCAL,
            name,
            (&raw mut value).cast(),
            &raw mut size,
        )
    };
    if result == 0 {
        Ok(value)
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(target_vendor = "apple"))]
fn peer_uid(stream: &UnixStream) -> io::Result<libc::uid_t> {
    Ok(rustix::net::sockopt::socket_peercred(stream)?.uid.as_raw())
}

/// The number of the process at the other end of `stream`.
#[cfg(target_vendor = "apple")]
pub fn peer_pid(stream: &UnixStream) -> io::Result<u32> {
    let pid: libc::pid_t = local_option(stream, libc::LOCAL_PEERPID, 0)?;
    u32::try_from(pid).map_err(io::Error::other)
}

/// The number of the process at the other end of `stream`.
#[cfg(not(target_vendor = "apple"))]
pub fn peer_pid(stream: &UnixStream) -> io::Result<u32> {
    let pid = rustix::net::sockopt::socket_peercred(stream)?.pid;
    u32::try_from(pid.as_raw_nonzero().get()).map_err(io::Error::other)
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

    #[test]
    fn a_pair_of_this_process_names_it() {
        let (a, _b) = UnixStream::pair().unwrap();
        assert_eq!(peer_pid(&a).unwrap(), std::process::id());
    }
}
