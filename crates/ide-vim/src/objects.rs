//! The text objects `af`/`if`, `ac`/`ic` and `a/`/`i/` from the objects of the syntax the editor hands in, and
//! `ai`/`ii` by indentation, which need no grammar (E373). `modalkit` asks for them as it resolves a range, so that
//! operators, Visual mode, counts and `.` treat them like its own; a count asks for the n-th enclosing object.

use std::cmp::Reverse;
use std::ops::Range;
use std::sync::Arc;

use modalkit::editing::cursor::Cursor;
use modalkit::editing::objects::HostObjects;
use modalkit::editing::rope::EditRope;
use modalkit::prelude::{EditRange, TargetShape};
use ropey::Rope;

use crate::Replacement;

/// What an object of the syntax is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjectKind {
    /// A function, method or closure, with `af` and `if`.
    Function,
    /// A class, struct, enum, trait, interface or implementation, with `ac` and `ic`.
    Class,
    /// A comment or a run of comments on lines of their own, with `a/` and `i/`.
    Comment,
}

/// A place in the text: a line and a column in characters, counted from 0, as [`Replacement`] counts them. A CRLF
/// counts as one line break, so the places of the editor's text and those of Vim's copy are the same.
pub type Place = (usize, usize);

/// An object of the syntax, which the editor finds in its text, whatever the language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Object {
    pub kind: ObjectKind,
    /// The whole object, its end not included.
    pub around: Range<Place>,
    /// Its body, or a comment's text without its delimiters; `None` for one without, such as an empty body.
    pub inner: Option<Range<Place>>,
}

/// The most changes Vim moves the objects along before it drops them until the editor hands in new ones.
const MOST_EDITS: usize = 256;

/// The columns of a tab when indentation is compared, Vim's default `tabstop`.
const TAB: usize = 8;

/// The objects of the syntax as the editor handed them in, and the changes Vim made to the text since.
#[derive(Debug, Clone, Default)]
pub(crate) struct Finder {
    objects: Arc<[Object]>,
    edits: Vec<Replacement>,
}

impl Finder {
    pub(crate) fn new(objects: Vec<Object>) -> Finder {
        Finder {
            objects: objects.into(),
            edits: Vec::new(),
        }
    }

    /// The text changed by `edit`; the objects move along with it until the editor hands in new ones.
    pub(crate) fn edited(&mut self, edit: &Replacement) {
        if self.objects.is_empty() {
            return;
        }
        if self.edits.len() >= MOST_EDITS {
            *self = Finder::default();
            return;
        }
        self.edits.push(edit.clone());
    }

    /// The span of the `count`-th object of `kind` around `cursor`, the whole object with `around`.
    fn syntax(&self, rope: &Rope, cursor: Place, kind: ObjectKind, around: bool, count: usize) -> Option<Range<Place>> {
        let mut found: Vec<(Range<Place>, Option<Range<Place>>)> = self
            .objects
            .iter()
            .filter(|object| object.kind == kind)
            .filter_map(|object| {
                let whole = self.moved(&object.around)?;
                let body = object.inner.as_ref().and_then(|inner| self.moved(inner));
                contains(rope, &whole, cursor).then_some((whole, body))
            })
            .filter(|(_, body)| around || body.is_some())
            .collect();
        found.sort_by_key(|(whole, _)| (Reverse(whole.start), whole.end));
        found.dedup_by(|a, b| a.0 == b.0);
        let (whole, body) = found.into_iter().nth(count.max(1) - 1)?;
        if around { Some(whole) } else { body }
    }

    /// `span` moved along the changes since the objects came, unless a change replaced one of its ends or left it
    /// empty.
    fn moved(&self, span: &Range<Place>) -> Option<Range<Place>> {
        let mut span = span.clone();
        for edit in &self.edits {
            span = shift(span.start, edit)?..shift(span.end, edit)?;
        }
        (span.start < span.end).then_some(span)
    }
}

impl HostObjects for Finder {
    fn range(
        &self,
        text: &EditRope,
        cursor: &Cursor,
        name: char,
        around: bool,
        count: usize,
    ) -> Option<EditRange<Cursor>> {
        let rope = text.as_rope();
        let at = (cursor.y, cursor.x);
        let span = match name {
            'i' => return indented(rope, cursor.y, around, count),
            'f' => self.syntax(rope, at, ObjectKind::Function, around, count),
            'c' => self.syntax(rope, at, ObjectKind::Class, around, count),
            '/' => self.syntax(rope, at, ObjectKind::Comment, around, count),
            _ => None,
        }?;
        edit_range(rope, &span)
    }
}

/// Where `place` lies after `edit`; `None` inside the characters it replaced.
fn shift(place: Place, edit: &Replacement) -> Option<Place> {
    if place <= edit.start {
        return Some(place);
    }
    if place < edit.end {
        return None;
    }
    let breaks = edit.text.matches('\n').count();
    let tail = match edit.text.rfind('\n') {
        Some(at) => edit.text[at + 1..].chars().count(),
        None => edit.start.1 + edit.text.chars().count(),
    };
    let line = place.0 - edit.end.0 + edit.start.0 + breaks;
    let column = if place.0 == edit.end.0 {
        tail + place.1 - edit.end.1
    } else {
        place.1
    };
    Some((line, column))
}

/// The lines of the copy, without the empty one after the line break at its end.
fn lines(rope: &Rope) -> usize {
    let len = rope.len_chars();
    let ends_in_break = len > 0 && rope.char(len - 1) == '\n';
    rope.len_lines().saturating_sub(usize::from(ends_in_break)).max(1)
}

/// The characters of `line` before its line break.
fn length(rope: &Rope, line: usize) -> usize {
    if line >= rope.len_lines() {
        return 0;
    }
    let text = rope.line(line);
    let mut len = text.len_chars();
    while len > 0 && matches!(text.char(len - 1), '\n' | '\r') {
        len -= 1;
    }
    len
}

/// `place` kept within the copy's lines and within its line.
fn clamp(rope: &Rope, place: Place) -> Place {
    let last = rope.len_lines().saturating_sub(1);
    if place.0 > last {
        return (last, length(rope, last));
    }
    (place.0, place.1.min(length(rope, place.0)))
}

/// Whether only blanks come before `place` on its line.
fn blank_before(rope: &Rope, place: Place) -> bool {
    rope.line(place.0).chars().take(place.1).all(|c| c == ' ' || c == '\t')
}

/// Whether only blanks come after `place` on its line.
fn blank_after(rope: &Rope, place: Place) -> bool {
    let len = length(rope, place.0);
    rope.line(place.0)
        .chars()
        .take(len)
        .skip(place.1)
        .all(|c| c == ' ' || c == '\t')
}

/// The lines `span` covers whole, if it begins and ends with the text of its lines rather than inside one.
fn whole_lines(rope: &Rope, span: &Range<Place>) -> Option<Range<usize>> {
    let (start, end) = (span.start, span.end);
    if !blank_before(rope, start) {
        return None;
    }
    if end.1 == 0 && end.0 > start.0 {
        return Some(start.0..end.0);
    }
    blank_after(rope, end).then_some(start.0..end.0 + 1)
}

/// Whether `span` holds `cursor`: on any of its lines when it covers them whole.
fn contains(rope: &Rope, span: &Range<Place>, cursor: Place) -> bool {
    let span = clamp(rope, span.start)..clamp(rope, span.end);
    match whole_lines(rope, &span) {
        Some(lines) => lines.contains(&cursor.0),
        None => span.contains(&cursor),
    }
}

/// `span` as `modalkit`'s range: line by line when it covers its lines whole, else character by character.
fn edit_range(rope: &Rope, span: &Range<Place>) -> Option<EditRange<Cursor>> {
    let span = clamp(rope, span.start)..clamp(rope, span.end);
    if span.start >= span.end {
        return None;
    }
    if let Some(lines) = whole_lines(rope, &span) {
        return Some(line_range(rope, lines.start, lines.end - 1));
    }
    let last = if span.end.1 > 0 {
        (span.end.0, span.end.1 - 1)
    } else {
        let line = span.end.0 - 1;
        (line, length(rope, line))
    };
    let (start, end) = (span.start, last);
    Some(EditRange::inclusive(
        Cursor::new(start.0, start.1),
        Cursor::new(end.0, end.1),
        TargetShape::CharWise,
    ))
}

/// The lines from `first` to `last` as a linewise range.
fn line_range(rope: &Rope, first: usize, last: usize) -> EditRange<Cursor> {
    let end = length(rope, last).saturating_sub(1);
    EditRange::inclusive(Cursor::new(first, 0), Cursor::new(last, end), TargetShape::LineWise)
}

/// The indentation of `line` in columns, or `None` for a blank line.
fn indent(rope: &Rope, line: usize) -> Option<usize> {
    let mut width = 0;
    for c in rope.line(line).chars() {
        match c {
            ' ' => width += 1,
            '\t' => width += TAB - width % TAB,
            '\n' | '\r' => return None,
            _ => return Some(width),
        }
    }
    None
}

/// `ii` and `ai`: the lines around `line` indented at least as far as it, blank lines among them included; a count
/// asks for the block of the line above the block, that many times over, and `around` adds the line above the block.
fn indented(rope: &Rope, line: usize, around: bool, count: usize) -> Option<EditRange<Cursor>> {
    let total = lines(rope);
    let line = line.min(total - 1);
    let anchor = (line..total)
        .find(|&l| indent(rope, l).is_some())
        .or_else(|| (0..line).rev().find(|&l| indent(rope, l).is_some()))?;
    let (mut first, mut last) = block(rope, anchor, total)?;
    for _ in 1..count.max(1) {
        let header = header(rope, first)?;
        (first, last) = block(rope, header, total)?;
    }
    if around && let Some(header) = header(rope, first) {
        first = header;
    }
    Some(line_range(rope, first, last))
}

/// The first and last non-blank lines of the block around the non-blank line `anchor`, of the lines indented at least
/// as far as it, with the blank lines between them.
fn block(rope: &Rope, anchor: usize, total: usize) -> Option<(usize, usize)> {
    let level = indent(rope, anchor)?;
    let within = |l: usize| indent(rope, l).is_none_or(|width| width >= level);
    let mut first = anchor;
    while first > 0 && within(first - 1) {
        first -= 1;
    }
    let mut last = anchor;
    while last + 1 < total && within(last + 1) {
        last += 1;
    }
    while indent(rope, first).is_none() {
        first += 1;
    }
    while indent(rope, last).is_none() {
        last -= 1;
    }
    Some((first, last))
}

/// The first non-blank line above `first`, which is indented less than the block that begins there.
fn header(rope: &Rope, first: usize) -> Option<usize> {
    (0..first).rev().find(|&l| indent(rope, l).is_some())
}

#[cfg(test)]
mod tests;
