//! Texts in other languages within a document, such as a script in a page, as the extension's `injections.scm` finds
//! them. The app colours them with its own grammars.

use std::ops::{ControlFlow, Range};

use ide_extension_wire::{Embedded, limits};
use streaming_iterator::StreamingIterator;
use tree_sitter::{Language, Query, QueryCursor, QueryCursorOptions, Tree};

/// How many matches the query may have under way at once.
const MATCHES: u32 = 256;

pub(crate) struct Embeds {
    query: Query,
    content: Vec<u32>,
    language: Vec<u32>,
    /// The language a pattern names itself.
    named: Vec<Option<String>>,
}

impl Embeds {
    /// None for a query without such texts, and for one that does not fit the grammar: the document's own colours do
    /// not depend on it.
    pub(crate) fn new(language: &Language, query: &str) -> Option<Embeds> {
        let query = Query::new(language, query)
            .inspect_err(|error| eprintln!("an extension's query for embedded languages does not fit: {error}"))
            .ok()?;
        // Extensions use the names of the editor they are for, or those of tree-sitter itself.
        let captures = |names: [&str; 2]| -> Vec<u32> {
            names
                .iter()
                .filter_map(|name| query.capture_index_for_name(name))
                .collect()
        };
        let content = captures(["content", "injection.content"]);
        let language = captures(["language", "injection.language"]);
        let named = (0..query.pattern_count()).map(|pattern| {
            query
                .property_settings(pattern)
                .iter()
                .find(|property| matches!(&*property.key, "language" | "injection.language"))
                .and_then(|property| property.value.as_deref().map(str::to_owned))
        });
        let named = named.collect();
        (!content.is_empty()).then_some(Embeds {
            query,
            content,
            language,
            named,
        })
    }

    /// The texts that reach into `range`, in order; those found so far when `go_on` ends the search.
    pub(crate) fn find(
        &self,
        tree: &Tree,
        text: &[u8],
        range: &Range<u32>,
        go_on: &mut dyn FnMut() -> ControlFlow<()>,
    ) -> Vec<Embedded> {
        let mut in_time = |_: &tree_sitter::QueryCursorState| go_on();
        let mut cursor = QueryCursor::new();
        cursor.set_match_limit(MATCHES);
        cursor.set_byte_range(range.start as usize..range.end as usize);
        let options = QueryCursorOptions::new().progress_callback(&mut in_time);
        let mut matches = cursor.matches_with_options(&self.query, tree.root_node(), text, options);
        let mut found: Vec<Embedded> = Vec::new();
        while let Some(matched) = matches.next() {
            if found.len() >= limits::EMBEDDED {
                break;
            }
            let captured = |wanted: &[u32]| {
                let mut captures = matched.captures().iter();
                captures
                    .find(|capture| wanted.contains(&capture.index))
                    .map(|capture| capture.node.byte_range())
            };
            let Some(content) = captured(&self.content) else {
                continue;
            };
            let written = || {
                let name = text.get(captured(&self.language)?)?;
                std::str::from_utf8(name).ok().map(str::to_owned)
            };
            let named = self.named.get(matched.pattern_index).cloned().flatten();
            let Some(language) = named.or_else(written) else {
                continue;
            };
            let (Ok(start), Ok(end)) = (u32::try_from(content.start), u32::try_from(content.end)) else {
                continue;
            };
            if start < end && start < range.end && range.start < end && language.len() <= limits::LANGUAGE_NAME {
                found.push(Embedded { start, end, language });
            }
        }
        drop(matches);
        found.sort_by_key(|one| (one.start, one.end));
        // Of texts over one another only the first can be coloured.
        let mut end = 0;
        found.retain(|one| {
            let apart = one.start >= end;
            if apart {
                end = one.end;
            }
            apart
        });
        found
    }
}
