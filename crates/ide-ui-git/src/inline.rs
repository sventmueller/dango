//! The marks inside a diff's lines (E344), as the diff tab and the review show them: the changed words of a line,
//! and for a line of a moved block where its counterpart is.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::time::{Duration, Instant};

use ide_git::{FileDiff, LineKind};
use ide_inline_diff::{self as inline_diff, Kind};
use splat_i18n::{t, tf};

/// How long marking one diff may take off the main thread.
pub(crate) const BUDGET: Duration = Duration::from_millis(200);

/// Where a moved line's counterpart is: the line number after for a removed line, before for an added one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Moved {
    To(Option<u32>),
    From(Option<u32>),
}

impl Moved {
    /// What the line's tooltip and VoiceOver say about it.
    pub(crate) fn describe(self) -> String {
        match self {
            Moved::To(Some(line)) => tf("Verschoben nach Zeile {}", &[&line.to_string()]),
            Moved::From(Some(line)) => tf("Verschoben von Zeile {}", &[&line.to_string()]),
            Moved::To(None) | Moved::From(None) => t("Verschoben").to_string(),
        }
    }
}

/// The marks of one line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Mark {
    /// Byte ranges of the line's text, as [`ide_git::Line::text`] gives it.
    pub(crate) changed: Vec<Range<usize>>,
    pub(crate) moved: Option<Moved>,
}

/// The marks of a diff's lines, by hunk and line; lines without marks have none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Inline(HashMap<(usize, usize), Mark>);

impl Inline {
    /// The marks of `diff`, as far as they come before `deadline`.
    pub(crate) fn of(diff: &FileDiff, deadline: Instant) -> Inline {
        let mut at = Vec::new();
        let mut texts: Vec<(Kind, Cow<'_, str>)> = Vec::new();
        for (h, hunk) in diff.hunks.iter().enumerate() {
            if h > 0 {
                at.push(None);
                texts.push((Kind::Same, Cow::Borrowed("")));
            }
            for (l, line) in hunk.lines.iter().enumerate() {
                at.push(Some((h, l)));
                let kind = match line.kind {
                    LineKind::Context => Kind::Same,
                    LineKind::Removed => Kind::Removed,
                    LineKind::Added => Kind::Added,
                };
                texts.push((kind, line.text()));
            }
        }
        let lines: Vec<(Kind, &str)> = texts.iter().map(|(kind, text)| (*kind, text.as_ref())).collect();
        let marks = inline_diff::marks(&lines, deadline);
        let line = |index: usize| {
            at.get(index)
                .copied()
                .flatten()
                .and_then(|(h, l)| diff.hunks[h].lines.get(l))
        };
        let mut found = HashMap::new();
        for (index, mark) in marks.into_iter().enumerate() {
            let (Some(place), false) = (at[index], mark.is_empty()) else {
                continue;
            };
            let moved = mark.moved.and_then(line).map(|other| match lines[index].0 {
                Kind::Removed => Moved::To(other.new_number),
                _ => Moved::From(other.old_number),
            });
            found.insert(
                place,
                Mark {
                    changed: mark.changed,
                    moved,
                },
            );
        }
        Inline(found)
    }

    pub(crate) fn get(&self, hunk: usize, line: usize) -> Option<&Mark> {
        self.0.get(&(hunk, line))
    }

    /// Whether the line belongs to a moved block.
    pub(crate) fn moved(&self, hunk: usize, line: usize) -> bool {
        self.get(hunk, line).is_some_and(|mark| mark.moved.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_git::{Change, Hunk, Line};

    fn line(kind: LineKind, old: Option<u32>, new: Option<u32>, text: &str) -> Line {
        Line {
            kind,
            old_number: old,
            new_number: new,
            content: text.as_bytes().to_vec(),
            missing_newline: false,
        }
    }

    fn hunk(lines: Vec<Line>) -> Hunk {
        Hunk {
            old_start: 1,
            old_count: 1,
            new_start: 1,
            new_count: 1,
            section: String::new(),
            lines,
        }
    }

    fn diff(hunks: Vec<Hunk>) -> FileDiff {
        FileDiff {
            old_path: Some("a".into()),
            new_path: Some("a".into()),
            change: Change::Modified,
            old_mode: None,
            new_mode: None,
            binary: false,
            hunks,
        }
    }

    #[test]
    fn changed_words_and_moved_blocks_land_on_their_hunk_and_line() {
        let moved = ["one();", "two();", "three();"];
        let first = hunk(
            [
                vec![line(LineKind::Context, Some(1), Some(1), "keep")],
                moved
                    .iter()
                    .zip(2..)
                    .map(|(text, n)| line(LineKind::Removed, Some(n), None, text))
                    .collect(),
                vec![
                    line(LineKind::Removed, Some(5), None, "let a = 1;"),
                    line(LineKind::Added, None, Some(2), "let a = 2;"),
                ],
            ]
            .concat(),
        );
        let second = hunk(
            moved
                .iter()
                .zip(40..)
                .map(|(text, n)| line(LineKind::Added, None, Some(n), &format!("    {text}")))
                .collect(),
        );
        let inline = Inline::of(&diff(vec![first, second]), Instant::now() + Duration::from_secs(5));
        assert_eq!(inline.get(0, 1).and_then(|m| m.moved), Some(Moved::To(Some(40))));
        assert_eq!(inline.get(1, 2).and_then(|m| m.moved), Some(Moved::From(Some(4))));
        assert_eq!(
            inline.get(0, 4).map(|m| m.changed.clone()),
            Some(vec![Range { start: 8, end: 9 }])
        );
        assert_eq!(
            inline.get(0, 5).map(|m| m.changed.clone()),
            Some(vec![Range { start: 8, end: 9 }])
        );
        assert!(inline.get(0, 0).is_none());
        assert!(inline.moved(1, 0) && !inline.moved(0, 4));
    }
}
