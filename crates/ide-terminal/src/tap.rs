//! A copy of the program's output as it came from the PTY, for a server that relays it to attached clients (E290).

use std::sync::Arc;

/// Hears every batch of the program's raw output on the reader thread, before the emulator parses it; it must not
/// block.
#[derive(Clone)]
pub struct Tap(Arc<Hear>);

type Hear = dyn Fn(&[u8]) + Send + Sync;

impl Tap {
    pub fn new(hear: impl Fn(&[u8]) + Send + Sync + 'static) -> Tap {
        Tap(Arc::new(hear))
    }

    pub(crate) fn hear(&self, bytes: &[u8]) {
        (self.0)(bytes);
    }
}

impl std::fmt::Debug for Tap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Tap")
    }
}

/// What a terminal whose program runs elsewhere, in the server, knows of that program: the view's own PTY only holds
/// the program that joins it to the server, so the session asks this instead of its PTY.
pub trait Front: Send + Sync {
    fn foreground(&self) -> crate::Foreground;
    fn reads_password(&self) -> bool;
    /// The process number of the program where it runs, when that is this machine and known.
    fn pid(&self) -> Option<u32> {
        None
    }

    /// The name of the program where it runs, which the activity shows in place of the program that relays it.
    fn label(&self) -> Option<String> {
        None
    }

    /// Ends the program where it runs, as stopping the session's process does.
    fn stop(&self) {}
}

/// The [`Front`] of a session whose program runs in the server.
#[derive(Clone)]
pub struct Relayed(pub Arc<dyn Front>);

impl std::fmt::Debug for Relayed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Relayed")
    }
}
