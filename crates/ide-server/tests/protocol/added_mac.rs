//! What 6.9 added for the use of other apps by agents.

use ide_wire::capability::MAC_CONTROL;

use crate::added::Tie;

pub(super) const ADDED: &[(&str, &str, Tie)] = &[
    ("enum Call", "mac_control", Tie::Guarded(MAC_CONTROL)),
    ("enum Call", "use_mac", Tie::Guarded(MAC_CONTROL)),
    ("enum Call", "ask_right", Tie::Guarded(MAC_CONTROL)),
    ("enum Call", "forget_app", Tie::Guarded(MAC_CONTROL)),
    ("use_mac", "on", Tie::Guarded(MAC_CONTROL)),
    ("ask_right", "right", Tie::Guarded(MAC_CONTROL)),
    ("forget_app", "project", Tie::Guarded(MAC_CONTROL)),
    ("forget_app", "app", Tie::Guarded(MAC_CONTROL)),
    ("enum Event", "mac_control_changed", Tie::Guarded(MAC_CONTROL)),
    ("MacControl", "on", Tie::Guarded(MAC_CONTROL)),
    ("MacControl", "rights", Tie::Guarded(MAC_CONTROL)),
    ("MacControl", "problem", Tie::Guarded(MAC_CONTROL)),
    ("MacControl", "allowed", Tie::Guarded(MAC_CONTROL)),
    ("MacControl", "steps", Tie::Guarded(MAC_CONTROL)),
    ("Rights", "accessibility", Tie::Guarded(MAC_CONTROL)),
    ("Rights", "screen", Tie::Guarded(MAC_CONTROL)),
    ("Allowed", "project", Tie::Guarded(MAC_CONTROL)),
    ("Allowed", "app", Tie::Guarded(MAC_CONTROL)),
    ("Allowed", "name", Tie::Guarded(MAC_CONTROL)),
    ("MacStep", "at", Tie::Guarded(MAC_CONTROL)),
    ("MacStep", "agent", Tie::Guarded(MAC_CONTROL)),
    ("MacStep", "app", Tie::Guarded(MAC_CONTROL)),
    ("MacStep", "what", Tie::Guarded(MAC_CONTROL)),
    ("enum Right", "accessibility", Tie::Guarded(MAC_CONTROL)),
    ("enum Right", "screen", Tie::Guarded(MAC_CONTROL)),
    ("enum Right", "unknown", Tie::Guarded(MAC_CONTROL)),
    ("enum What", "looked", Tie::Guarded(MAC_CONTROL)),
    ("enum What", "clicked", Tie::Guarded(MAC_CONTROL)),
    ("enum What", "typed", Tie::Guarded(MAC_CONTROL)),
    ("enum What", "pressed", Tie::Guarded(MAC_CONTROL)),
    ("enum What", "scrolled", Tie::Guarded(MAC_CONTROL)),
    ("enum What", "dragged", Tie::Guarded(MAC_CONTROL)),
    ("enum What", "stopped", Tie::Guarded(MAC_CONTROL)),
    ("enum What", "unknown", Tie::Guarded(MAC_CONTROL)),
];
