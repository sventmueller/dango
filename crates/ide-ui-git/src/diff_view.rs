//! The views of the diff tab: a header, a table of lines with both line numbers, a marker and the text, and hunk
//! headers with their buttons. The review shares the table and its line cells.

use std::cell::RefCell;
use std::ops::Range;
use std::path::Path;

use ide_git::{Change, FileDiff, Hunk, Line, LineKind};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, Sel};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, Message, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackgroundColorAttributeName, NSBezelStyle, NSBox, NSBoxType, NSButton, NSColor, NSControlSize,
    NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSLayoutAttribute, NSLineBreakMode, NSScrollView,
    NSStackView, NSStackViewGravity, NSTableColumn, NSTableColumnResizingOptions, NSTableView,
    NSTableViewColumnAutoresizingStyle, NSTableViewGridLineStyle, NSTableViewStyle, NSTextAlignment, NSTextField,
    NSUserInterfaceItemIdentification, NSUserInterfaceLayoutDirection, NSUserInterfaceLayoutOrientation, NSView,
    NSWorkspace,
};
use objc2_foundation::{NSEdgeInsets, NSIndexSet, NSMutableAttributedString, NSRange, NSSize, NSString};
use splat_i18n::{t, tf};

use crate::inline::{Mark, Moved};
use ide_ui_common::constant;
use ide_ui_common::paint;
use ide_ui_common::util::{Observation, center_in, label, ns, observe, pin_sides, post, set_action};
use ide_ui_common::{scale, ui_size};

/// The notification that tells open diffs that the size of their text changed.
const FONT_CHANGED: &str = "IDEDiffFontSizeChanged";
pub(crate) const HUNK_HEIGHT: f64 = 30.0;
const NUMBER_WIDTH: f64 = 46.0;
const MARK_WIDTH: f64 = 14.0;
/// The width at which the notice in place of a diff wraps.
const NOTICE_WIDTH: f64 = 360.0;
/// Longer lines are cut on screen, so a minified file does not make one row as wide as a city.
const MAX_SHOWN_CHARS: usize = 2000;
const TAB_WIDTH: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Row {
    Hunk(usize),
    Line(usize, usize),
}

/// The rows of `diff`: each hunk's header, then its lines.
pub(crate) fn rows(diff: &FileDiff) -> Vec<Row> {
    let mut rows = vec![];
    for (h, hunk) in diff.hunks.iter().enumerate() {
        rows.push(Row::Hunk(h));
        rows.extend((0..hunk.lines.len()).map(|l| Row::Line(h, l)));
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
        Some(t("Nur die Dateirechte oder der Name haben sich geändert."))
    } else {
        None
    }
}

/// The background of an added or removed line, or of a moved one; the marker column says the same in a sign.
pub(crate) fn background(kind: LineKind, moved: bool) -> Option<Retained<NSColor>> {
    let strong = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast();
    let alpha = if strong { 0.32 } else { 0.16 };
    match kind {
        LineKind::Context => None,
        _ if moved => Some(paint::blue().colorWithAlphaComponent(alpha)),
        LineKind::Added => Some(paint::green().colorWithAlphaComponent(alpha)),
        LineKind::Removed => Some(paint::red().colorWithAlphaComponent(alpha)),
    }
}

/// The ground of the changed words of an added or removed line, over the line's own.
fn word_background(kind: LineKind) -> Retained<NSColor> {
    let strong = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast();
    let alpha = if strong { 0.5 } else { 0.3 };
    match kind {
        LineKind::Added => paint::green(),
        _ => paint::red(),
    }
    .colorWithAlphaComponent(alpha)
}

/// The marker of a moved line, in place of `+` or `−`.
const MOVED_MARKER: &str = "⇅";

pub(crate) fn marker(kind: LineKind) -> &'static str {
    match kind {
        LineKind::Added => "+",
        LineKind::Removed => "−",
        LineKind::Context => " ",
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

/// A line as the table shows it: tabs as spaces, no carriage return, cut when very long.
#[cfg(test)]
fn shown(line: &Line) -> String {
    shown_map(&line.text()).0
}

/// `text` as the table shows it, tabs as spaces, no carriage return, cut when very long; with the byte offset in `text` and the UTF-16 offset in the shown text of each character kept
/// and, last, of the end of both.
fn shown_map(text: &str) -> (String, Vec<(usize, usize)>) {
    let text = text.trim_end_matches('\r');
    let mut out = String::with_capacity(text.len().min(MAX_SHOWN_CHARS));
    let mut map = Vec::new();
    let mut units = 0;
    for (at, c) in text.char_indices() {
        map.push((at, units));
        if c == '\t' {
            out.push_str(&" ".repeat(TAB_WIDTH));
            units += TAB_WIDTH;
        } else {
            out.push(c);
            units += c.len_utf16();
        }
        if out.len() >= MAX_SHOWN_CHARS {
            map.push((at + c.len_utf8(), units));
            out.push('…');
            return (out, map);
        }
    }
    map.push((text.len(), units));
    (out, map)
}

/// The UTF-16 ranges of the shown text that the byte ranges `ranges` of a line's text cover, without what was cut.
fn shown_ranges(map: &[(usize, usize)], ranges: &[Range<usize>]) -> Vec<NSRange> {
    let end = map.last().map_or(0, |&(_, units)| units);
    let unit = |byte: usize| {
        map.get(map.partition_point(|&(at, _)| at < byte))
            .map_or(end, |&(_, units)| units)
    };
    ranges
        .iter()
        .map(|range| (unit(range.start), unit(range.end)))
        .filter(|(start, end)| start < end)
        .map(|(start, end)| NSRange::new(start, end - start))
        .collect()
}

/// How many characters [`shown`] makes of `line`, without building the text.
fn shown_chars(line: &Line) -> usize {
    let text = line.text();
    let text = text.trim_end_matches('\r');
    let (mut bytes, mut chars) = (0, 0);
    for c in text.chars() {
        if c == '\t' {
            bytes += TAB_WIDTH;
            chars += TAB_WIDTH;
        } else {
            bytes += c.len_utf8();
            chars += 1;
        }
        if bytes >= MAX_SHOWN_CHARS {
            return chars + 1;
        }
    }
    chars
}

/// Has the open diffs take the size of their text from the host again.
pub fn font_size_changed() {
    post(FONT_CHANGED);
}

/// Hands `view` the cells for the new `size` of a diff's text at each change, while the returned watch lives.
pub(crate) fn follow_font<T: Message + 'static>(
    mtm: MainThreadMarker,
    view: &Retained<T>,
    size: fn() -> f64,
    take: impl Fn(&T, LineCells) + 'static,
) -> Observation {
    let weak = Weak::from_retained(view);
    observe(mtm, &ns(FONT_CHANGED), None, move |_| {
        if let Some(view) = weak.load() {
            take(&view, LineCells::new(size()));
        }
    })
}

/// Builds the rows of `table` anew, each at the height it has now.
pub(crate) fn rebuild(table: &NSTableView) {
    table.reloadData();
    let rows = usize::try_from(table.numberOfRows()).unwrap_or(0);
    table.noteHeightOfRowsWithIndexesChanged(&NSIndexSet::indexSetWithIndexesInRange(NSRange::new(0, rows)));
}

/// The fonts and the cells of a diff's lines, as the diff tab and the review show them.
pub(crate) struct LineCells {
    size: f64,
    font: Retained<NSFont>,
    number_font: Retained<NSFont>,
}

impl LineCells {
    /// The cells for lines set in `size` points.
    pub(crate) fn new(size: f64) -> LineCells {
        let regular = ide_ui_common::constant!(objc2_app_kit::NSFontWeightRegular);
        LineCells {
            size,
            font: NSFont::monospacedSystemFontOfSize_weight(size, regular),
            number_font: NSFont::monospacedDigitSystemFontOfSize_weight((size - 1.0).max(9.0), regular),
        }
    }

    /// Gives the columns of the line numbers and the marker in `table` the room their text takes.
    pub(crate) fn size_columns(&self, table: &NSTableView) {
        let share = self.size / ide_core::settings::keys::FONT_SIZE.default_value();
        for (id, base) in [("old", NUMBER_WIDTH), ("new", NUMBER_WIDTH), ("mark", MARK_WIDTH)] {
            if let Some(column) = table.tableColumnWithIdentifier(&ns(id)) {
                let width = base * share;
                column.setMinWidth(0.0);
                column.setMaxWidth(width);
                column.setMinWidth(width);
                column.setWidth(width);
            }
        }
    }

    pub(crate) fn line_height(&self) -> f64 {
        (self.font.ascender() - self.font.descender() + self.font.leading()).ceil() + 3.0
    }

    /// Makes `column` as wide as the longest of `lines`, so long lines scroll sideways instead of being cut.
    pub(crate) fn fit<'a>(&self, column: &NSTableColumn, lines: impl Iterator<Item = &'a Line>) {
        let longest = lines.map(shown_chars).max().unwrap_or(0);
        let chars = u32::try_from(longest).unwrap_or(u32::MAX);
        let width = f64::from(chars) * self.font.maximumAdvancement().width + 24.0;
        column.setMinWidth(width.max(200.0));
        if column.width() < width {
            column.setWidth(width);
        }
    }

    /// The cell of `column` for `line` with its marks, reusing one the table keeps.
    pub(crate) fn cell(&self, table: &NSTableView, column: &str, line: &Line, mark: Option<&Mark>) -> Retained<NSView> {
        let mtm = table.mtm();
        // SAFETY: The identifier names cells this function made, which are plain labels; no owner is involved.
        let reused = unsafe { table.makeViewWithIdentifier_owner(&ns(column), None) };
        let field = reused
            .and_then(|view| view.downcast::<NSTextField>().ok())
            .unwrap_or_else(|| {
                let field = label(mtm, "");
                field.setIdentifier(Some(&ns(column)));
                field.setLineBreakMode(NSLineBreakMode::ByClipping);
                field
            });
        let number = |n: Option<u32>| n.map_or_else(String::new, |n| n.to_string());
        let moved = mark.and_then(|mark| mark.moved).map(Moved::describe);
        match column {
            "old" | "new" => {
                let value = if column == "old" {
                    line.old_number
                } else {
                    line.new_number
                };
                field.setFont(Some(&self.number_font));
                field.setTextColor(Some(&paint::text_muted()));
                field.setAlignment(NSTextAlignment::Right);
                field.setStringValue(&ns(&number(value)));
                ide_ui_common::util::set_label(&field, None);
            }
            "mark" => self.fill_marker(&field, line.kind, moved.as_deref()),
            _ => self.fill_text(&field, line, mark),
        }
        field.setToolTip(moved.as_deref().map(ns).as_deref());
        field.into_super().into_super()
    }

    /// The marker column: `+`, `−` or, for a line of a moved block, a sign of its own that names the other place.
    fn fill_marker(&self, field: &NSTextField, kind: LineKind, moved: Option<&str>) {
        field.setFont(Some(&self.font));
        field.setAlignment(NSTextAlignment::Center);
        let color = match kind {
            LineKind::Context => paint::text_muted(),
            _ if moved.is_some() => paint::blue(),
            LineKind::Added => paint::green(),
            LineKind::Removed => paint::red(),
        };
        field.setTextColor(Some(&color));
        let sign = if moved.is_some() { MOVED_MARKER } else { marker(kind) };
        field.setStringValue(&ns(sign));
        let spoken = match kind {
            LineKind::Added => t("hinzugefügt"),
            LineKind::Removed => t("entfernt"),
            LineKind::Context => t("unverändert"),
        };
        let spoken = moved.map_or_else(|| spoken.to_string(), |moved| format!("{spoken}, {moved}"));
        ide_ui_common::util::set_label(field, Some(&spoken));
    }

    /// The text column, with the changed words on a stronger ground of the line's colour.
    fn fill_text(&self, field: &NSTextField, line: &Line, mark: Option<&Mark>) {
        field.setFont(Some(&self.font));
        field.setTextColor(Some(&paint::text()));
        field.setAlignment(NSTextAlignment::Left);
        let (text, map) = shown_map(&line.text());
        let ranges = mark.map_or_else(Vec::new, |mark| shown_ranges(&map, &mark.changed));
        if ranges.is_empty() {
            field.setStringValue(&ns(&text));
        } else {
            let styled = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(&text));
            let whole = NSRange::new(0, text.encode_utf16().count());
            let ground = word_background(line.kind);
            let set = |key: &NSString, value: &AnyObject, range: NSRange| {
                // SAFETY: Each key is AppKit's attribute key for a value of the type passed with it.
                unsafe { styled.addAttribute_value_range(key, value, range) };
            };
            set(constant!(NSFontAttributeName), &self.font, whole);
            set(constant!(NSForegroundColorAttributeName), &paint::text(), whole);
            for range in ranges {
                set(constant!(NSBackgroundColorAttributeName), &ground, range);
            }
            field.setAttributedStringValue(&styled);
        }
        ide_ui_common::util::set_label(field, None);
    }
}

pub(crate) struct Ui {
    pub(crate) table: Retained<NSTableView>,
    text_column: Retained<NSTableColumn>,
    notice: Retained<NSTextField>,
    /// "Konflikte lösen" below the notice of a file with conflicts (E345).
    pub(crate) resolve: Retained<NSButton>,
    message: Retained<NSTextField>,
    cells: RefCell<LineCells>,
}

impl Ui {
    /// The views inside `tab`, which their buttons send their actions to; the caller gives the table its rows.
    pub(crate) fn new(mtm: MainThreadMarker, tab: &NSView, path: &Path, side: &str, font_size: f64) -> Ui {
        let header = header(mtm, tab, path, side);
        let message = NSTextField::wrappingLabelWithString(&ns(""), mtm);
        message.setTextColor(Some(&paint::red()));
        message.setHidden(true);
        let line = NSBox::new(mtm);
        line.setBoxType(NSBoxType::Separator);
        let (scroll, table, text_column) = line_table(mtm, &tf("Unterschiede in {}", &[&path.display().to_string()]));
        table.setFloatsGroupRows(true);
        table.setAllowsMultipleSelection(true);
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
            (&scroll, 0.0),
        ] {
            stack.addArrangedSubview(view);
            let [leading, trailing] = pin_sides(view, &stack, inset);
            ui_size::follow_length(&leading, inset);
            ui_size::follow_length(&trailing, -inset);
        }
        scroll.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Vertical);
        tab.addSubview(&stack);
        ide_ui_common::util::pin_edges(&stack, tab);
        tab.addSubview(&notice);
        center_in(&notice, &scroll);
        let resolve = resolve_button(mtm, tab, &notice);
        for view in [&*header as &NSView, &message, &notice, &resolve] {
            scale::follow(view);
        }
        ui_size::follow_row_heights(&table);
        let cells = LineCells::new(font_size);
        cells.size_columns(&table);
        Ui {
            table,
            text_column,
            notice,
            resolve,
            message,
            cells: RefCell::new(cells),
        }
    }

    pub(crate) fn line_height(&self) -> f64 {
        self.cells.borrow().line_height()
    }

    /// Shows the lines of `diff` in `cells` from now on.
    pub(crate) fn take_cells(&self, cells: LineCells, diff: Option<&FileDiff>) {
        cells.size_columns(&self.table);
        self.cells.replace(cells);
        self.fit_text_column(diff);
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

    /// Makes the text column as wide as the longest line, so long lines scroll sideways instead of being cut.
    pub(crate) fn fit_text_column(&self, diff: Option<&FileDiff>) {
        let lines = diff
            .into_iter()
            .flat_map(|d| d.hunks.iter())
            .flat_map(|h| h.lines.iter());
        self.cells.borrow().fit(&self.text_column, lines);
    }

    /// The cell of `column` for `line` with its marks, reusing one the table keeps.
    pub(crate) fn line_cell(
        &self,
        table: &NSTableView,
        column: &str,
        line: &Line,
        mark: Option<&Mark>,
    ) -> Retained<NSView> {
        self.cells.borrow().cell(table, column, line, mark)
    }
}

fn header(mtm: MainThreadMarker, tab: &NSView, path: &Path, side: &str) -> Retained<NSStackView> {
    let title = label(mtm, &path.display().to_string());
    title.setFont(Some(&NSFont::boldSystemFontOfSize(NSFont::systemFontSize())));
    title.setLineBreakMode(NSLineBreakMode::ByTruncatingHead);
    title.setContentCompressionResistancePriority_forOrientation(
        200.0,
        objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
    );
    let side = label(mtm, side);
    side.setTextColor(Some(&paint::text_muted()));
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
    row.addView_inGravity(&open, NSStackViewGravity::Trailing);
    row
}

/// A scrolling table of diff lines in the columns [`LineCells`] fills, labelled `label` for VoiceOver; the caller gives
/// it its data source and delegate.
pub(crate) fn line_table(
    mtm: MainThreadMarker,
    label: &str,
) -> (Retained<NSScrollView>, Retained<NSTableView>, Retained<NSTableColumn>) {
    let frame = ide_ui_common::style::START_FRAME;
    let table = NSTableView::initWithFrame(NSTableView::alloc(mtm), frame);
    let column = |id: &str, width, title: &str| {
        let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns(id));
        column.setWidth(width);
        column.setMinWidth(width);
        column.setTitle(&ns(title));
        column
    };
    for (id, width, title) in [
        ("old", NUMBER_WIDTH, t("Alt")),
        ("new", NUMBER_WIDTH, t("Neu")),
        ("mark", MARK_WIDTH, ""),
    ] {
        let column = column(id, width, title);
        column.setResizingMask(NSTableColumnResizingOptions::NoResizing);
        column.setMaxWidth(width);
        table.addTableColumn(&column);
    }
    let text_column = column("text", 600.0, t("Inhalt"));
    text_column.setResizingMask(NSTableColumnResizingOptions::AutoresizingMask);
    table.addTableColumn(&text_column);
    table.setHeaderView(None);
    table.setStyle(NSTableViewStyle::Plain);
    table.setIntercellSpacing(NSSize::new(4.0, 0.0));
    table.setGridStyleMask(NSTableViewGridLineStyle::empty());
    table.setColumnAutoresizingStyle(NSTableViewColumnAutoresizingStyle::LastColumnOnlyAutoresizingStyle);
    table.setUserInterfaceLayoutDirection(NSUserInterfaceLayoutDirection::LeftToRight);
    table.setAccessibilityLabel(Some(&ns(label)));
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
    scroll.setHasVerticalScroller(true);
    scroll.setHasHorizontalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setUserInterfaceLayoutDirection(NSUserInterfaceLayoutDirection::LeftToRight);
    scroll.setDocumentView(Some(&table));
    ide_ui_common::ground::see_through(&scroll);
    (scroll, table, text_column)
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

    fn line(kind: LineKind, text: &str) -> Line {
        Line {
            kind,
            old_number: Some(1),
            new_number: Some(1),
            content: text.as_bytes().to_vec(),
            missing_newline: false,
        }
    }

    #[test]
    fn tabs_become_spaces_and_a_carriage_return_goes() {
        assert_eq!(shown(&line(LineKind::Context, "\tx\r")), "    x");
        let long = "a".repeat(MAX_SHOWN_CHARS * 2);
        assert_eq!(
            shown(&line(LineKind::Added, &long)).chars().count(),
            MAX_SHOWN_CHARS + 1
        );
    }

    #[test]
    fn marked_bytes_follow_tabs_wide_characters_and_the_cut() {
        let (text, map) = shown_map("\tgrüße = 𝄞x;\r");
        assert_eq!(text, "    grüße = 𝄞x;");
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let pick = |range: NSRange| String::from_utf16_lossy(&utf16[range.location..range.location + range.length]);
        let source = "\tgrüße = 𝄞x;\r";
        let word = source.find("grüße").unwrap();
        let clef = source.find('𝄞').unwrap();
        let ranges = shown_ranges(&map, &[word..word + "grüße".len(), clef..clef + 5, 0..1]);
        let picked: Vec<String> = ranges.into_iter().map(pick).collect();
        assert_eq!(picked, ["grüße", "𝄞x", "    "]);
        let long = format!("{}tail", "a".repeat(MAX_SHOWN_CHARS));
        let (_, map) = shown_map(&long);
        assert!(
            shown_ranges(
                &map,
                &[Range {
                    start: MAX_SHOWN_CHARS,
                    end: MAX_SHOWN_CHARS + 4
                }]
            )
            .is_empty()
        );
        assert_eq!(
            shown_ranges(
                &map,
                &[Range {
                    start: MAX_SHOWN_CHARS - 2,
                    end: MAX_SHOWN_CHARS + 4
                }]
            ),
            [NSRange::new(MAX_SHOWN_CHARS - 2, 2)]
        );
    }

    #[test]
    fn the_width_of_a_line_is_that_of_its_shown_text() {
        let long_tabs = "\t".repeat(MAX_SHOWN_CHARS);
        let long_wide = "ü".repeat(MAX_SHOWN_CHARS);
        for text in [
            "",
            "x",
            "\tx\r",
            "a\tb\tc",
            "grüße\r\r",
            long_tabs.as_str(),
            long_wide.as_str(),
        ] {
            let context = line(LineKind::Context, text);
            assert_eq!(shown_chars(&context), shown(&context).chars().count(), "{text:?}");
        }
        let long = line(LineKind::Added, &"a".repeat(MAX_SHOWN_CHARS * 2));
        assert_eq!(shown_chars(&long), shown(&long).chars().count());
    }

    #[test]
    fn each_hunk_brings_its_header_then_its_lines() {
        let hunk = |n: usize| Hunk {
            old_start: 1,
            old_count: 1,
            new_start: 1,
            new_count: 1,
            section: String::new(),
            lines: (0..n).map(|_| line(LineKind::Context, "x")).collect(),
        };
        let diff = FileDiff {
            old_path: Some("a".into()),
            new_path: Some("a".into()),
            change: Change::Modified,
            old_mode: None,
            new_mode: None,
            binary: false,
            hunks: vec![hunk(2), hunk(1)],
        };
        assert_eq!(
            rows(&diff),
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
}
