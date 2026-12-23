//! The agents the app installed and the ACP registry as the user last fetched it, both as they lie on the disk.

use std::time::SystemTime;

use ide_acp::{Installs, Register};

/// The agents the app installed, in its data folder or, in the self-test, the folder it chose.
pub fn installs() -> Installs {
    #[cfg(feature = "selftest")]
    if let Some(root) = crate::stand_in::test_installs() {
        return Installs::new(root);
    }
    Installs::new(Installs::default_root())
}

/// The registry as last fetched on the user's request, and when.
pub fn cached_register() -> Option<(Register, SystemTime)> {
    #[cfg(feature = "selftest")]
    if let Some(register) = crate::stand_in::test_register() {
        return Some((register, SystemTime::now()));
    }
    Register::cached()
}
