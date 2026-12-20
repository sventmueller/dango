//! The commands an iPhone's presence record carries, so that the Macs need no query to find them.

use super::{Command, from_json, to_json};

/// How long an iPhone keeps a command in its presence record, in milliseconds, so that the Macs see each of several
/// commands sent at once within their next read of it instead of waiting for a query to find them.
pub const HINT_KEEP_MS: f64 = 15_000.0;
/// The most commands a presence record carries.
pub const HINT_KEEP: usize = 8;
/// The most bytes of JSON the commands in a presence record take; the oldest go first.
pub const HINT_BYTES: usize = 64 * 1024;

/// The presence record's command field for `recent`, oldest first: those sent within [`HINT_KEEP_MS`] of the last,
/// at most [`HINT_KEEP`] and [`HINT_BYTES`].
pub fn hint_json(recent: &[Command]) -> String {
    let last = recent.last().map_or(0.0, |command| command.sent);
    let mut kept: Vec<&Command> = recent
        .iter()
        .filter(|command| last - command.sent <= HINT_KEEP_MS)
        .collect();
    let excess = kept.len().saturating_sub(HINT_KEEP);
    kept.drain(..excess);
    let mut json = to_json(&kept);
    while json.len() > HINT_BYTES && kept.len() > 1 {
        kept.remove(0);
        json = to_json(&kept);
    }
    json
}

/// The commands a presence record's command field carries: a list, or the one command an older app wrote there.
pub fn hinted(text: &str) -> Vec<Command> {
    from_json::<Vec<Command>>(text)
        .or_else(|| from_json::<Command>(text).map(|command| vec![command]))
        .unwrap_or_default()
}
