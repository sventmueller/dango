//! The text objects of Vim's `af`, `ac` and `a/` and their inner forms (E373): functions, classes and comments with
//! their bodies, found by each grammar's `queries/*/textobjects.scm` on the worker, as lines and columns in characters.
//! A CRLF counts as one line break there, so the places are those of the Vim mode's copy with LF line ends.

use std::ops::Range;
use std::sync::OnceLock;

use ide_document::Text;
use tree_sitter::{Node, Query, QueryCursor, StreamingIterator, Tree};

use crate::grammar::Grammar;
use crate::position::bytes_of;

/// What a text object is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ObjectKind {
    Function,
    /// A class, struct, enum, union, trait, interface or implementation.
    Class,
    /// A comment, or a run of comments on consecutive lines of their own.
    Comment,
}

/// A line and a column in characters, counted from 0.
pub type Place = (usize, usize);

/// A text object of a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextObject {
    pub kind: ObjectKind,
    /// The whole object without the white space after it, its end not included.
    pub around: Range<Place>,
    /// Its body without the braces and the white space around, or a comment's text without its delimiters; `None`
    /// when that is empty.
    pub inner: Option<Range<Place>>,
}

/// An object as bytes: its kind, the whole of it and its inside.
type Found = (ObjectKind, Range<usize>, Option<Range<usize>>);

/// The queries compiled so far, in the order of the grammars.
static COMPILED: [OnceLock<Option<Query>>; Grammar::ALL.len()] = [const { OnceLock::new() }; Grammar::ALL.len()];

/// The query of `grammar`'s text objects; `None` for one without any, or if it does not compile, which the tests rule
/// out.
pub(crate) fn query(grammar: Grammar) -> Option<&'static Query> {
    COMPILED[grammar as usize].get_or_init(|| compile(grammar)).as_ref()
}

fn compile(grammar: Grammar) -> Option<Query> {
    let source = match grammar {
        Grammar::Rust => include_str!("../queries/rust/textobjects.scm"),
        Grammar::Go => include_str!("../queries/go/textobjects.scm"),
        Grammar::TypeScript | Grammar::Tsx => include_str!("../queries/typescript/textobjects.scm"),
        Grammar::JavaScript => include_str!("../queries/javascript/textobjects.scm"),
        Grammar::Python => include_str!("../queries/python/textobjects.scm"),
        Grammar::C => include_str!("../queries/c/textobjects.scm"),
        Grammar::Cpp => include_str!("../queries/cpp/textobjects.scm"),
        Grammar::ObjectiveC => include_str!("../queries/objective-c/textobjects.scm"),
        Grammar::CSharp => include_str!("../queries/csharp/textobjects.scm"),
        Grammar::Swift => include_str!("../queries/swift/textobjects.scm"),
        Grammar::Java => include_str!("../queries/java/textobjects.scm"),
        Grammar::Php => include_str!("../queries/php/textobjects.scm"),
        Grammar::Ruby => include_str!("../queries/ruby/textobjects.scm"),
        Grammar::Lua => include_str!("../queries/lua/textobjects.scm"),
        Grammar::Shell => include_str!("../queries/shell/textobjects.scm"),
        Grammar::Scss => include_str!("../queries/scss/textobjects.scm"),
        Grammar::Json | Grammar::Css | Grammar::Html | Grammar::Toml | Grammar::Yaml => {
            include_str!("../queries/comments/textobjects.scm")
        }
        Grammar::Markdown | Grammar::MarkdownInline => return None,
    };
    Query::new(&grammar.language(), source).ok()
}

/// The text objects of `tree`, a parse of `text`, that `query` finds, ordered by where they begin.
pub(crate) fn objects(query: &Query, tree: &Tree, text: &Text) -> Vec<TextObject> {
    let roles: Vec<Option<(ObjectKind, bool)>> = query.capture_names().iter().map(|name| role(name)).collect();
    let mut found: Vec<Found> = Vec::new();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, tree.root_node(), |node: Node<'_>| bytes_of(text, node));
    while let Some(each) = matches.next() {
        let mut around = None;
        let mut inside = None;
        for capture in each.captures() {
            match roles.get(capture.index as usize).copied().flatten() {
                Some((kind, true)) => around = Some((kind, capture.node)),
                Some((_, false)) => inside = Some(capture.node),
                None => {}
            }
        }
        let Some((kind, node)) = around else { continue };
        let whole = trimmed(text, node.start_byte()..node.end_byte());
        let inner = match kind {
            ObjectKind::Comment => comment_inside(text, &whole),
            _ => inside.and_then(|node| body(text, node)),
        };
        found.push((kind, whole, inner));
    }
    found.sort_by_key(|(kind, whole, _)| (whole.start, std::cmp::Reverse(whole.end), *kind));
    found.dedup_by(|later, earlier| later.0 == earlier.0 && later.1 == earlier.1);
    keep_largest(&mut found);
    let found = join_comments(text, found);
    found
        .into_iter()
        .map(|(kind, whole, inner)| TextObject {
            kind,
            around: place(text, whole.start)..place(text, whole.end),
            inner: inner.map(|inner| place(text, inner.start)..place(text, inner.end)),
        })
        .collect()
}

/// The kind a capture names and whether it is the whole object.
fn role(name: &str) -> Option<(ObjectKind, bool)> {
    let (kind, part) = name.split_once('.')?;
    let kind = match kind {
        "function" => ObjectKind::Function,
        "class" => ObjectKind::Class,
        "comment" => ObjectKind::Comment,
        _ => return None,
    };
    match part {
        "around" => Some((kind, true)),
        "inside" => Some((kind, false)),
        _ => None,
    }
}

/// Of the objects of a kind that share their inside, such as a decorated definition and the definition, the largest.
fn keep_largest(found: &mut Vec<Found>) {
    let mut largest = std::collections::HashMap::new();
    for (kind, whole, inner) in found.iter() {
        if let Some(inner) = inner {
            let size = whole.len();
            largest
                .entry((*kind, inner.clone()))
                .and_modify(|best: &mut usize| *best = (*best).max(size))
                .or_insert(size);
        }
    }
    found.retain(|(kind, whole, inner)| {
        inner
            .as_ref()
            .is_none_or(|inner| largest.get(&(*kind, inner.clone())) == Some(&whole.len()))
    });
}

/// `range` of `text` without the white space at its end.
fn trimmed(text: &Text, range: Range<usize>) -> Range<usize> {
    let rope = text.rope();
    let mut end = range.end.min(rope.len_bytes());
    while end > range.start && rope.get_byte(end - 1).is_some_and(|b| b.is_ascii_whitespace()) {
        end -= 1;
    }
    range.start..end
}

/// `range` of `text` without the white space around it; `None` when nothing else is left.
fn inside_space(text: &Text, range: Range<usize>) -> Option<Range<usize>> {
    let rope = text.rope();
    let range = trimmed(text, range);
    let mut start = range.start;
    while start < range.end && rope.get_byte(start).is_some_and(|b| b.is_ascii_whitespace()) {
        start += 1;
    }
    (start < range.end).then_some(start..range.end)
}

/// The inside of a body: between its braces when it has them, without the white space around.
fn body(text: &Text, node: Node<'_>) -> Option<Range<usize>> {
    let mut cursor = node.walk();
    let children: Vec<Node<'_>> = node.children(&mut cursor).collect();
    let open = children.iter().find(|child| child.kind() == "{");
    let close = children.iter().rev().find(|child| child.kind() == "}");
    let range = match (open, close) {
        (Some(open), Some(close)) if open.end_byte() <= close.start_byte() => open.end_byte()..close.start_byte(),
        _ => node.byte_range(),
    };
    inside_space(text, range)
}

/// A comment's text without its delimiters, such as `//`, `///`, `//!`, `#`, `--`, `/*`, `/**`, `*/`, `<!--` and Lua's
/// `--[[` and `]]`.
fn comment_inside(text: &Text, whole: &Range<usize>) -> Option<Range<usize>> {
    let rope = text.rope();
    let comment = rope.get_byte_slice(whole.clone())?.to_string();
    let enclosed = [("<!--", "-->"), ("--[[", "]]"), ("/*", "*/")]
        .into_iter()
        .find(|(open, _)| comment.starts_with(open));
    let mut end = comment.len();
    let start = if let Some((open, close)) = enclosed {
        let rest = &comment[open.len()..];
        let start = open.len() + (rest.len() - rest.trim_start_matches(['*', '!']).len());
        if comment.len() >= start + close.len() && comment.ends_with(close) {
            end = comment.len() - close.len();
        }
        start
    } else {
        let marks: &[char] = if comment.starts_with("--") { &['-'] } else { &['/', '#'] };
        let rest = comment.trim_start_matches(marks);
        comment.len() - rest.len() + usize::from(rest.starts_with('!'))
    };
    inside_space(text, whole.start + start..whole.start + end.max(start))
}

/// The comments of `found` that stand alone on consecutive lines, joined into one object each run.
fn join_comments(text: &Text, found: Vec<Found>) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::with_capacity(found.len());
    let mut last_comment: Option<usize> = None;
    for (kind, whole, inner) in found {
        if kind == ObjectKind::Comment && alone(text, &whole) {
            if let Some(index) = last_comment
                && let Some((_, before, before_inner)) = out.get_mut(index)
                && text.line_of(whole.start) == text.line_of(before.end) + 1
            {
                before.end = whole.end;
                *before_inner = match (before_inner.take(), inner) {
                    (Some(a), Some(b)) => Some(a.start..b.end),
                    (a, b) => a.or(b),
                };
                continue;
            }
            last_comment = Some(out.len());
        } else if kind == ObjectKind::Comment {
            last_comment = None;
        }
        out.push((kind, whole, inner));
    }
    out
}

/// Whether nothing but white space shares the lines of `range`.
fn alone(text: &Text, range: &Range<usize>) -> bool {
    let rope = text.rope();
    let line_start = rope.line_to_byte(text.line_of(range.start));
    let before = rope.get_byte_slice(line_start..range.start);
    let last = text.line_of(range.end);
    let line_end = if last + 1 < rope.len_lines() {
        rope.line_to_byte(last + 1)
    } else {
        rope.len_bytes()
    };
    let after = rope.get_byte_slice(range.end..line_end);
    before.is_some_and(|s| s.chars().all(char::is_whitespace))
        && after.is_some_and(|s| s.chars().all(char::is_whitespace))
}

/// The line and the column in characters of `byte`.
fn place(text: &Text, byte: usize) -> Place {
    let byte = byte.min(text.rope().len_bytes());
    text.point(byte)
        .map_or((text.line_of(byte), 0), |point| (point.line, point.utf32))
}

#[cfg(test)]
mod tests;
