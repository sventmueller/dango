//! The views of the tab with a file's history: the list of commits, beside it the diff of the chosen one.

use ide_git::FileCommit;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSAutoresizingMaskOptions, NSLayoutConstraintOrientation, NSLineBreakMode, NSSplitView,
    NSSplitViewDividerStyle, NSTableCellView, NSTableView, NSTextAlignment, NSTextField, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use super::model::PAGE;
use crate::cells::{change_mark, letter_label};
use ide_ui_common::style::{self, space};
use ide_ui_common::ui_size::{font_like, scaled, system};
use ide_ui_common::util::{activate, auto_layout, center_in, center_y, label, ns, pin_edges};
use ide_ui_common::{paint, scale};

/// The height of a commit's row, whose text has two lines.
const ROW_HEIGHT: f64 = 40.0;
/// How wide the list is at first, and the least it and the diff become while the window has room.
const LIST_WIDTH: f64 = 260.0;
const LEAST_LIST: f64 = 160.0;
const LEAST_DIFF: f64 = 320.0;
/// Below the priority a window keeps its size with, so that a narrow window wins.
const LEAST_PRIORITY: f32 = 480.0;
/// The list keeps its width while the tab becomes wider, as a sidebar does.
const LIST_HOLDING: f32 = 260.0;
/// The width at which the notice in place of the list wraps.
const NOTICE_WIDTH: f64 = 360.0;

pub(crate) struct Ui {
    split: Retained<NSSplitView>,
    pub(crate) table: Retained<NSTableView>,
    /// Holds the diff once the file's repository is known.
    diff: Retained<NSView>,
    notice: Retained<NSTextField>,
}

impl Ui {
    /// The views inside `tab`; the caller gives the table its rows.
    pub(crate) fn new(mtm: MainThreadMarker, tab: &NSView, name: &str) -> Ui {
        let bounds = tab.bounds();
        let split = NSSplitView::initWithFrame(NSSplitView::alloc(mtm), bounds);
        split.setVertical(true);
        split.setDividerStyle(NSSplitViewDividerStyle::Thin);
        split.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        let table = NSTableView::initWithFrame(
            NSTableView::alloc(mtm),
            NSRect::new(NSPoint::ZERO, NSSize::new(LIST_WIDTH, bounds.size.height)),
        );
        let title = tf("Commits, die {} geändert haben", &[name]);
        let list = ide_ui_common::panel::source_list_table(mtm, &table, "commit", &title);
        let rest = bounds.size.width - LIST_WIDTH - split.dividerThickness();
        let diff = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::ZERO, NSSize::new(rest, bounds.size.height)),
        );
        for (view, least) in [(&*list as &NSView, LEAST_LIST), (&diff, LEAST_DIFF)] {
            split.addSubview(view);
            let width = view.widthAnchor().constraintGreaterThanOrEqualToConstant(least);
            width.setPriority(LEAST_PRIORITY);
            width.setActive(true);
        }
        split.setHoldingPriority_forSubviewAtIndex(LIST_HOLDING, 0);
        split.adjustSubviews();
        tab.addSubview(&split);
        let notice = NSTextField::wrappingLabelWithString(&ns(t("Der Verlauf wird gelesen …")), mtm);
        notice.setTextColor(Some(&paint::text_muted()));
        notice.setAlignment(NSTextAlignment::Center);
        notice.setPreferredMaxLayoutWidth(NOTICE_WIDTH);
        tab.addSubview(&notice);
        center_in(&notice, tab);
        scale::follow(&notice);
        split.setHidden(true);
        Ui {
            split,
            table,
            diff,
            notice,
        }
    }

    /// Puts `view`, the diff of the chosen commit, beside the list.
    pub(crate) fn hold_diff(&self, view: &NSView) {
        self.diff.addSubview(view);
        pin_edges(view, &self.diff);
    }

    /// Shows `notice` in place of the list and the diff, or these again.
    pub(crate) fn show_notice(&self, notice: Option<&str>) {
        self.notice.setStringValue(&ns(notice.unwrap_or("")));
        self.notice.setHidden(notice.is_none());
        self.split.setHidden(notice.is_some());
    }
}

pub(crate) fn row_height() -> f64 {
    scaled(ROW_HEIGHT)
}

/// The row of `version`: its subject, below it who made it, its `age` and its id, at the end what it did to the file.
pub(crate) fn commit_cell(mtm: MainThreadMarker, version: &FileCommit, age: &str) -> Retained<NSTableCellView> {
    let commit = &version.commit;
    let cell = NSTableCellView::new(mtm);
    let subject = line(mtm, &commit.subject);
    subject.setFont(Some(&system(style::BODY)));
    let detail = line(
        mtm,
        &format!("{} · {age} · {}", commit.author_name, commit.hash.short()),
    );
    detail.setFont(Some(&font_like(&style::small_system())));
    detail.setTextColor(Some(&paint::text_muted()));
    let mark = change_mark(version.file.change);
    let letter = letter_label(mtm, mark);
    for view in [&*subject, &detail, &letter] {
        cell.addSubview(view);
    }
    auto_layout(&[&subject, &detail]);
    center_y(&letter, &cell);
    let gap = scaled(space::S);
    activate([
        subject.leadingAnchor().constraintEqualToAnchor(&cell.leadingAnchor()),
        detail.leadingAnchor().constraintEqualToAnchor(&cell.leadingAnchor()),
        subject.bottomAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
        detail
            .topAnchor()
            .constraintEqualToAnchor_constant(&cell.centerYAnchor(), scaled(space::XXS)),
        letter.trailingAnchor().constraintEqualToAnchor(&cell.trailingAnchor()),
        subject
            .trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&letter.leadingAnchor(), -gap),
        detail
            .trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&letter.leadingAnchor(), -gap),
    ]);
    let spoken = tf(
        "Commit {}: {}, von {}, {}",
        &[commit.hash.short(), &commit.subject, &commit.author_name, age],
    );
    let did = match &version.file.from {
        Some(from) => tf("{}, von {}", &[mark.word(), &from.display().to_string()]),
        None => mark.word().to_string(),
    };
    cell.setAccessibilityLabel(Some(&ns(&format!("{spoken}, {did}"))));
    // SAFETY: The label is a subview of the cell, which keeps it.
    unsafe { cell.setTextField(Some(&subject)) };
    cell
}

/// The row below the commits that reads the next page.
pub(crate) fn more_cell(mtm: MainThreadMarker) -> Retained<NSTableCellView> {
    let cell = NSTableCellView::new(mtm);
    let more = line(mtm, &tf("{} weitere laden …", &[&PAGE.to_string()]));
    more.setTextColor(Some(&paint::link()));
    more.setFont(Some(&font_like(&style::small_system())));
    cell.addSubview(&more);
    center_y(&more, &cell);
    activate([more.leadingAnchor().constraintEqualToAnchor(&cell.leadingAnchor())]);
    // SAFETY: The label is a subview of the cell, which keeps it.
    unsafe { cell.setTextField(Some(&more)) };
    cell
}

/// A label that is cut at its end where the list is too narrow for it.
fn line(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    let line = label(mtm, text);
    line.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    line.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
    line
}
