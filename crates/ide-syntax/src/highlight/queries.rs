//! Each grammar's queries for its colours and for the languages embedded in it, compiled when a document first needs
//! them, which takes some of them hundreds of milliseconds. They are those the grammars' own projects publish with them,
//! whose licenses README.md lists, and small ones of our own for what those leave out.

use std::sync::OnceLock;

use Counts::{First, Last};
use ide_theme::Code;
use tree_sitter::Query;

use crate::grammar::Grammar;

/// The captures that take a colour away again.
const NONE: &str = "none";
/// The capture of what is left to the lexer.
const LEXER: &str = "lexer";

/// The queries compiled so far, in the order of the grammars.
static COMPILED: [OnceLock<Option<Compiled>>; Grammar::ALL.len()] = [const { OnceLock::new() }; Grammar::ALL.len()];

#[derive(Debug)]
pub(crate) struct Compiled {
    pub(crate) colours: Colours,
    pub(crate) embedded: Option<Embedded>,
}

#[derive(Debug)]
pub(crate) struct Colours {
    pub(crate) query: Query,
    /// What each capture means: nothing, or a kind of code, or with `Some(None)` no colour.
    pub(crate) codes: Vec<Option<Option<Code>>>,
    /// The index of the capture of what is left to the lexer.
    pub(crate) lexer: Option<u32>,
    /// Which pattern counts of those that match a node, the greatest.
    pub(crate) ranks: Vec<usize>,
}

#[derive(Debug)]
pub(crate) struct Embedded {
    pub(crate) query: Query,
    /// The index of the capture of a piece's text.
    pub(crate) content: u32,
    /// The index of the capture that names a piece's language.
    pub(crate) language: Option<u32>,
    pub(crate) patterns: Vec<Pattern>,
}

/// What a pattern of an injection query says of the pieces it finds.
#[derive(Debug, Default)]
pub(crate) struct Pattern {
    pub(crate) language: Option<Grammar>,
    /// All its pieces are one text.
    pub(crate) combined: bool,
    /// A piece holds the nodes inside it as well.
    pub(crate) whole: bool,
}

/// `grammar`'s queries; `None` if they do not compile, which the tests rule out.
pub(crate) fn of(grammar: Grammar) -> Option<&'static Compiled> {
    COMPILED[grammar as usize].get_or_init(|| compile(grammar)).as_ref()
}

fn compile(grammar: Grammar) -> Option<Compiled> {
    let language = grammar.language();
    let (text, ends) = joined(colour_sources(grammar));
    let mut query = Query::new(&language, &text).ok()?;
    let codes = query
        .capture_names()
        .iter()
        .map(|name| {
            if *name == NONE {
                Some(None)
            } else {
                Code::of_capture(name).map(Some)
            }
        })
        .collect();
    for pattern in 0..query.pattern_count() {
        // Ruby's query takes every name that is no local variable for a method, which only its own highlighter knows.
        let local = grammar == Grammar::Ruby && !query.property_predicates(pattern).is_empty();
        if local || asks_unknown(&query, pattern) {
            query.disable_pattern(pattern);
        }
    }
    let embedded = match embedded_source(grammar) {
        Some(source) => Some(embedded(Query::new(&language, source).ok()?)?),
        None => None,
    };
    Some(Compiled {
        colours: Colours {
            ranks: ranks(&query, &ends),
            lexer: query.capture_index_for_name(LEXER),
            query,
            codes,
        },
        embedded,
    })
}

/// Whether a pattern has a condition the library does not check itself, such as `#has-ancestor?`.
fn asks_unknown(query: &Query, pattern: usize) -> bool {
    query
        .general_predicates(pattern)
        .iter()
        .any(|predicate| predicate.operator.ends_with('?'))
}

fn embedded(mut query: Query) -> Option<Embedded> {
    let content = query.capture_index_for_name("injection.content")?;
    let language = query.capture_index_for_name("injection.language");
    let mut patterns = Vec::with_capacity(query.pattern_count());
    for index in 0..query.pattern_count() {
        let mut pattern = Pattern::default();
        for property in query.property_settings(index) {
            match &*property.key {
                "injection.language" => pattern.language = property.value.as_deref().and_then(Grammar::named),
                "injection.combined" => pattern.combined = true,
                "injection.include-children" => pattern.whole = true,
                _ => {}
            }
        }
        patterns.push(pattern);
    }
    for index in 0..query.pattern_count() {
        // A pattern that names a language without a grammar here, such as JSDoc, would only cost time.
        let names_unknown = query
            .property_settings(index)
            .iter()
            .any(|property| &*property.key == "injection.language")
            && patterns.get(index).is_some_and(|pattern| pattern.language.is_none());
        if names_unknown || asks_unknown(&query, index) {
            query.disable_pattern(index);
        }
    }
    Some(Embedded {
        query,
        content,
        language,
        patterns,
    })
}

/// Which of a query's patterns that match a node its authors mean to count; Tree-sitter's own highlighter changed from
/// the first to the last, and the grammars followed at different times.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Counts {
    First,
    Last,
}

/// The queries of `grammar`'s colours; one counts over those before it.
fn colour_sources(grammar: Grammar) -> &'static [(&'static str, Counts)] {
    use tree_sitter_javascript as js;
    const C: (&str, Counts) = (tree_sitter_c::HIGHLIGHT_QUERY, Last);
    const OWN_C: (&str, Counts) = (include_str!("../../queries/c/highlights.scm"), Last);
    const OWN_TYPESCRIPT: (&str, Counts) = (include_str!("../../queries/typescript/highlights.scm"), Last);
    match grammar {
        Grammar::Rust => &[
            (tree_sitter_rust::HIGHLIGHTS_QUERY, First),
            (include_str!("../../queries/rust/highlights.scm"), Last),
        ],
        Grammar::Go => &[(tree_sitter_go::HIGHLIGHTS_QUERY, First)],
        Grammar::TypeScript => &[
            (js::HIGHLIGHT_QUERY, Last),
            (tree_sitter_typescript::HIGHLIGHTS_QUERY, Last),
            OWN_TYPESCRIPT,
        ],
        Grammar::Tsx => &[
            (js::HIGHLIGHT_QUERY, Last),
            (tree_sitter_typescript::HIGHLIGHTS_QUERY, Last),
            OWN_TYPESCRIPT,
            (js::JSX_HIGHLIGHT_QUERY, Last),
        ],
        Grammar::JavaScript => &[(js::HIGHLIGHT_QUERY, Last), (js::JSX_HIGHLIGHT_QUERY, Last)],
        Grammar::Python => &[(tree_sitter_python::HIGHLIGHTS_QUERY, Last)],
        Grammar::Json => &[(tree_sitter_json::HIGHLIGHTS_QUERY, First)],
        Grammar::C => &[C, OWN_C],
        Grammar::Cpp => &[
            C,
            OWN_C,
            (tree_sitter_cpp::HIGHLIGHT_QUERY, Last),
            (include_str!("../../queries/cpp/highlights.scm"), Last),
        ],
        Grammar::ObjectiveC => &[C, OWN_C, (tree_sitter_objc::HIGHLIGHTS_QUERY, Last)],
        Grammar::CSharp => &[(tree_sitter_c_sharp::HIGHLIGHTS_QUERY, Last)],
        Grammar::Swift => &[
            (tree_sitter_swift::HIGHLIGHTS_QUERY, Last),
            (include_str!("../../queries/swift/highlights.scm"), Last),
        ],
        Grammar::Java => &[(tree_sitter_java::HIGHLIGHTS_QUERY, Last)],
        Grammar::Php => &[
            (tree_sitter_php::HIGHLIGHTS_QUERY, Last),
            (include_str!("../../queries/php/highlights.scm"), Last),
        ],
        Grammar::Ruby => &[(tree_sitter_ruby::HIGHLIGHTS_QUERY, Last)],
        Grammar::Lua => &[(tree_sitter_lua::HIGHLIGHTS_QUERY, Last)],
        Grammar::Shell => &[
            (tree_sitter_bash::HIGHLIGHT_QUERY, Last),
            (include_str!("../../queries/shell/highlights.scm"), Last),
        ],
        Grammar::Css => &[(tree_sitter_css::HIGHLIGHTS_QUERY, Last)],
        Grammar::Scss => &[
            (tree_sitter_css::HIGHLIGHTS_QUERY, Last),
            (tree_sitter_scss::HIGHLIGHTS_QUERY, Last),
            (include_str!("../../queries/scss/highlights.scm"), Last),
        ],
        Grammar::Html => &[
            (tree_sitter_html::HIGHLIGHTS_QUERY, Last),
            (include_str!("../../queries/html/highlights.scm"), Last),
        ],
        Grammar::Markdown => &[(tree_sitter_md::HIGHLIGHT_QUERY_BLOCK, Last)],
        Grammar::MarkdownInline => &[(tree_sitter_md::HIGHLIGHT_QUERY_INLINE, Last)],
        Grammar::Toml => &[
            (tree_sitter_toml_ng::HIGHLIGHTS_QUERY, Last),
            (include_str!("../../queries/toml/highlights.scm"), Last),
        ],
        Grammar::Yaml => &[(tree_sitter_yaml::HIGHLIGHTS_QUERY, Last)],
    }
}

/// The text of `sources` as one query, with where each of them ends in it.
fn joined(sources: &[(&str, Counts)]) -> (String, Vec<(usize, Counts)>) {
    let mut text = String::new();
    let mut ends = Vec::with_capacity(sources.len());
    for (source, counts) in sources {
        text.push_str(source);
        text.push('\n');
        ends.push((text.len(), *counts));
    }
    (text, ends)
}

/// For each pattern of `query`, made of the sources that end at `ends`, which counts over which: the greater.
fn ranks(query: &Query, ends: &[(usize, Counts)]) -> Vec<usize> {
    let count = query.pattern_count();
    let mut ranks = Vec::with_capacity(count);
    for (end, counts) in ends {
        let first = ranks.len();
        let next = (first..count)
            .find(|pattern| query.start_byte_for_pattern(*pattern) >= *end)
            .unwrap_or(count);
        match counts {
            Last => ranks.extend(first..next),
            First => ranks.extend((first..next).rev()),
        }
    }
    ranks
}

/// The query of the pieces of other languages in `grammar`, for those that hold any.
fn embedded_source(grammar: Grammar) -> Option<&'static str> {
    Some(match grammar {
        Grammar::Rust => tree_sitter_rust::INJECTIONS_QUERY,
        Grammar::JavaScript | Grammar::TypeScript | Grammar::Tsx => tree_sitter_javascript::INJECTIONS_QUERY,
        Grammar::C | Grammar::ObjectiveC => include_str!("../../queries/c/injections.scm"),
        Grammar::Cpp => include_str!("../../queries/cpp/injections.scm"),
        Grammar::Html => tree_sitter_html::INJECTIONS_QUERY,
        Grammar::Php => include_str!("../../queries/php/injections.scm"),
        Grammar::Lua => tree_sitter_lua::INJECTIONS_QUERY,
        Grammar::Markdown => tree_sitter_md::INJECTION_QUERY_BLOCK,
        Grammar::MarkdownInline => tree_sitter_md::INJECTION_QUERY_INLINE,
        _ => return None,
    })
}
