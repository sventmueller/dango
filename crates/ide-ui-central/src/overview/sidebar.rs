//! The overview's rows in the sidebar, which line up with the panel's title as those of the other panels do: the way to
//! the conversation, a group's heading, and an entry's symbol with its title and second line.

use ide_ui_common::util::{activate, label, ns};
use ide_ui_common::{build, paint, panel, style, ui_size};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSImageView, NSStackViewGravity, NSView};
use splat_i18n::t;

use super::cells;
use super::rows::{Entry, Row};

const HEADING: f64 = 26.0;
const TALK: f64 = 28.0;
const ENTRY: f64 = 40.0;
/// The width of the symbols' column.
const SYMBOL: f64 = 18.0;
/// The room between an entry's title and its second line.
const LINE_GAP: f64 = 1.0;

pub(super) fn height(row: &Row) -> f64 {
    ui_size::scaled(match row {
        Row::Talk => TALK,
        Row::Heading(_) => HEADING,
        Row::Entry(_) => ENTRY,
    })
}

pub(super) fn cell(mtm: MainThreadMarker, row: &Row) -> Retained<NSView> {
    match row {
        Row::Talk => {
            let title = label(mtm, t("Gespräch"));
            ui_size::set_system_font(&title, style::BODY);
            line(mtm, ("text.bubble", &paint::text_muted()), &title, t("Gespräch"))
        }
        Row::Heading(title) => panel::section_cell(mtm, title).into_super(),
        Row::Entry(entry) => self::entry(mtm, entry),
    }
}

fn entry(mtm: MainThreadMarker, entry: &Entry) -> Retained<NSView> {
    let (title, below) = cells::texts(mtm, entry);
    let texts = build::column(mtm, LINE_GAP, &[&title, &below]);
    let symbol = (entry.line.symbol, &*cells::colour(entry.line.tone));
    let cell = line(mtm, symbol, &texts, &entry.spoken());
    cell.setToolTip(Some(&ns(&entry.told())));
    cell
}

/// `content` behind the symbol `name` in `tint`; VoiceOver reads the row as `spoken`.
fn line(mtm: MainThreadMarker, (name, tint): (&str, &NSColor), content: &NSView, spoken: &str) -> Retained<NSView> {
    let symbol = NSImageView::new(mtm);
    ui_size::follow_symbol_image(&symbol, name, "");
    symbol.setContentTintColor(Some(tint));
    let row = build::row(mtm, style::space::S, &[]);
    row.addView_inGravity(&symbol, NSStackViewGravity::Leading);
    row.addView_inGravity(content, NSStackViewGravity::Leading);
    row.setEdgeInsets(build::insets(0.0, 0.0, 0.0, style::space::S));
    activate([symbol.widthAnchor().constraintEqualToConstant(ui_size::scaled(SYMBOL))]);
    build::group(&row, spoken);
    row.into_super()
}
