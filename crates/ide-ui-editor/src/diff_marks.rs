//! The marks inside the lines of a comparison (E344): the changed words of a line and the other place of a moved
//! block.

use std::ops::Range;
use std::time::Instant;

use ide_document::merge::{ComparedLine, LineChange};
use ide_inline_diff::{self as inline_diff, Kind};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSBackgroundColorAttributeName, NSColor, NSToolTipAttributeName, NSWorkspace};
use objc2_foundation::{NSMutableAttributedString, NSRange, NSString};
use splat_i18n::{t, tf};

use crate::util::{constant, ns};
use ide_ui_common::paint;

/// Where a compared line stands in the tab's text, in UTF-16 units: where its row starts and where its text does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Placed {
    pub(crate) row: usize,
    pub(crate) text: usize,
}

/// The marks of a comparison, as UTF-16 ranges of the tab's text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Marked {
    /// Changed words, and whether their line was added.
    pub(crate) words: Vec<(Range<usize>, bool)>,
    /// Rows of moved lines with what they say about their other place.
    pub(crate) moved: Vec<(Range<usize>, String)>,
}

/// The marks of `hunks`, whose lines `placed` places in order, as far as they come before `deadline`.
pub(crate) fn find(hunks: &[Vec<ComparedLine>], placed: &[Placed], deadline: Instant) -> Marked {
    let mut lines: Vec<(Kind, &str)> = Vec::new();
    let mut compared: Vec<Option<(&ComparedLine, Placed)>> = Vec::new();
    let mut next = placed.iter();
    for (h, hunk) in hunks.iter().enumerate() {
        if h > 0 {
            lines.push((Kind::Same, ""));
            compared.push(None);
        }
        for line in hunk {
            let kind = match line.change {
                LineChange::Same => Kind::Same,
                LineChange::Removed => Kind::Removed,
                LineChange::Added => Kind::Added,
            };
            lines.push((kind, &line.text));
            compared.push(next.next().map(|&at| (line, at)));
        }
    }
    let mut marked = Marked::default();
    for (index, mark) in inline_diff::marks(&lines, deadline).into_iter().enumerate() {
        let Some((line, at)) = compared[index] else { continue };
        let unit = |byte: usize| at.text + line.text.get(..byte).map_or(0, |head| head.encode_utf16().count());
        let added = line.change == LineChange::Added;
        marked.words.extend(
            mark.changed
                .iter()
                .map(|range| (unit(range.start)..unit(range.end), added)),
        );
        let Some((other, _)) = mark.moved.and_then(|other| compared[other]) else {
            continue;
        };
        let said = match (line.change, other.old, other.new) {
            (LineChange::Removed, _, Some(n)) => tf("Verschoben nach Zeile {}", &[&n.to_string()]),
            (LineChange::Added, Some(n), _) => tf("Verschoben von Zeile {}", &[&n.to_string()]),
            _ => t("Verschoben").to_string(),
        };
        marked.moved.push((at.row..unit(line.text.len()), said));
    }
    marked
}

/// Puts `marked` on `text`: moved rows on a blue ground with a tooltip, changed words on a stronger ground of their
/// line's colour.
pub(crate) fn apply(text: &NSMutableAttributedString, marked: &Marked) {
    let set = |key: &NSString, value: &AnyObject, range: &Range<usize>| {
        // SAFETY: Each key is AppKit's attribute key for a value of the type passed with it.
        unsafe { text.addAttribute_value_range(key, value, NSRange::new(range.start, range.len())) };
    };
    let moved_ground = color(&paint::blue(), 0.16, 0.32);
    for (range, said) in &marked.moved {
        set(constant!(NSBackgroundColorAttributeName), &moved_ground, range);
        set(constant!(NSToolTipAttributeName), &ns(said), range);
    }
    let added = color(&paint::green(), 0.3, 0.5);
    let removed = color(&paint::red(), 0.3, 0.5);
    for (range, is_added) in &marked.words {
        let ground = if *is_added { &added } else { &removed };
        set(constant!(NSBackgroundColorAttributeName), ground, range);
    }
}

fn color(base: &NSColor, normal: f64, strong: f64) -> Retained<NSColor> {
    let strong_contrast = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast();
    base.colorWithAlphaComponent(if strong_contrast { strong } else { normal })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(change: LineChange, old: Option<usize>, new: Option<usize>, text: &str) -> ComparedLine {
        ComparedLine {
            change,
            old,
            new,
            text: text.to_string(),
        }
    }

    #[test]
    fn words_and_moves_land_where_the_lines_stand() {
        let hunks = vec![
            vec![
                line(LineChange::Removed, Some(1), None, "a();"),
                line(LineChange::Removed, Some(2), None, "b();"),
                line(LineChange::Removed, Some(3), None, "c();"),
                line(LineChange::Removed, Some(4), None, "let ü = 1;"),
                line(LineChange::Added, None, Some(1), "let ü = 2;"),
            ],
            vec![
                line(LineChange::Added, None, Some(20), "a();"),
                line(LineChange::Added, None, Some(21), "b();"),
                line(LineChange::Added, None, Some(22), "c();"),
            ],
        ];
        let placed: Vec<Placed> = (0..8)
            .map(|n| Placed {
                row: n * 100,
                text: n * 100 + 14,
            })
            .collect();
        let marked = find(&hunks, &placed, Instant::now() + std::time::Duration::from_secs(5));
        assert_eq!(marked.words, [(314 + 8..314 + 9, false), (414 + 8..414 + 9, true)]);
        assert_eq!(marked.moved.len(), 6);
        assert_eq!(marked.moved[0], (0..18, tf("Verschoben nach Zeile {}", &["20"])));
        assert_eq!(marked.moved[5], (700..718, tf("Verschoben von Zeile {}", &["3"])));
    }
}
