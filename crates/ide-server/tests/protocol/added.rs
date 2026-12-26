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
    // An older server sends its plain stream; a client asks for frames only where the server names `frames`.
    ("terminal/attach", "frames", Tie::Skippable),
    ("Frames", "history_bytes", Tie::Skippable),
    // An older server listens in the tailnet alone, as before the setting.
    ("NetworkSettings", "local_network", Tie::Skippable),
    ("Snapshot", "types", Tie::Skippable),
    // An iPhone sends these two, and what they hold, only where the snapshot names `types`.
    ("enum Action", "type_keys", Tie::Skippable),
    ("enum Action", "type_text", Tie::Skippable),
    ("Action.type_keys", "keys", Tie::Skippable),
    ("Action.type_keys", "running", Tie::Skippable),
    ("Action.type_keys", "session", Tie::Skippable),
    ("Action.type_text", "enter", Tie::Skippable),
    ("Action.type_text", "running", Tie::Skippable),
    ("Action.type_text", "session", Tie::Skippable),
    ("Action.type_text", "text", Tie::Skippable),
    ("enum TypedKey", "back_tab", Tie::Skippable),
    ("enum TypedKey", "down", Tie::Skippable),
    ("enum TypedKey", "enter", Tie::Skippable),
    ("enum TypedKey", "escape", Tie::Skippable),
    ("enum TypedKey", "left", Tie::Skippable),
    ("enum TypedKey", "new_line", Tie::Skippable),
    ("enum TypedKey", "right", Tie::Skippable),
    ("enum TypedKey", "tab", Tie::Skippable),
    ("enum TypedKey", "up", Tie::Skippable),
    ("ToolCall", "pictures", Tie::Skippable),
    ("Picture", "data", Tie::Skippable),
    ("Picture", "media_type", Tie::Skippable),
    ("Line", "pictures", Tie::Skippable),
    ("Line", "below", Tie::Skippable),
    ("Pictured", "entry", Tie::Skippable),
    ("Pictured", "pictures", Tie::Skippable),
    // An iPhone asks for a picture only where a line counts some, and gets one only then.
    ("enum Want", "picture", Tie::Skippable),
    ("Want.picture", "entry", Tie::Skippable),
    ("Want.picture", "index", Tie::Skippable),
    ("Want.picture", "session", Tie::Skippable),
    ("enum Detail", "picture", Tie::Skippable),
    ("CiRun", "jobs_reason", Tie::Skippable),
    // An older client says of either that a log could not be read.
    ("RestoreProblem", "newer", Tie::Skippable),
    ("RestoreProblem", "file", Tie::Skippable),
    ("UnreadFile", "name", Tie::Skippable),
    ("UnreadFile", "aside", Tie::Skippable),
    // An older client gives no answer, and the server goes by the unsaved files it reported.
    ("enum WindowEvent", "unsaved", Tie::Skippable),
    ("unsaved", "path", Tie::Skippable),
];
