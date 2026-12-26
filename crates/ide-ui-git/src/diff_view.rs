//! The views of the diff tab: a header, the table of the diff's lines and hunk headers with their buttons.

use std::path::Path;

use ide_git::{Change, FileDiff, Hunk};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSBezelStyle, NSBox, NSBoxType, NSButton, NSControlSize, NSFont, NSLayoutAttribute, NSLineBreakMode, NSStackView,
    NSStackViewGravity, NSTextAlignment, NSTextField, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::NSEdgeInsets;
use splat_i18n::{t, tf};

use crate::inline::Inline;
use crate::lines::model::{Columns, Pair, pairs};
use crate::lines::{LineTable, room};
use ide_ui_common::paint;
use ide_ui_common::util::{center_in, label, ns, pin_sides, set_action};
use ide_ui_common::{scale, ui_size};

pub(crate) const HUNK_HEIGHT: f64 = 30.0;
/// The width at which the notice in place of a diff wraps.
const NOTICE_WIDTH: f64 = 360.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Row {
    Hunk(usize),
    Line(usize, usize),
    /// Lines of a hunk side by side, in two columns.
    Pair(usize, Pair),
}

impl Row {
    /// The hunk of the row and its first line there, none for a hunk's header.
    pub(crate) fn first(self) -> (usize, Option<usize>) {
        match self {
            Row::Hunk(hunk) => (hunk, None),
            Row::Line(hunk, line) => (hunk, Some(line)),
            Row::Pair(hunk, pair) => (hunk, pair.lines().next()),
        }
    }

    /// Whether the row shows `line` of `hunk`, or its header for none.
    pub(crate) fn shows(self, hunk: usize, line: Option<usize>) -> bool {
        match self {
            Row::Pair(own, pair) => own == hunk && line.is_some_and(|line| pair.lines().any(|l| l == line)),
            _ => self.first() == (hunk, line),
        }
    }
}

/// The rows of `diff`: each hunk's header, then its lines, in two columns those that belong together side by side and
/// those `inline` marks as moved alone.
pub(crate) fn rows(diff: &FileDiff, columns: Columns, inline: &Inline) -> Vec<Row> {
    let mut rows = vec![];
    for (h, hunk) in diff.hunks.iter().enumerate() {
        rows.push(Row::Hunk(h));
        match columns {
            Columns::One => rows.extend((0..hunk.lines.len()).map(|l| Row::Line(h, l))),
            Columns::Two => {
                let pairs = pairs(&hunk.lines, |l| inline.moved(h, l), room);
                rows.extend(pairs.into_iter().map(|pair| Row::Pair(h, pair)));
            }
        }
    }
    rows
}

/// What the tab says instead of lines, when there are none to show.
pub(crate) fn notice(diff: Option<&FileDiff>, staged: bool) -> Option<&'static str> {
    let Some(diff) = diff else {
        return Some(if staged {
            t("Von dieser Datei ist nichts mehr vorgemerkt.")
        } else {
            t("Diese Datei hat keine nicht vorgemerkten Änderungen mehr.")
        });
    };
    if diff.binary {
        Some(t("Binärdatei: Ihre Unterschiede lassen sich nicht als Text zeigen."))
    } else if diff.change == Change::Unmerged {
        Some(t("Die Datei hat Konflikte. Öffne sie im Editor, um sie zu lösen."))
    } else if diff.hunks.is_empty() {
        Some(match diff.change {
            Change::Added => t("Die Datei ist neu und leer."),
            Change::Deleted => t("Die gelöschte Datei war leer."),
            _ => t("Nur die Dateirechte oder der Name haben sich geändert."),
        })
    } else {
        None
    }
}

pub(crate) fn hunk_title(hunk: &Hunk) -> String {
    let mut title = format!(
        "@@ -{},{} +{},{} @@",
        hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count
    );
    if !hunk.section.is_empty() {
        title.push(' ');
        title.push_str(&hunk.section);
    }
    title
}

pub(crate) struct Ui {
    pub(crate) lines: LineTable,
    /// What the diff is of, such as a commit.
    side: Retained<NSTextField>,
    notice: Retained<NSTextField>,
    /// "Konflikte lösen" below the notice of a file with conflicts (E345).
    pub(crate) resolve: Retained<NSButton>,
    message: Retained<NSTextField>,
}

impl Ui {
    /// The views inside `tab`, which their buttons send their actions to; the caller gives the table its rows.
    pub(crate) fn new(mtm: MainThreadMarker, tab: &NSView, path: &Path, side: &str, font_size: f64) -> Ui {
        let title = tf("Unterschiede in {}", &[&path.display().to_string()]);
        let lines = LineTable::new(mtm, tab, &title, font_size);
        lines.table.setFloatsGroupRows(true);
        lines.table.setAllowsMultipleSelection(true);
        let (header, side) = header(mtm, tab, path, side, &lines);
        let message = NSTextField::wrappingLabelWithString(&ns(""), mtm);
        message.setTextColor(Some(&paint::red()));
        message.setHidden(true);
        let line = NSBox::new(mtm);
        line.setBoxType(NSBoxType::Separator);
        let notice = NSTextField::wrappingLabelWithString(&ns(""), mtm);
        notice.setTextColor(Some(&paint::text_muted()));
        notice.setAlignment(NSTextAlignment::Center);
        notice.setPreferredMaxLayoutWidth(NOTICE_WIDTH);
        notice.setHidden(true);
        let stack = NSStackView::new(mtm);
        stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        stack.setAlignment(NSLayoutAttribute::Leading);
        stack.setSpacing(ide_ui_common::style::space::NONE);
        stack.setEdgeInsets(NSEdgeInsets {
            top: 0.0,
            left: 0.0,
            bottom: 0.0,
            right: 0.0,
        });
        for (view, inset) in [
            (&*header as &NSView, 12.0),
            (&message, 12.0),
            (&line, 0.0),
            (&lines.scroll, 0.0),
        ] {
            stack.addArrangedSubview(view);
            let [leading, trailing] = pin_sides(view, &stack, inset);
            ui_size::follow_length(&leading, inset);
            ui_size::follow_length(&trailing, -inset);
        }
        lines
            .scroll
            .setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Vertical);
        tab.addSubview(&stack);
        ide_ui_common::util::pin_edges(&stack, tab);
        tab.addSubview(&notice);
        center_in(&notice, &lines.scroll);
        let resolve = resolve_button(mtm, tab, &notice);
        for view in [&*header as &NSView, &message, &notice, &resolve] {
            scale::follow(view);
        }
        ui_size::follow_row_heights(&lines.table);
        Ui {
            lines,
            side,
            notice,
            resolve,
            message,
        }
    }

    /// Says anew what the diff is of.
    pub(crate) fn show_side(&self, side: &str) {
        self.side.setStringValue(&ns(side));
    }

    pub(crate) fn show_message(&self, message: Option<&str>) {
        self.message.setStringValue(&ns(message.unwrap_or("")));
        self.message.setHidden(message.is_none());
    }

    pub(crate) fn show_notice(&self, notice: Option<&str>) {
        self.notice.setStringValue(&ns(notice.unwrap_or("")));
        self.notice.setHidden(notice.is_none());
    }

    /// Shows "Konflikte lösen" below the notice, or hides it.
    pub(crate) fn show_resolve(&self, shown: bool) {
        self.resolve.setHidden(!shown);
    }

    /// Makes the text column of the unified view as wide as the longest line of `diff`.
    pub(crate) fn fit_text_column(&self, diff: Option<&FileDiff>) {
        let lines = diff
            .into_iter()
            .flat_map(|d| d.hunks.iter())
            .flat_map(|h| h.lines.iter());
        self.lines.fit(lines);
    }
}

/// The header with the file, what the diff is of, which it hands along, the switch between the layouts and the button
/// that opens the file.
fn header(
    mtm: MainThreadMarker,
    tab: &NSView,
    path: &Path,
    side: &str,
    lines: &LineTable,
) -> (Retained<NSStackView>, Retained<NSTextField>) {
    let title = label(mtm, &path.display().to_string());
    title.setFont(Some(&NSFont::boldSystemFontOfSize(NSFont::systemFontSize())));
    title.setLineBreakMode(NSLineBreakMode::ByTruncatingHead);
    title.setContentCompressionResistancePriority_forOrientation(
        200.0,
        objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
    );
    let side = label(mtm, side);
    side.setTextColor(Some(&paint::text_muted()));
    side.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    side.setContentCompressionResistancePriority_forOrientation(
        150.0,
        objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
    );
    let open = button(mtm, tab, t("Im Editor öffnen"), sel!(ideDiffOpenFile:), -1);
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.setSpacing(ide_ui_common::style::space::M);
    row.setEdgeInsets(NSEdgeInsets {
        top: 8.0,
        left: 0.0,
        bottom: 8.0,
        right: 0.0,
    });
    row.addView_inGravity(&title, NSStackViewGravity::Leading);
    row.addView_inGravity(&side, NSStackViewGravity::Leading);
    row.addView_inGravity(&lines.switch, NSStackViewGravity::Trailing);
    row.addView_inGravity(&open, NSStackViewGravity::Trailing);
    (row, side)
}

/// Whether the unstaged side of `diff` can drop a hunk: a new file goes to the Trash as a whole instead.
fn can_discard(diff: &FileDiff) -> bool {
    diff.change != Change::Added
}

/// The header row of the hunk at `index`, with its buttons first, so they stay in view when long lines scroll.
pub(crate) fn hunk_header(
    tab: &NSView,
    diff: &FileDiff,
    index: usize,
    staged: bool,
    read_only: bool,
) -> Retained<NSView> {
    let mtm = tab.mtm();
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.setSpacing(ide_ui_common::style::space::S);
    row.setEdgeInsets(NSEdgeInsets {
        top: 0.0,
        left: 8.0,
        bottom: 0.0,
        right: 8.0,
    });
    let tag = isize::try_from(index).unwrap_or(-1);
    if !diff.binary && !read_only {
        if staged {
            row.addArrangedSubview(&button(
                mtm,
                tab,
                t("Abschnitt zurücknehmen"),
                sel!(ideDiffUnstageHunk:),
                tag,
            ));
        } else {
            row.addArrangedSubview(&button(
                mtm,
                tab,
                t("Abschnitt vormerken"),
                sel!(ideDiffStageHunk:),
                tag,
            ));
            if can_discard(diff) {
                row.addArrangedSubview(&button(
                    mtm,
                    tab,
                    t("Abschnitt verwerfen"),
                    sel!(ideDiffDiscardHunk:),
                    tag,
                ));
            }
        }
    }
    if let Some(title) = hunk_title_label(mtm, diff, index) {
        row.addArrangedSubview(&title);
    }
    scale::follow(&row);
    row.into_super()
}

/// The `@@` line of the hunk at `index`, which VoiceOver reads in words.
pub(crate) fn hunk_title_label(mtm: MainThreadMarker, diff: &FileDiff, index: usize) -> Option<Retained<NSTextField>> {
    let hunk = diff.hunks.get(index)?;
    let title = label(mtm, &hunk_title(hunk));
    title.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(
        NSFont::smallSystemFontSize(),
        ide_ui_common::constant!(objc2_app_kit::NSFontWeightRegular),
    )));
    title.setTextColor(Some(&paint::text_muted()));
    let spoken = tf(
        "Abschnitt {} von {}: alte Zeilen ab {}, neue Zeilen ab {}",
        &[
            &(index + 1).to_string(),
            &diff.hunks.len().to_string(),
            &hunk.old_start.to_string(),
            &hunk.new_start.to_string(),
        ],
    );
    ide_ui_common::util::set_label(&title, Some(&spoken));
    Some(title)
}

/// The button that opens a file with conflicts in the editor to resolve them, centred below `notice`, hidden at first.
fn resolve_button(mtm: MainThreadMarker, tab: &NSView, notice: &NSTextField) -> Retained<NSButton> {
    // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(t("Konflikte lösen")), None, None, mtm) };
    set_action(&button, tab, sel!(ideDiffResolveConflicts:));
    button.setBezelStyle(NSBezelStyle::Push);
    button.setHidden(true);
    button.setTranslatesAutoresizingMaskIntoConstraints(false);
    tab.addSubview(&button);
    button
        .centerXAnchor()
        .constraintEqualToAnchor(&notice.centerXAnchor())
        .setActive(true);
    let gap = button.topAnchor().constraintEqualToAnchor(&notice.bottomAnchor());
    ui_size::follow_length(&gap, ide_ui_common::style::space::M);
    gap.setActive(true);
    button
}

fn button(mtm: MainThreadMarker, tab: &NSView, title: &str, action: Sel, tag: isize) -> Retained<NSButton> {
    // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, mtm) };
    set_action(&button, tab, action);
    button.setBezelStyle(NSBezelStyle::Push);
    button.setControlSize(NSControlSize::Small);
    button.setFont(Some(&ide_ui_common::style::small_system()));
    button.setTag(tag);
    button
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lines::model::Side;
    use ide_git::{Line, LineKind};

    fn hunk(kinds: &[LineKind]) -> Hunk {
        Hunk {
            old_start: 1,
            old_count: 1,
            new_start: 1,
            new_count: 1,
            section: String::new(),
            lines: kinds
                .iter()
                .map(|kind| Line {
                    kind: *kind,
                    old_number: Some(1),
                    new_number: Some(1),
                    content: b"x".to_vec(),
                    missing_newline: false,
                })
                .collect(),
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
    fn each_hunk_brings_its_header_then_its_lines() {
        let diff = diff(vec![hunk(&[LineKind::Context; 2]), hunk(&[LineKind::Context])]);
        assert_eq!(
            rows(&diff, Columns::One, &Inline::default()),
            [
                Row::Hunk(0),
                Row::Line(0, 0),
                Row::Line(0, 1),
                Row::Hunk(1),
                Row::Line(1, 0)
            ]
        );
        assert_eq!(notice(Some(&diff), false), None);
        assert!(notice(None, true).is_some());
    }

    #[test]
    fn a_change_without_lines_says_what_happened_to_the_file() {
        let of = |change| {
            let diff = FileDiff { change, ..diff(vec![]) };
            notice(Some(&diff), false)
        };
        assert_eq!(of(Change::Added), Some(t("Die Datei ist neu und leer.")));
        assert_eq!(of(Change::Deleted), Some(t("Die gelöschte Datei war leer.")));
        let other = Some(t("Nur die Dateirechte oder der Name haben sich geändert."));
        assert_eq!(of(Change::Modified), other);
        assert_eq!(of(Change::Renamed { similarity: 100 }), other);
    }

    #[test]
    fn in_two_columns_a_change_shares_a_row_and_no_hunk_reaches_into_the_next() {
        let diff = diff(vec![
            hunk(&[LineKind::Context, LineKind::Removed, LineKind::Added, LineKind::Removed]),
            hunk(&[LineKind::Added]),
        ]);
        let shown: Vec<_> = rows(&diff, Columns::Two, &Inline::default())
            .into_iter()
            .map(|row| match row {
                Row::Hunk(h) => (h, None),
                Row::Line(h, _) => (h, Some((None, None))),
                Row::Pair(h, pair) => (h, Some((pair.line(Side::Old), pair.line(Side::New)))),
            })
            .collect();
        assert_eq!(
            shown,
            [
                (0, None),
                (0, Some((Some(0), Some(0)))),
                (0, Some((Some(1), Some(2)))),
                (0, Some((Some(3), None))),
                (1, None),
                (1, Some((None, Some(0)))),
            ]
        );
    }
}
