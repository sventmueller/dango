//! What an agent's language tools need on every host of the servers, with a window or without one: requests put
//! together, answers as the agent reads them, and when a server is ready, done with a text or no longer used.

mod gather;
mod hold;
mod places;
mod read;
mod settling;
mod silence;
mod symbols;

use ide_agent_core::language::{At, LanguageError, locate};
use lsp_types::{Position, Range, Uri};

pub use gather::Gather;
pub use hold::{Hold, IDLE_STOP};
pub use places::{Lines, calls, types};
pub use read::{Said, diagnostic, hover, kind_name, outline};
pub use settling::Settling;
pub use silence::{Found, Silence};
pub use symbols::{Answer, FoundSymbol, best, merged, of_server};

use crate::{Error, Server};

/// `error` as the agent reads it.
pub fn failed(error: &Error) -> LanguageError {
    match error {
        Error::Cancelled => LanguageError::Cancelled,
        other => LanguageError::Failed(other.to_string()),
    }
}

/// Opens `uri` with `text`, its text on disk, on `server` where no editor holds it there; whether the server got the
/// text only now.
pub fn hold(server: &Server, uri: &Uri, language_id: &str, text: &str) -> bool {
    // A file the servers hold without an editor catches up with the disk only after the watcher saw it, so a write just
    // before would leave the answer computed for the old text.
    if server.is_borrowed(uri) && server.text(uri).as_deref() != Some(text) {
        server.close_borrowed(uri);
    }
    server.open_borrowed(uri, language_id, text)
}

/// Where the symbol `at` names is in `text`, or its whole line.
pub fn spot(text: &str, at: &At) -> Result<Range, LanguageError> {
    let line = at.line.saturating_sub(1);
    let line_text = text
        .lines()
        .nth(usize::try_from(line).unwrap_or(usize::MAX))
        .ok_or(LanguageError::NoSymbol)?;
    let (start, end) = match &at.symbol {
        Some(symbol) => locate(line_text, symbol, at.occurrence).ok_or(LanguageError::NoSymbol)?,
        None => (0, u32::try_from(line_text.encode_utf16().count()).unwrap_or(u32::MAX)),
    };
    Ok(Range::new(Position::new(line, start), Position::new(line, end)))
}
