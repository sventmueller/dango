//! The cells of the overview and how high they are: a group's heading, and an entry's symbol, title, second line and
//! arrow. The inspector is narrow, so a text keeps to its line and its tooltip has all of it.

use ide_central::model::Tone;
use ide_ui_common::build;
use ide_ui_common::paint;
use ide_ui_common::style::{self, space};
use ide_ui_common::ui_size;
use ide_ui_common::util::{activate, auto_layout, hide_from_voiceover, label, ns, set_action, set_label};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSColor, NSFont, NSImageView, NSLayoutConstraintOrientation, NSLineBreakMode,
    NSTextField, NSView,
};
use splat_i18n::tf;

use super::rows::Entry;

/// The widest the entries' column gets.
const WIDEST: f64 = 620.0;
/// The room beside it at the least.
const MARGIN: f64 = 12.0;
/// How far a row's content keeps from the edges of its box.
pub(super) const PADDING: f64 = 10.0;
/// The width of the symbols' column.
const SYMBOL: f64 = 18.0;
const SYMBOL_GAP: f64 = 8.0;
const BUTTON_GAP: f64 = 6.0;
/// The arrow's width at the least, so it is easy to hit.
const ARROW: f64 = 16.0;
/// The room above and below an entry's texts.
const INSET: f64 = 8.0;
/// A heading's room above it, and between it and its box.
const HEADING_ABOVE: f64 = 20.0;
const HEADING_BELOW: f64 = 7.0;

/// Where the column of the entries begins in a list `width` wide, and how wide it is.
pub(super) fn column(width: f64) -> (f64, f64) {
    let room = (width - 2.0 * MARGIN).clamp(0.0, ui_size::scaled(WIDEST));
    ((width - room) / 2.0, room)
}

/// Where the texts begin in the column.
pub(super) fn text_start() -> f64 {
    PADDING + ui_size::scaled(SYMBOL) + SYMBOL_GAP
}

/// Holds `view` in the column of its cell, whose edges it keeps.
fn hold(view: &NSView, cell: &NSView) {
    let width = view
        .widthAnchor()
        .constraintEqualToAnchor_constant(&cell.widthAnchor(), -2.0 * MARGIN);
    width.setPriority(700.0);
    activate([
        width,
        view.widthAnchor()
            .constraintLessThanOrEqualToConstant(ui_size::scaled(WIDEST)),
        view.centerXAnchor().constraintEqualToAnchor(&cell.centerXAnchor()),
        view.topAnchor().constraintEqualToAnchor(&cell.topAnchor()),
        view.bottomAnchor().constraintEqualToAnchor(&cell.bottomAnchor()),
    ]);
}

fn heading_label(mtm: MainThreadMarker, title: &str) -> Retained<NSTextField> {
    let heading = label(mtm, title);
    ui_size::set_font(&heading, &NSFont::boldSystemFontOfSize(style::HEADING));
    heading.setTextColor(Some(&paint::text()));
    heading
}

pub(super) fn heading(mtm: MainThreadMarker, title: &str) -> Retained<NSView> {
    let (cell, held) = (NSView::new(mtm), NSView::new(mtm));
    let heading = heading_label(mtm, title);
    held.addSubview(&heading);
    cell.addSubview(&held);
    auto_layout(&[&held, &heading]);
    hold(&held, &cell);
    activate([
        heading.leadingAnchor().constraintEqualToAnchor(&held.leadingAnchor()),
        heading
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&held.bottomAnchor(), -ui_size::scaled(HEADING_BELOW)),
    ]);
    cell
}

pub(super) fn heading_height(mtm: MainThreadMarker, title: &str) -> f64 {
    let text = heading_label(mtm, title).intrinsicContentSize().height;
    text.ceil() + ui_size::scaled(HEADING_ABOVE + HEADING_BELOW)
}

/// Whom an entry's button tells of a press, and how.
pub(super) type Press<'a> = (&'a AnyObject, Sel);

/// The title and the second line of `entry`, each on one line.
pub(super) fn texts(mtm: MainThreadMarker, entry: &Entry) -> (Retained<NSTextField>, Retained<NSTextField>) {
    let text = |text: &str, points: f64| {
        let field = label(mtm, text);
        ui_size::set_system_font(&field, points);
        field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        field.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
        field
    };
    let below = text(&entry.below, style::SMALL);
    below.setTextColor(Some(&paint::text_muted()));
    (text(&entry.line.title, style::BODY), below)
}

pub(super) fn entry_height(mtm: MainThreadMarker, entry: &Entry) -> f64 {
    let (title, below) = texts(mtm, entry);
    let of = |field: &NSTextField| field.intrinsicContentSize().height.ceil();
    of(&title) + space::XXS + of(&below) + 2.0 * ui_size::scaled(INSET)
}

/// The arrow that opens the entry in row `row`.
fn arrow(mtm: MainThreadMarker, row: usize, entry: &Entry, (target, action): Press<'_>) -> Option<Retained<NSButton>> {
    let offer = entry.line.offer?;
    let button = NSButton::new(mtm);
    button.setBordered(false);
    button.setTitle(&ns(""));
    button.setImage(ide_ui_common::util::symbol("chevron.forward", offer.title()).as_deref());
    button.setContentTintColor(Some(&paint::icon_muted()));
    set_action(&button, target, action);
    button.setTag(row.cast_signed());
    set_label(&button, Some(&tf("{}: {}", &[offer.title(), &entry.line.title])));
    build::hug(&button);
    Some(button)
}

pub(super) fn colour(tone: Tone) -> Retained<NSColor> {
    match tone {
        Tone::Fails => paint::red(),
        Tone::Asks | Tone::Tells | Tone::Works | Tone::Quiet => paint::icon_muted(),
    }
}

/// The cell of `entry`, row `row` of the list, whose arrow carries the row as its tag.
pub(super) fn entry(mtm: MainThreadMarker, (row, entry): (usize, &Entry), press: Press<'_>) -> Retained<NSView> {
    let (cell, held) = (NSView::new(mtm), NSView::new(mtm));
    let (title, below) = texts(mtm, entry);
    let symbol = NSImageView::new(mtm);
    symbol.setImage(ide_ui_common::util::symbol(entry.line.symbol, &entry.line.state).as_deref());
    ui_size::follow_image_symbol(&symbol, style::symbol::LARGE);
    symbol.setContentTintColor(Some(&colour(entry.line.tone)));
    hide_from_voiceover(&symbol);
    let texts = build::column(mtm, space::XXS, &[&title, &below]);
    cell.addSubview(&held);
    for view in [&**symbol as &NSView, &texts] {
        held.addSubview(view);
    }
    auto_layout(&[&held, &symbol, &texts]);
    hold(&held, &cell);
    activate([
        symbol
            .centerXAnchor()
            .constraintEqualToAnchor_constant(&held.leadingAnchor(), PADDING + ui_size::scaled(SYMBOL) / 2.0),
        symbol.centerYAnchor().constraintEqualToAnchor(&held.centerYAnchor()),
        texts
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&held.leadingAnchor(), text_start()),
        texts.centerYAnchor().constraintEqualToAnchor(&held.centerYAnchor()),
    ]);
    let edge = held.trailingAnchor();
    if let Some(arrow) = arrow(mtm, row, entry, press) {
        held.addSubview(&arrow);
        auto_layout(&[&arrow]);
        activate([
            arrow.trailingAnchor().constraintEqualToAnchor_constant(&edge, -PADDING),
            arrow.centerYAnchor().constraintEqualToAnchor(&held.centerYAnchor()),
            arrow
                .widthAnchor()
                .constraintGreaterThanOrEqualToConstant(ui_size::scaled(ARROW)),
            arrow
                .heightAnchor()
                .constraintEqualToAnchor_multiplier(&held.heightAnchor(), 0.8),
            texts
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&arrow.leadingAnchor(), -BUTTON_GAP),
        ]);
    } else {
        activate([texts.trailingAnchor().constraintEqualToAnchor_constant(&edge, -PADDING)]);
    }
    cell.setToolTip(Some(&ns(&entry.told())));
    cell.setAccessibilityElement(true);
    build::group(&cell, &entry.spoken());
    cell
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_column_is_centred_and_keeps_its_margins_in_a_narrow_window() {
        assert_eq!(column(1000.0), (190.0, 620.0));
        assert_eq!(column(400.0), (12.0, 376.0));
        assert_eq!(column(10.0), (5.0, 0.0));
    }
}
