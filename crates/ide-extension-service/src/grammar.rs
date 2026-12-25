//! Grammars compiled to WebAssembly and the documents they colour. All of it runs on one thread, so that what the
//! service's memory grows by while a grammar works is that grammar's (E548).

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::{ControlFlow, Range};
use std::sync::Arc;
use std::time::Instant;

use ide_extension_wire::{Done, Edit, Failure, Span, limits};
use streaming_iterator::StreamingIterator;
use tree_sitter::{InputEdit, ParseOptions, Parser, Point, Query, QueryCursor, QueryCursorOptions, Tree, WasmStore};

use crate::colours::{Found, flatten};
use crate::embeds::Embeds;
use crate::engine::Engines;

/// How many matches a query may have under way at once; more would only make a slow query slower.
const MATCHES: u32 = 256;

pub(crate) struct Grammars {
    engines: Arc<Engines>,
    grammars: HashMap<u64, Grammar>,
    documents: HashMap<u64, Document>,
}

struct Grammar {
    parser: Parser,
    query: Query,
    /// Whether the capture at this place colours; those that start with `_` only help the query.
    colours: Vec<bool>,
    embeds: Option<Embeds>,
}

struct Document {
    grammar: u64,
    revision: u64,
    text: Vec<u8>,
    /// None after a parse that took too long.
    tree: Option<Tree>,
}

/// A parser for the grammar `name` in `code`. Each has a store, and so a memory, of its own.
fn parser(engines: &Engines, name: &str, code: &[u8]) -> Result<(Parser, tree_sitter::Language), Failure> {
    // tree-sitter looks for a function of this name and cannot take a NUL in it.
    if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_') {
        return Err(Failure::Broken("the grammar's name cannot be used".into()));
    }
    let broken = |error: String| Failure::Broken(error);
    let mut store = WasmStore::new(&engines.grammars).map_err(|error| broken(error.to_string()))?;
    let language = store
        .load_language(name, code)
        .map_err(|error| broken(error.to_string()))?;
    let mut parser = Parser::new();
    parser
        .set_wasm_store(store)
        .and_then(|()| parser.set_language(&language))
        .map_err(|error| broken(error.to_string()))?;
    Ok((parser, language))
}

/// Compiles the grammar, which the engine keeps.
pub(crate) fn prepare(engines: &Engines, name: &str, code: &[u8]) -> Result<Done, Failure> {
    parser(engines, name, code).map(|_| Done::Nothing)
}

impl Grammars {
    pub(crate) fn new(engines: Arc<Engines>) -> Grammars {
        Grammars {
            engines,
            grammars: HashMap::new(),
            documents: HashMap::new(),
        }
    }

    pub(crate) fn load(&mut self, id: u64, name: &str, queries: [&str; 2], code: &[u8]) -> Result<Done, Failure> {
        let [query, embeds] = queries;
        let (parser, language) = parser(&self.engines, name, code)?;
        let query = Query::new(&language, query).map_err(|error| Failure::Broken(error.to_string()))?;
        let names: Vec<String> = query.capture_names().iter().map(ToString::to_string).collect();
        let grammar = Grammar {
            parser,
            query,
            colours: names.iter().map(|name| !name.starts_with('_')).collect(),
            embeds: Embeds::new(&language, embeds),
        };
        self.unload(id);
        self.grammars.insert(id, grammar);
        Ok(Done::Captures(names))
    }

    /// Lets the grammar go, and its documents, whose trees belong to its code.
    pub(crate) fn unload(&mut self, id: u64) {
        self.documents.retain(|_, document| document.grammar != id);
        self.grammars.remove(&id);
    }

    pub(crate) fn open(&mut self, id: u64, grammar: u64, revision: u64, text: Vec<u8>) -> Result<Done, Failure> {
        self.documents.remove(&id);
        let with = self.grammars.get_mut(&grammar).ok_or(Failure::Unknown)?;
        if text.len() > limits::TEXT {
            return Err(Failure::Invalid);
        }
        let mut document = Document {
            grammar,
            revision,
            text,
            tree: None,
        };
        let parsed = with.parse(&mut document);
        self.documents.insert(id, document);
        parsed.map(|()| Done::Nothing)
    }

    pub(crate) fn edit(&mut self, id: u64, revision: u64, edits: &[Edit]) -> Result<Done, Failure> {
        let document = self.documents.get_mut(&id).ok_or(Failure::Unknown)?;
        let grammar = self.grammars.get_mut(&document.grammar).ok_or(Failure::Unknown)?;
        for edit in edits {
            if document.apply(edit).is_none() {
                self.documents.remove(&id);
                return Err(Failure::Invalid);
            }
        }
        document.revision = revision;
        grammar.parse(document).map(|()| Done::Nothing)
    }

    pub(crate) fn close(&mut self, id: u64) {
        self.documents.remove(&id);
    }

    /// The colours of `range`, which is no longer than the most spans there may be, so that they always fit.
    pub(crate) fn colour(&mut self, id: u64, revision: u64, range: Range<u32>) -> Result<(Done, Vec<u8>), Failure> {
        let document = self.documents.get(&id).ok_or(Failure::Unknown)?;
        let grammar = self.grammars.get(&document.grammar).ok_or(Failure::Unknown)?;
        if document.revision != revision {
            return Err(Failure::Unknown);
        }
        let length = range.end.checked_sub(range.start).ok_or(Failure::Invalid)?;
        if range.end as usize > document.text.len() || length as usize > limits::SPANS {
            return Err(Failure::Invalid);
        }
        let tree = document.tree.as_ref().ok_or(Failure::TooSlow)?;
        let started = Instant::now();
        let found = grammar.find(tree, &document.text, &range, started)?;
        let embeds = grammar.embeds.as_ref();
        let embedded = embeds.map_or_else(Vec::new, |embeds| {
            embeds.find(tree, &document.text, &range, &mut || go_on(started))
        });
        Ok((Done::Spans { embedded }, Span::pack(&flatten(found, range))))
    }
}

impl Grammar {
    fn parse(&mut self, document: &mut Document) -> Result<(), Failure> {
        let started = Instant::now();
        let mut in_time = |_: &tree_sitter::ParseState| go_on(started);
        let text = document.text.as_slice();
        let old = document.tree.take();
        document.tree = self.parser.parse_with_options(
            &mut |at, _| text.get(at..).unwrap_or_default(),
            old.as_ref(),
            Some(ParseOptions::new().progress_callback(&mut in_time)),
        );
        if document.tree.is_none() {
            self.parser.reset();
            // Without a tree and with time left, the grammar's own code has failed.
            return Err(if go_on(started).is_break() {
                Failure::TooSlow
            } else {
                Failure::Trapped("the grammar failed".into())
            });
        }
        Ok(())
    }

    fn find(&self, tree: &Tree, text: &[u8], range: &Range<u32>, started: Instant) -> Result<Vec<Found>, Failure> {
        let late = Cell::new(false);
        let mut in_time = |_: &tree_sitter::QueryCursorState| {
            let answer = go_on(started);
            late.set(answer.is_break());
            answer
        };
        let mut cursor = QueryCursor::new();
        cursor.set_match_limit(MATCHES);
        cursor.set_byte_range(range.start as usize..range.end as usize);
        let options = QueryCursorOptions::new().progress_callback(&mut in_time);
        let mut captures = cursor.captures_with_options(&self.query, tree.root_node(), text, options);
        let mut found = Vec::new();
        while let Some((matched, index)) = captures.next() {
            let Some(capture) = matched.captures().get(*index) else {
                continue;
            };
            if self.colours.get(capture.index as usize) == Some(&true) {
                let bytes = capture.node.byte_range();
                found.push(Found {
                    start: u32::try_from(bytes.start).unwrap_or(u32::MAX),
                    end: u32::try_from(bytes.end).unwrap_or(u32::MAX),
                    pattern: matched.pattern_index,
                    capture: capture.index,
                });
            }
            if go_on(started).is_break() {
                late.set(true);
                break;
            }
        }
        drop(captures);
        if late.get() { Err(Failure::TooSlow) } else { Ok(found) }
    }
}

fn go_on(started: Instant) -> ControlFlow<()> {
    if started.elapsed() > limits::PARSE {
        ControlFlow::Break(())
    } else {
        ControlFlow::Continue(())
    }
}

impl Document {
    /// Applies `edit` to the text and tells the tree; none if it does not fit the text.
    fn apply(&mut self, edit: &Edit) -> Option<()> {
        let range = edit.start as usize..edit.end as usize;
        let kept = self.text.len().checked_sub(range.end.checked_sub(range.start)?)?;
        if range.end > self.text.len() || kept + edit.text.len() > limits::TEXT {
            return None;
        }
        let start = after(Point::new(0, 0), &self.text[..range.start]);
        let input = InputEdit {
            start_byte: range.start,
            old_end_byte: range.end,
            new_end_byte: range.start + edit.text.len(),
            start_position: start,
            old_end_position: after(start, &self.text[range.clone()]),
            new_end_position: after(start, edit.text.as_bytes()),
        };
        self.text.splice(range, edit.text.bytes());
        if let Some(tree) = &mut self.tree {
            tree.edit(&input);
        }
        Some(())
    }
}

/// Where a text that begins at `from` ends.
fn after(from: Point, text: &[u8]) -> Point {
    match memchr::memrchr(b'\n', text) {
        Some(last) => Point::new(
            from.row + memchr::memchr_iter(b'\n', text).count(),
            text.len() - last - 1,
        ),
        None => Point::new(from.row, from.column + text.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(text: &str) -> Document {
        Document {
            grammar: 1,
            revision: 1,
            text: text.into(),
            tree: None,
        }
    }

    fn edit(start: u32, end: u32, text: &str) -> Edit {
        Edit {
            start,
            end,
            text: text.into(),
        }
    }

    #[test]
    fn edits_change_the_text_and_those_that_do_not_fit_are_refused() {
        let mut one = document("a\nbc\n");
        one.apply(&edit(2, 4, "xyz\n")).unwrap();
        assert_eq!(one.text, b"a\nxyz\n\n");
        for bad in [
            edit(3, 2, ""),
            edit(0, 99, ""),
            edit(99, 99, "a"),
            edit(u32::MAX, u32::MAX, ""),
        ] {
            assert!(one.apply(&bad).is_none(), "{bad:?}");
        }
        assert!(one.apply(&edit(0, 0, &"a".repeat(limits::TEXT))).is_none());
    }

    #[test]
    fn positions_are_rows_and_bytes() {
        let start = Point::new(2, 5);
        assert_eq!(after(start, b"abc"), Point::new(2, 8));
        assert_eq!(after(start, b"a\n\nbc"), Point::new(4, 2));
        assert_eq!(after(start, b""), start);
    }

    #[test]
    fn a_broken_grammar_is_an_answer() {
        let engines = Arc::new(Engines::new(None).unwrap());
        let mut grammars = Grammars::new(engines);
        for (name, code) in [
            ("kotlin", &b"nothing"[..]),
            ("a\0b", b""),
            ("", b""),
            ("kotlin", b"\0asm\x01\0\0\0"),
        ] {
            let loaded = grammars.load(1, name, ["", ""], code);
            assert!(matches!(loaded, Err(Failure::Broken(_))), "{name:?}: {loaded:?}");
        }
        assert_eq!(grammars.open(1, 1, 1, Vec::new()), Err(Failure::Unknown));
        assert_eq!(grammars.colour(1, 1, 0..1), Err(Failure::Unknown));
    }
}
