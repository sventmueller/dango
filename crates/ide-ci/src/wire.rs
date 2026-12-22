//! What a client asks the add-on `ci` of a server (`ide_wire::capability::CI`), which reads the CI of its folders for the
//! factory and the phone.

use serde::{Deserialize, Serialize};

/// What a client tells the add-on `ci` of a server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Call {
    /// The user's host rules at the client's revision; an older revision than the last is ignored. Answers nothing.
    HostRules {
        /// Rises with every change the client sends.
        revision: u64,
        /// The rules as [`crate::HostRule::entry`] writes them.
        entries: Vec<String>,
    },
}
