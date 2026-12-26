//! The last lines of one of the server's terminals, as the iPhone reads them.

use ide_companion::{TAIL_BYTES, TERMINAL_LINES, TextTail};

use super::Host;
use super::ids::Ids;

/// The last lines of terminal `session`, secrets masked, with the program that runs in front.
pub(crate) fn tail(hub: &dyn Host, ids: &Ids, session: &str) -> Option<TextTail> {
    let id = ids.terminal_of(session)?;
    let (title, mut lines, running) = hub.terminals().tail(id, TERMINAL_LINES, TAIL_BYTES)?;
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    ide_core::redact::redact_lines(&mut lines);
    let mut tail = TextTail::of(&title, lines, TERMINAL_LINES);
    tail.running = running;
    Some(tail)
}
