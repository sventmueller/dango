//! Requests that annotate a document beside its text: the other places of the symbol at the caret, read and written
//! (`textDocument/documentHighlight`), and the lenses above definitions with the commands they run
//! (`textDocument/codeLens`, `codeLens/resolve`).
//!
//! A lens keeps the server's own JSON beside its recounted range, so that resolving it sends back exactly what the
//! server sent, in its own unit.

use lsp_types::{Command, DocumentHighlight, DocumentHighlightKind, Position, Range, Uri};
use serde_json::{Value, json};

use crate::capabilities;
use crate::convert::Positions;
use crate::error::Error;
use crate::features::at;
use crate::server::{Server, Ticket};

/// A place of the symbol at the caret, in UTF-16.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Occurrence {
    pub range: Range,
    /// Whether the symbol is written there; reads and plain textual matches are not.
    pub write: bool,
}

impl Positions for Occurrence {
    fn each(&mut self, uri: &Uri, f: &mut dyn FnMut(&Uri, &mut Position)) {
        self.range.each(uri, f);
    }
}

/// A lens above a line, such as "3 references" or "Run test".
#[derive(Debug, Clone, PartialEq)]
pub struct Lens {
    /// What it is about, in UTF-16; it shows above the range's first line.
    pub range: Range,
    /// Its title and what a click runs; `None` until `resolve_code_lens` fills it in, for servers that leave it out.
    pub command: Option<Command>,
    raw: Value,
}

impl Positions for Lens {
    fn each(&mut self, uri: &Uri, f: &mut dyn FnMut(&Uri, &mut Position)) {
        self.range.each(uri, f);
    }
}

impl Lens {
    /// A lens as a server words it, positions in UTF-16; `None` if it has no range.
    pub fn from_raw(raw: Value) -> Option<Lens> {
        let range = part(raw.get("range")?)?;
        let command = raw.get("command").filter(|command| !command.is_null()).and_then(part);
        Some(Lens { range, command, raw })
    }
}

fn part<T: serde::de::DeserializeOwned>(value: &Value) -> Option<T> {
    T::deserialize(value)
        .inspect_err(|error| ide_core::diag::report("lsp: unreadable code lens", error))
        .ok()
}

fn lens(raw: Value) -> Option<Lens> {
    Lens::from_raw(raw)
}

fn occurrence(highlight: DocumentHighlight) -> Occurrence {
    Occurrence {
        range: highlight.range,
        write: highlight.kind == Some(DocumentHighlightKind::WRITE),
    }
}

impl Server {
    /// The places in the document of the symbol at `position`.
    pub fn document_highlights(
        &self,
        uri: &Uri,
        position: Position,
        reply: impl FnOnce(Result<Vec<Occurrence>, Error>) + Send + 'static,
    ) -> Result<Ticket, Error> {
        self.ask(
            "textDocument/documentHighlight",
            "documentHighlightProvider",
            uri,
            move |state, uri| at(state, uri, position),
            |answer: Option<Vec<DocumentHighlight>>, uri, mapper| {
                let mut found: Vec<Occurrence> = answer.unwrap_or_default().into_iter().map(occurrence).collect();
                mapper.recount(uri, &mut found);
                Ok(found)
            },
            Box::new(reply),
        )
    }

    /// The document's lenses; those without a command wait for `resolve_code_lens`.
    pub fn code_lenses(
        &self,
        uri: &Uri,
        reply: impl FnOnce(Result<Vec<Lens>, Error>) + Send + 'static,
    ) -> Result<Ticket, Error> {
        self.ask(
            "textDocument/codeLens",
            "codeLensProvider",
            uri,
            |state, uri| {
                state.doc(uri)?;
                Ok(json!({"textDocument": {"uri": uri}}))
            },
            |answer: Option<Vec<Value>>, uri, mapper| {
                let mut lenses: Vec<Lens> = answer.unwrap_or_default().into_iter().filter_map(lens).collect();
                mapper.recount(uri, &mut lenses);
                Ok(lenses)
            },
            Box::new(reply),
        )
    }

    /// Whether the server fills in the commands of its lenses only when asked.
    pub fn resolves_code_lenses(&self) -> bool {
        let state = self.inner().lock();
        capabilities::option(&state.raw, "codeLensProvider", "resolveProvider")
            || state
                .registered("textDocument/codeLens")
                .and_then(|options| options.get("resolveProvider"))
                .and_then(Value::as_bool)
                == Some(true)
    }

    /// `asked` with its command, for servers that compute commands only for the lenses on screen.
    pub fn resolve_code_lens(
        &self,
        uri: &Uri,
        asked: &Lens,
        reply: impl FnOnce(Result<Lens, Error>) + Send + 'static,
    ) -> Result<Ticket, Error> {
        if !self.resolves_code_lenses() {
            return Err(Error::Unsupported("codeLens/resolve"));
        }
        let raw = asked.raw.clone();
        self.ask(
            "codeLens/resolve",
            "codeLensProvider",
            uri,
            move |_, _| Ok(raw),
            |answer: Value, uri, mapper| {
                let mut resolved =
                    lens(answer).ok_or_else(|| Error::Malformed("a code lens without a range".into()))?;
                mapper.recount(uri, &mut resolved);
                Ok(resolved)
            },
            Box::new(reply),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lens_keeps_what_the_server_sent_and_reads_its_command_when_there_is_one() {
        let r = json!({"start": {"line": 4, "character": 0}, "end": {"line": 4, "character": 9}});
        let bare = json!({"range": r, "data": {"id": 7}});
        let unresolved = lens(bare.clone()).unwrap();
        assert_eq!(unresolved.range.start, Position::new(4, 0));
        assert!(unresolved.command.is_none());
        assert_eq!(unresolved.raw, bare, "resolve sends the server's own lens back");
        let full = json!({"range": r, "command": {"title": "3 references", "command": "show", "arguments": [1]}});
        let resolved = lens(full).unwrap();
        assert_eq!(resolved.command.unwrap().title, "3 references");
        assert!(lens(json!({"command": {"title": "x", "command": "y"}})).is_none());
    }

    #[test]
    fn only_a_write_counts_as_one() {
        let r = Range::new(Position::new(1, 2), Position::new(1, 5));
        let of = |kind| occurrence(DocumentHighlight { range: r, kind });
        assert!(of(Some(DocumentHighlightKind::WRITE)).write);
        assert!(!of(Some(DocumentHighlightKind::READ)).write);
        assert!(!of(Some(DocumentHighlightKind::TEXT)).write);
        assert!(!of(None).write);
    }
}
