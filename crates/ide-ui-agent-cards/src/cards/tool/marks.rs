//! The marks inside a card's diff lines (E344): the changed words of a line and the other place of a moved block.

use std::ops::Range;
use std::time::{Duration, Instant};

use ide_inline_diff::{self as inline_diff, Kind};
use ide_thread::Hunk;
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSWorkspace};
use splat_i18n::{t, tf};

/// A card holds a few hundred cut lines at most, so they are marked while it is built.
const BUDGET: Duration = Duration::from_millis(15);

/// The marks of one line of a card.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct LineMarks {
    /// UTF-16 ranges of the line as it shows, its sign included.
    pub(super) changed: Vec<Range<usize>>,
    /// What a moved line says about where it went or came from.
    pub(super) moved: Option<String>,
}

/// The line numbers before and after of each line [`super::hunk_lines`] makes of `hunks`.
pub(super) fn numbers(hunks: &[Hunk]) -> Vec<(Option<u64>, Option<u64>)> {
    let mut numbers = Vec::new();
    for (n, hunk) in hunks.iter().enumerate() {
        if n > 0 {
            numbers.push((None, None));
        }
        let (mut old, mut new) = (hunk.old_start, hunk.new_start);
        for line in &hunk.lines {
            match line.chars().next() {
                Some('+') => {
                    numbers.push((None, Some(new)));
                    new += 1;
                }
                Some('-') => {
                    numbers.push((Some(old), None));
                    old += 1;
                }
                _ => {
                    numbers.push((Some(old), Some(new)));
                    old += 1;
                    new += 1;
                }
            }
        }
    }
    numbers
}

/// The marks of `lines`, each starting with its sign, with `numbers` naming their lines where they are known.
pub(super) fn marks(lines: &[String], numbers: &[(Option<u64>, Option<u64>)]) -> Vec<LineMarks> {
    let parsed: Vec<(Kind, &str)> = lines
        .iter()
        .map(|line| match line.split_at_checked(1) {
            Some(("+", rest)) => (Kind::Added, rest),
            Some(("-", rest)) => (Kind::Removed, rest),
            _ => (Kind::Same, line.as_str()),
        })
        .collect();
    let found = inline_diff::marks(&parsed, Instant::now() + BUDGET);
    found
        .into_iter()
        .enumerate()
        .map(|(index, mark)| {
            let line = &lines[index];
            let sign = line.len() - parsed[index].1.len();
            let unit = |byte: usize| line.get(..sign + byte).map_or(0, |head| head.encode_utf16().count());
            let changed = mark
                .changed
                .iter()
                .map(|range| unit(range.start)..unit(range.end))
                .filter(|range| !range.is_empty())
                .collect();
            let moved = mark.moved.map(|other| {
                let (old, new) = numbers.get(other).copied().unwrap_or_default();
                match (parsed[index].0, old, new) {
                    (Kind::Removed, _, Some(line)) => tf("Verschoben nach Zeile {}", &[&line.to_string()]),
                    (Kind::Added, Some(line), _) => tf("Verschoben von Zeile {}", &[&line.to_string()]),
                    _ => t("Verschoben").to_string(),
                }
            });
            LineMarks { changed, moved }
        })
        .collect()
}

/// The ground of a moved line, in place of red or green.
pub(super) fn moved_background() -> Retained<NSColor> {
    NSColor::systemBlueColor().colorWithAlphaComponent(alpha(0.16, 0.32))
}

/// The ground of the changed words of an added or removed line, over the line's own.
pub(super) fn word_background(added: bool) -> Retained<NSColor> {
    let color = if added {
        NSColor::systemGreenColor()
    } else {
        NSColor::systemRedColor()
    };
    color.colorWithAlphaComponent(alpha(0.3, 0.5))
}

fn alpha(normal: f64, strong: f64) -> f64 {
    if NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast() {
        strong
    } else {
        normal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_count_the_sign_and_wide_characters() {
        let lines = vec!["-let grüße = 1;".to_string(), "+let grüße = 2;".to_string()];
        let marks = marks(&lines, &[]);
        let text: Vec<u16> = lines[1].encode_utf16().collect();
        let range = marks[1].changed[0].clone();
        assert_eq!(String::from_utf16_lossy(&text[range]), "2");
        assert_eq!(marks[0].changed, [Range { start: 13, end: 14 }]);
    }

    #[test]
    fn a_moved_block_names_the_other_line() {
        let hunks = vec![
            Hunk {
                old_start: 10,
                old_lines: 3,
                new_start: 10,
                new_lines: 0,
                lines: vec!["-a();".into(), "-b();".into(), "-c();".into()],
            },
            Hunk {
                old_start: 50,
                old_lines: 0,
                new_start: 47,
                new_lines: 3,
                lines: vec!["+  a();".into(), "+  b();".into(), "+  c();".into()],
            },
        ];
        let lines = super::super::hunk_lines(&hunks);
        let marks = marks(&lines, &numbers(&hunks));
        assert_eq!(
            marks[0].moved.as_deref(),
            Some(&*tf("Verschoben nach Zeile {}", &["47"]))
        );
        assert_eq!(
            marks[6].moved.as_deref(),
            Some(&*tf("Verschoben von Zeile {}", &["12"]))
        );
        assert_eq!(marks[3].moved, None);
    }
}
