//! What joined the messages after the first released folder, and why a peer of a release without it is not harmed.

use ide_wire::capability::CI;

/// Why a field or variant may be sent although a released peer does not know it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tie {
    /// Only a peer that names this capability gets it.
    Guarded(&'static str),
    /// A peer that skips it, or keeps it as something unknown, loses nothing it needs.
    Skippable,
}

/// Each new field or variant by its type and its name as `shape.json` has them, and each further type of a field's values
/// as `name: type`.
pub(crate) const ADDED: &[(&str, &str, Tie)] = &[
    // An older server takes Forgejo and Gitea for GitHub: its requests go to the same host, which refuses what it lacks.
    ("Forge", "kind", Tie::Skippable),
    ("enum Call", "host_rules", Tie::Guarded(CI)),
    ("host_rules", "entries", Tie::Guarded(CI)),
    ("host_rules", "revision", Tie::Guarded(CI)),
];
