//! What a rewind of the conversation keeps of the thread before it (I6).

use ide_thread::Thread;

/// What the thread was before a rewind, to go back to when the agent refuses it.
pub struct Fork {
    /// The session the rewind branches off.
    pub session: String,
    /// Where it branches, when the prompt was not the first; a first prompt starts a new session instead.
    pub rewind: Option<ide_thread::Rewind>,
    /// The whole thread before the rewind.
    pub before: Thread,
    /// Whether a prompt went out on the rewound session; once a second one does, the agent has accepted the rewind.
    pub prompted: bool,
    /// The history entry that keeps the session as it was before the rewind.
    pub kept_entry: Option<ide_thread::ThreadId>,
}
