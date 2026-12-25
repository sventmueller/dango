//! The self-test's hooks of `asked.rs`.

use super::*;

/// Installs the slot's missing server, as the status bar's button does, for the self-test.
pub(crate) fn install_now(slot: &Slot) {
    install(&crate::host::state(), None, slot);
}

/// Whether the license of `tool` is accepted, asking as the button that installs it does, but installing nothing.
pub fn accepts_license(tool: Tool) -> bool {
    licensed(None, Install::Tool(tool))
}
