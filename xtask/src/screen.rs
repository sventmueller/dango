//! Whether the login session's screen is locked, which the window self-tests cannot work behind.

use std::process::Command;

use crate::{Shell, System};

/// Whether `ioreg -n Root -d1 -a` says the login session's screen is locked.
pub(crate) fn screen_locked(plist: &str) -> bool {
    plist
        .split_once("<key>CGSSessionScreenIsLocked</key>")
        .is_some_and(|(_, rest)| rest.trim_start().starts_with("<true/>"))
}

/// Whether the login session's screen is locked now; false where `ioreg` cannot tell.
pub(crate) fn locked_now() -> bool {
    locked(&mut System).unwrap_or(false)
}

pub(crate) fn locked(sh: &mut dyn Shell) -> Result<bool, String> {
    let session = sh.stdout(Command::new("ioreg").args(["-n", "Root", "-d1", "-a"]))?;
    Ok(screen_locked(&session))
}
