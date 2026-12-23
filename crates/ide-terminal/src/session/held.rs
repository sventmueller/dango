//! What a session holds, for the app's account of its memory (E315).

use std::sync::Arc;

use crate::session::Session;

impl Session {
    /// What reads the bytes of the history, to run off the main thread: it waits for the screen's lock, which the
    /// reader thread holds while it parses a batch or packs the history.
    pub fn history_bytes(&self) -> impl FnOnce() -> usize + Send + use<> {
        let shared = Arc::clone(&self.shared);
        move || shared.own.lock().terminal.history_bytes()
    }
}
