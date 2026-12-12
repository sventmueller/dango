//! Landlock's scopes for a sandboxed program under Linux (kernel 6.12, Landlock ABI 6): it reaches no abstract Unix
//! socket and signals no process that runs outside its sandbox. Bubblewrap's network namespace shuts abstract sockets
//! only with the network off; these hold with it on too. On an older kernel the sandbox runs without them.

use std::io;

/// `LANDLOCK_CREATE_RULESET_VERSION`: asks for the ABI the kernel speaks instead of creating a ruleset.
const ABI_VERSION: libc::c_uint = 1;
/// The first ABI with scopes.
const SCOPES_ABI: libc::c_long = 6;
/// `LANDLOCK_SCOPE_ABSTRACT_UNIX_SOCKET | LANDLOCK_SCOPE_SIGNAL`.
const SCOPES: u64 = 0b11;

/// `struct landlock_ruleset_attr` of ABI 6.
#[repr(C)]
struct RulesetAttr {
    handled_access_fs: u64,
    handled_access_net: u64,
    scoped: u64,
}

/// Whether the kernel has the scopes.
pub(super) fn available() -> bool {
    // SAFETY: With a null attribute, size 0 and the version flag the call only returns the ABI and reads no memory.
    let abi = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            std::ptr::null::<RulesetAttr>(),
            0usize,
            ABI_VERSION,
        )
    };
    abi >= SCOPES_ABI
}

/// Puts the calling process and what it starts under the scopes; runs between `fork` and `exec`, so it only makes
/// system calls and allocates nothing.
pub(super) fn restrict() -> io::Result<()> {
    let attr = RulesetAttr {
        handled_access_fs: 0,
        handled_access_net: 0,
        scoped: SCOPES,
    };
    // SAFETY: `attr` lives across the call and the size given is its own.
    let ruleset = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            &raw const attr,
            std::mem::size_of::<RulesetAttr>(),
            0 as libc::c_uint,
        )
    };
    if ruleset < 0 {
        return Err(io::Error::last_os_error());
    }
    let Ok(fd) = libc::c_int::try_from(ruleset) else {
        return Err(io::Error::other("landlock ruleset descriptor out of range"));
    };
    // SAFETY: Plain flag calls on this process and on the descriptor it just got, which is closed only here.
    let failed = unsafe {
        libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0
            || libc::syscall(libc::SYS_landlock_restrict_self, fd, 0 as libc::c_uint) != 0
    };
    let error = io::Error::last_os_error();
    // SAFETY: The descriptor came from the ruleset call above and nothing else holds it.
    unsafe { libc::close(fd) };
    if failed { Err(error) } else { Ok(()) }
}
