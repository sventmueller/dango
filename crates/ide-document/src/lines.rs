//! Commands on whole lines (E560): move them up or down, duplicate, delete, join and sort them, and remove those that
//! repeat. Each works on the lines the selections touch, block by block where several selections touch lines apart, and
//! returns the edits the view makes with where the selections and the folds are afterwards.
//!
//! A fold counts with the lines it hides as one line. The line breaks stay where they are while the lines between them
//! change places, so a last line without a break stays the one without. The empty line after a text's last break is no
//! line to move past, to join with or to sort.

use std::collections::HashSet;
use std::ops::Range;

use crate::text::{Text, Unit};

mod join;
#[cfg(test)]
mod tests;

/// A command on whole lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineCommand {
    /// The lines change places with the line above.
    MoveUp,
    /// The lines change places with the line below.
    MoveDown,
    /// A copy of the lines goes above them.
    Duplicate,
    /// The lines go.
    Delete,
    /// The lines become one, or a single one takes the next line in.
    Join,
    /// The selected lines in alphabetical order, whatever their case.
    SortAscending,
    /// The selected lines in the opposite order.
    SortDescending,
    /// Of selected lines that say the same the first stays.
    RemoveRepeated,
}

impl LineCommand {
    /// Whether the command works on selected lines only and does nothing at a mere caret.
    pub fn needs_selection(self) -> bool {
        matches!(
            self,
            LineCommand::SortAscending | LineCommand::SortDescending | LineCommand::RemoveRepeated
        )
    }

    /// Whether the empty line after the text's last break counts as a line.
    fn takes_empty_end(self) -> bool {
        matches!(self, LineCommand::Duplicate | LineCommand::Delete)
    }
}

/// What a line command finds in the editor beside the text.
#[derive(Debug, Clone)]
pub struct Scene<'a> {
    /// The selections, sorted and apart, in UTF-16 units.
    pub selections: &'a [Range<usize>],
    /// The folds as their first line, which stays on screen, and their last hidden line.
    pub folds: &'a [(usize, usize)],
    /// The lines the command stays within: all of the text's, or those of an excerpt.
    pub within: Range<usize>,
    /// Whether a selection that ends where a line starts holds that line, as one of Vim's Visual mode does.
    pub inclusive: bool,
    /// The line break a text without any gets.
    pub ending: &'a str,
}

/// What a line command does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edited {
    /// The replacements, UTF-16 ranges of the text before that do not overlap, in order.
    pub edits: Vec<(Range<usize>, String)>,
    /// Where each selection is afterwards, in the order they were given.
    pub selections: Vec<Range<usize>>,
    /// The folds afterwards, as their first line and their last hidden line.
    pub folds: Vec<(usize, usize)>,
}

/// What `command` does to `text` as the editor shows it with `scene`; `None` when nothing changes.
pub fn edit(text: &Text, scene: &Scene<'_>, command: LineCommand) -> Option<Edited> {
    let area = Area::of(text, scene, command);
    let blocks = area.blocks(scene, command);
    if command == LineCommand::Join {
        return join::edit(&area, scene, &blocks);
    }
    let parts: Vec<Part> = blocks.iter().filter_map(|block| area.part(block, command)).collect();
    if parts.is_empty() {
        return None;
    }
    let edits: Vec<(Range<usize>, String)> = parts.iter().flat_map(|part| part.edits.iter().cloned()).collect();
    let after = made(text, &edits);
    let selections = scene
        .selections
        .iter()
        .map(|selection| area.selection_after(&after, scene.inclusive, &parts, command, selection))
        .collect();
    let mut folds: Vec<(usize, usize)> = scene
        .folds
        .iter()
        .flat_map(|(first, last)| {
            places(&parts, *first)
                .into_iter()
                .map(move |at| (at, at + last - first))
        })
        .collect();
    folds.sort_unstable();
    Some(Edited {
        edits: area.in_utf16(edits),
        selections,
        folds,
    })
}

/// `text` after `edits`, byte ranges in order that do not overlap.
fn made(text: &Text, edits: &[(Range<usize>, String)]) -> Text {
    let mut after = text.clone();
    let rope = after.rope_mut();
    for (range, new) in edits.iter().rev() {
        let (start, end) = (rope.byte_to_char(range.start), rope.byte_to_char(range.end));
        rope.remove(start..end);
        rope.insert(start, new);
    }
    after
}

/// Lines of the text before the command and the lines that take their place.
struct Part {
    /// The lines whose place others take.
    old: Range<usize>,
    /// The lines in their place, as runs of the lines before.
    new: Vec<Range<usize>>,
    /// How many lines are in their place: one, an empty one, where all lines there were went.
    count: usize,
    /// The line a caret goes to when its own is gone, counted as before the command.
    landing: usize,
    /// The replacements that do it, byte ranges in order.
    edits: Vec<(Range<usize>, String)>,
}

impl Part {
    fn new(old: Range<usize>, new: Vec<Range<usize>>, edits: Vec<(Range<usize>, String)>) -> Part {
        Part {
            count: new.iter().map(Range::len).sum(),
            landing: old.start,
            old,
            new,
            edits,
        }
    }
}

/// Where line `line` is after `parts`: nowhere once it is gone, twice once it is duplicated.
fn places(parts: &[Part], line: usize) -> Vec<usize> {
    let before = parts.partition_point(|part| part.old.end <= line);
    let start = moved(parts, before, line);
    let Some(part) = parts.get(before).filter(|part| part.old.contains(&line)) else {
        return vec![start];
    };
    let mut at = moved(parts, before, part.old.start);
    let mut found = Vec::new();
    for run in &part.new {
        if run.contains(&line) {
            found.push(at + line - run.start);
        }
        at += run.len();
    }
    found
}

/// Line `line`, which lies behind the first `count` of `parts`, moved by what they added and removed.
fn moved(parts: &[Part], count: usize, line: usize) -> usize {
    let (old, new) = parts[..count]
        .iter()
        .fold((0, 0), |(old, new), part| (old + part.old.len(), new + part.count));
    line + new - old
}

/// The text a command works on and how the folds divide it.
struct Area<'a> {
    text: &'a Text,
    /// The lines hidden by folds, in runs that do not touch.
    hidden: Vec<Range<usize>>,
    /// The lines the command may change.
    within: Range<usize>,
    ending: &'a str,
}

impl<'a> Area<'a> {
    fn of(text: &'a Text, scene: &Scene<'a>, command: LineCommand) -> Area<'a> {
        let mut folds: Vec<Range<usize>> = scene.folds.iter().map(|(first, last)| first + 1..last + 1).collect();
        folds.sort_by_key(|lines| lines.start);
        let mut hidden: Vec<Range<usize>> = Vec::new();
        for lines in folds {
            match hidden.last_mut() {
                Some(last) if lines.start <= last.end => last.end = last.end.max(lines.end),
                _ => hidden.push(lines),
            }
        }
        let count = text.line_count();
        let empty_end = count > 1 && text.line_content(count - 1).is_some_and(|content| content.is_empty());
        let lines = if empty_end && !command.takes_empty_end() {
            count - 1
        } else {
            count
        };
        Area {
            text,
            hidden,
            within: scene.within.start..scene.within.end.min(lines),
            ending: scene.ending,
        }
    }

    /// The line `line` with the lines a fold hides below it, or the fold's first line with them if `line` is hidden.
    fn row(&self, line: usize) -> Range<usize> {
        let at = self.hidden.partition_point(|hidden| hidden.end <= line);
        match self.hidden.get(at) {
            Some(hidden) if hidden.start <= line + 1 => hidden.start - 1..hidden.end,
            _ => line..line + 1,
        }
    }

    /// The rows of `lines`, which start and end with one.
    fn rows(&self, lines: &Range<usize>) -> Vec<Range<usize>> {
        let mut rows = Vec::new();
        let mut line = lines.start;
        while line < lines.end {
            let row = self.row(line);
            line = row.end;
            rows.push(row);
        }
        rows
    }

    /// The first line of `selection` and the line after its last.
    fn lines(&self, selection: &Range<usize>, inclusive: bool) -> Range<usize> {
        let (first, last) = (self.line_at(selection.start), self.line_at(selection.end));
        let at_start = self.utf16(self.start(last)) == selection.end;
        if last > first && at_start && !inclusive {
            first..last
        } else {
            first..last + 1
        }
    }

    /// The lines the selections of `scene` touch, in whole rows and in blocks that do not touch.
    fn blocks(&self, scene: &Scene<'_>, command: LineCommand) -> Vec<Range<usize>> {
        let mut blocks: Vec<Range<usize>> = Vec::new();
        for selection in scene.selections {
            if command.needs_selection() && selection.is_empty() {
                continue;
            }
            let lines = self.lines(selection, scene.inclusive);
            let (first, end) = (lines.start.max(self.within.start), lines.end.min(self.within.end));
            if first >= end {
                continue;
            }
            let rows = self.row(first).start.max(self.within.start)..self.row(end - 1).end.min(self.within.end);
            match blocks.last_mut() {
                Some(last) if rows.start <= last.end => last.end = last.end.max(rows.end),
                _ => blocks.push(rows),
            }
        }
        blocks
    }

    /// What `command` does to `block`; `None` when it stays as it is.
    fn part(&self, block: &Range<usize>, command: LineCommand) -> Option<Part> {
        match command {
            LineCommand::MoveUp => self.move_up(block),
            LineCommand::MoveDown => self.move_down(block),
            LineCommand::Duplicate => Some(self.duplicate(block)),
            LineCommand::Delete => Some(self.delete(block)),
            LineCommand::SortAscending => self.sort(block, false),
            LineCommand::SortDescending => self.sort(block, true),
            LineCommand::RemoveRepeated => self.remove_repeated(block),
            LineCommand::Join => None,
        }
    }

    /// The row above goes below the block, whose own text, with the folds and marks in it, stays untouched but for breaks
    /// that differ from those in their new places.
    fn move_up(&self, block: &Range<usize>) -> Option<Part> {
        if block.start <= self.within.start {
            return None;
        }
        let above = self.row(block.start - 1).start.max(self.within.start)..block.start;
        let end = self.end(block.end - 1);
        let below = self.line_break(block.end - 1 - above.len()) + &self.body_with(&above, |line| line + block.len());
        let mut edits = vec![(self.start(above.start)..self.start(block.start), String::new())];
        edits.extend(self.breaks_from(block, |line| line - above.len()));
        edits.push((end..end, below));
        Some(Part::new(above.start..block.end, vec![block.clone(), above], edits))
    }

    fn move_down(&self, block: &Range<usize>) -> Option<Part> {
        if block.end >= self.within.end {
            return None;
        }
        let below = block.end..self.row(block.end).end.min(self.within.end);
        let start = self.start(block.start);
        let above = self.body_with(&below, |line| line - block.len()) + &self.line_break(block.start + below.len() - 1);
        let mut edits = vec![(start..start, above)];
        edits.extend(self.breaks_from(block, |line| line + below.len()));
        edits.push((self.end(block.end - 1)..self.end(below.end - 1), String::new()));
        Some(Part::new(block.start..below.end, vec![below, block.clone()], edits))
    }

    /// The edits that give each line of `lines` but the last the break of the line `from` names, where it has another.
    fn breaks_from(
        &self,
        lines: &Range<usize>,
        from: impl Fn(usize) -> usize,
    ) -> impl Iterator<Item = (Range<usize>, String)> {
        (lines.start..lines.end - 1).filter_map(move |line| {
            let new = self.line_break(from(line));
            (new != self.line_break(line)).then(|| (self.end(line)..self.start(line + 1), new))
        })
    }

    fn duplicate(&self, block: &Range<usize>) -> Part {
        let own = self.line_break(block.end - 1);
        let ending = if !own.is_empty() {
            own
        } else if block.start > 0 {
            self.line_break(block.start - 1)
        } else {
            self.ending.to_string()
        };
        let start = self.start(block.start);
        let edits = vec![(start..start, self.body(block) + &ending)];
        Part::new(block.clone(), vec![block.clone(), block.clone()], edits)
    }

    /// The lines go with the break after them, or the last ones with the break before them.
    fn delete(&self, block: &Range<usize>) -> Part {
        let last = self.end(block.end - 1);
        let mut part = Part::new(block.clone(), Vec::new(), Vec::new());
        let range = if block.end < self.within.end {
            self.start(block.start)..self.start(block.end)
        } else if block.start > self.within.start {
            part.landing = block.start - 1;
            self.end(block.start - 1)..last
        } else {
            part.count = 1;
            self.start(block.start)..last
        };
        part.edits.push((range, String::new()));
        part
    }

    fn sort(&self, block: &Range<usize>, descending: bool) -> Option<Part> {
        let rows = self.rows(block);
        let mut sorted: Vec<((String, String), Range<usize>)> = rows
            .iter()
            .map(|row| {
                let text = self.body(row);
                ((text.to_lowercase(), text), row.clone())
            })
            .collect();
        sorted.sort_by(|(a, _), (b, _)| if descending { b.cmp(a) } else { a.cmp(b) });
        let sorted: Vec<Range<usize>> = sorted.into_iter().map(|(_, row)| row).collect();
        (sorted != rows).then(|| self.rearranged(block, &rows, sorted))
    }

    fn remove_repeated(&self, block: &Range<usize>) -> Option<Part> {
        let rows = self.rows(block);
        let mut seen = HashSet::new();
        let kept: Vec<Range<usize>> = rows.iter().filter(|row| seen.insert(self.body(row))).cloned().collect();
        (kept.len() < rows.len()).then(|| self.rearranged(block, &rows, kept))
    }

    /// `kept` of the `rows` of `block` in their new order, with the breaks that were between the rows.
    fn rearranged(&self, block: &Range<usize>, rows: &[Range<usize>], kept: Vec<Range<usize>>) -> Part {
        let mut text = String::new();
        for (n, row) in kept.iter().enumerate() {
            if n > 0 {
                text.push_str(&self.line_break(rows[n - 1].end - 1));
            }
            text.push_str(&self.body(row));
        }
        let edits = vec![(self.start(block.start)..self.end(block.end - 1), text)];
        Part::new(block.clone(), kept, edits)
    }

    /// Where `selection` is in `after`, the text once `parts` were made.
    fn selection_after(
        &self,
        after: &Text,
        inclusive: bool,
        parts: &[Part],
        command: LineCommand,
        selection: &Range<usize>,
    ) -> Range<usize> {
        let lines = self.lines(selection, inclusive);
        let changed = parts
            .iter()
            .position(|part| part.old.start < lines.end && lines.start < part.old.end);
        // A selection that ends at the start of the next line goes on to do so.
        let open = self.line_at(selection.end) == lines.end;
        if let Some(n) = changed
            && command.needs_selection()
        {
            let part = &parts[n];
            let first = moved(parts, n, part.old.start);
            let last = first + part.count - 1;
            return offset(after, first, 0)..block_end(after, last, inclusive, open);
        }
        if let Some(n) = changed
            && command == LineCommand::Delete
        {
            let at = offset(after, moved(parts, n, parts[n].landing), self.column(selection.start));
            return at..at;
        }
        let line = |line: usize| places(parts, line).last().copied().unwrap_or(line);
        let start = offset(after, line(self.line_at(selection.start)), self.column(selection.start));
        let end = if open {
            offset(after, line(lines.end - 1) + 1, 0)
        } else {
            offset(after, line(self.line_at(selection.end)), self.column(selection.end))
        };
        start..end.max(start)
    }

    /// The byte line `line` starts at.
    fn start(&self, line: usize) -> usize {
        self.text
            .line_content(line)
            .map_or(self.text.len_bytes(), |content| content.start)
    }

    /// The byte behind the last character of line `line`, before its break.
    fn end(&self, line: usize) -> usize {
        self.text
            .line_content(line)
            .map_or(self.text.len_bytes(), |content| content.end)
    }

    /// The line break line `line` ends with; empty for the last.
    fn line_break(&self, line: usize) -> String {
        self.slice(self.end(line)..self.start(line + 1))
    }

    /// The text of `lines` with the breaks between them but without the last.
    fn body(&self, lines: &Range<usize>) -> String {
        self.slice(self.start(lines.start)..self.end(lines.end - 1))
    }

    /// `body` with the break of the line `from` names after each line but the last.
    fn body_with(&self, lines: &Range<usize>, from: impl Fn(usize) -> usize) -> String {
        let mut text = String::new();
        for line in lines.clone() {
            if line > lines.start {
                text.push_str(&self.line_break(from(line - 1)));
            }
            text.push_str(&self.slice(self.start(line)..self.end(line)));
        }
        text
    }

    fn slice(&self, bytes: Range<usize>) -> String {
        self.text.rope().byte_slice(bytes).to_string()
    }

    /// The line UTF-16 offset `at` is on.
    fn line_at(&self, at: usize) -> usize {
        let rope = self.text.rope();
        rope.char_to_line(rope.utf16_cu_to_char(at.min(rope.len_utf16_cu())))
    }

    /// The column of UTF-16 offset `at` on its line.
    fn column(&self, at: usize) -> usize {
        at.saturating_sub(self.utf16(self.start(self.line_at(at))))
    }

    /// The UTF-16 offset of the byte `byte`, which starts a character or ends the text.
    fn utf16(&self, byte: usize) -> usize {
        let rope = self.text.rope();
        rope.char_to_utf16_cu(rope.byte_to_char(byte))
    }

    /// `edits` of bytes in UTF-16 units.
    fn in_utf16(&self, edits: Vec<(Range<usize>, String)>) -> Vec<(Range<usize>, String)> {
        edits
            .into_iter()
            .map(|(range, text)| (self.utf16(range.start)..self.utf16(range.end), text))
            .collect()
    }
}

/// Where the selection of a block whose last line is `last` of `after` ends: behind that line's break when `open`,
/// before its last character when `inclusive`, as Vim's cursor is on it, else behind that.
fn block_end(after: &Text, last: usize, inclusive: bool, open: bool) -> usize {
    if open {
        return offset(after, last + 1, 0);
    }
    let end = offset(after, last, usize::MAX);
    if inclusive && end > offset(after, last, 0) {
        let char = after.rope().utf16_cu_to_char(end);
        return after.rope().char_to_utf16_cu(char - 1);
    }
    end
}

/// The UTF-16 offset of `column` on line `line` of `text`, the line's end for a column past it and the text's end for a
/// line past it.
fn offset(text: &Text, line: usize, column: usize) -> usize {
    let narrow = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let byte = text.lsp_offset(narrow(line), narrow(column), Unit::Utf16);
    text.byte_to_utf16(byte).unwrap_or_else(|_| text.len_utf16())
}
