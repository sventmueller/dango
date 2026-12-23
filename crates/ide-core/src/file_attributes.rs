//! What a file carries beside its content and its permissions, such as Finder tags, an access control list and the mark
//! of a download, for a file that takes its place.

use std::fs::File;
use std::io;

/// Gives `new`, still empty and about to take the place of `old`, what `old` carries: extended attributes, the access
/// control list and on Apple's systems the file flags, but no lock against changes. Its permissions and times may
/// become those of `old` as well. An error says that something is missing, as on a file system that keeps no attributes.
pub fn copy(old: &File, new: &File) -> io::Result<()> {
    system::copy(old, new)
}

/// Gives `to` the access control list of `from`, or none where that has none, which frees a file whose own list keeps
/// it from being deleted.
pub fn copy_access(from: &File, to: &File) -> io::Result<()> {
    system::copy_access(from, to)
}

#[cfg(target_vendor = "apple")]
#[expect(
    unsafe_code,
    reason = "copies attributes and access control lists through libc's fcopyfile"
)]
mod system {
    use std::fs::File;
    use std::io;
    use std::os::darwin::fs::MetadataExt;
    use std::os::fd::AsRawFd;

    /// The flags that keep a file from being written, renamed or deleted, by its owner or by the system.
    const LOCKS: u32 = libc::UF_IMMUTABLE | libc::UF_APPEND | libc::SF_IMMUTABLE | libc::SF_APPEND;

    pub(super) fn copy(old: &File, new: &File) -> io::Result<()> {
        let locked = old.metadata()?.st_flags() & LOCKS != 0;
        // With its flags, a locked file would hand on the lock before the new one is written and in place.
        let what = if locked {
            libc::COPYFILE_ACL | libc::COPYFILE_XATTR
        } else {
            libc::COPYFILE_METADATA
        };
        copyfile(old, new, what)
    }

    pub(super) fn copy_access(from: &File, to: &File) -> io::Result<()> {
        copyfile(from, to, libc::COPYFILE_ACL)
    }

    fn copyfile(from: &File, to: &File, what: libc::copyfile_flags_t) -> io::Result<()> {
        // SAFETY: Both descriptors stay open through the borrows, and fcopyfile(3) allows a null state.
        let done = unsafe { libc::fcopyfile(from.as_raw_fd(), to.as_raw_fd(), std::ptr::null_mut(), what) };
        if done == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

#[cfg(not(target_vendor = "apple"))]
mod system {
    use std::fs::File;
    use std::io;

    use rustix::fs::{XattrFlags, fgetxattr, flistxattr, fsetxattr};

    /// The access control list as the kernel shows it among the attributes.
    const ACCESS: &[u8] = b"system.posix_acl_access";
    /// The most bytes the kernel hands out for the names of a file's attributes, and for the value of one.
    const MOST: usize = 64 * 1024;

    pub(super) fn copy(old: &File, new: &File) -> io::Result<()> {
        let mut names = vec![0u8; MOST];
        let length = match flistxattr(old, &mut names[..]) {
            Err(rustix::io::Errno::NOTSUP) => return Ok(()),
            length => length?,
        };
        let mut value = vec![0u8; MOST];
        let mut failed = None;
        let names = names.get(..length).unwrap_or_default().split(|byte| *byte == 0);
        for name in names.filter(|name| name.starts_with(b"user.") || *name == ACCESS) {
            let copied = fgetxattr(old, name, &mut value[..]).and_then(|length| {
                let value = value.get(..length).unwrap_or_default();
                fsetxattr(new, name, value, XattrFlags::empty())
            });
            failed = failed.or(copied.err());
        }
        failed.map_or(Ok(()), |error| Err(error.into()))
    }

    /// Whether a file may be deleted is up to its folder here, whatever its own list says.
    #[expect(clippy::unnecessary_wraps, reason = "the other system's may fail")]
    pub(super) fn copy_access(_: &File, _: &File) -> io::Result<()> {
        Ok(())
    }
}
