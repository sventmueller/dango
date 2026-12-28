//! A table in an agent's message: a grid as wide as its texts need, which scrolls sideways where the screen is narrower.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_ui_kit::{
    NSAttributedStringNSStringDrawing, NSTextAlignment, UIColor, UIEdgeInsets, UILayoutConstraintAxis, UIScrollView,
    UIStackViewAlignment, UITextView, UIView,
};

use crate::markdown::{Side, Span, Style, Table};
use crate::styled_text::{aligned, selectable};
use crate::view_kit::{Text, activate, round, stack};

/// The widest a column gets before its texts wrap.
const WIDEST: f64 = 190.0;
/// Room beside and above the text of a cell.
const BESIDE: f64 = 10.0;
const ABOVE: f64 = 8.0;
const RULE: f64 = 0.5;

pub(crate) fn view(mtm: MainThreadMarker, table: &Table, base: Text, colour: &UIColor) -> Retained<UIView> {
    let rows: Vec<Vec<(Retained<UITextView>, f64)>> = (table.rows.iter().enumerate())
        .map(|(at, row)| {
            (row.iter().zip(&table.sides))
                .map(|(spans, side)| cell(mtm, spans, *side, (at == 0, base, colour)))
                .collect()
        })
        .collect();
    let widths: Vec<f64> = (0..table.sides.len())
        .map(|column| rows.iter().map(|row| row[column].1).fold(0.0, f64::max))
        .collect();
    let grid = stack(
        mtm,
        &[],
        UILayoutConstraintAxis::Vertical,
        0.0,
        UIStackViewAlignment::Fill,
    );
    for (at, row) in rows.iter().enumerate() {
        if at > 0 {
            grid.addArrangedSubview(&rule(mtm));
        }
        let line = stack(
            mtm,
            &[],
            UILayoutConstraintAxis::Horizontal,
            0.0,
            UIStackViewAlignment::Fill,
        );
        for ((text, _), width) in row.iter().zip(&widths) {
            activate(&[text.widthAnchor().constraintEqualToConstant(*width)]);
            line.addArrangedSubview(text);
        }
        if at == 0 {
            line.setBackgroundColor(Some(&UIColor::tertiarySystemFillColor()));
        }
        grid.addArrangedSubview(&line);
    }
    framed(mtm, &grid)
}

/// `grid` in a rounded frame no wider than the message, in which it scrolls sideways.
fn framed(mtm: MainThreadMarker, grid: &UIView) -> Retained<UIView> {
    let scroll = UIScrollView::new(mtm);
    scroll.setAlwaysBounceVertical(false);
    scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
    round(&scroll, 10.0);
    scroll.setBackgroundColor(Some(&UIColor::secondarySystemBackgroundColor()));
    grid.setTranslatesAutoresizingMaskIntoConstraints(false);
    scroll.addSubview(grid);
    let holder = UIView::new(mtm);
    holder.addSubview(&scroll);
    let content = scroll.contentLayoutGuide();
    let fits = scroll.widthAnchor().constraintEqualToAnchor(&grid.widthAnchor());
    fits.setPriority(objc2_ui_kit::UILayoutPriorityDefaultHigh);
    activate(&[
        grid.topAnchor().constraintEqualToAnchor(&content.topAnchor()),
        grid.bottomAnchor().constraintEqualToAnchor(&content.bottomAnchor()),
        grid.leadingAnchor().constraintEqualToAnchor(&content.leadingAnchor()),
        grid.trailingAnchor().constraintEqualToAnchor(&content.trailingAnchor()),
        scroll.heightAnchor().constraintEqualToAnchor(&grid.heightAnchor()),
        scroll.topAnchor().constraintEqualToAnchor(&holder.topAnchor()),
        scroll.bottomAnchor().constraintEqualToAnchor(&holder.bottomAnchor()),
        scroll.leadingAnchor().constraintEqualToAnchor(&holder.leadingAnchor()),
        scroll
            .trailingAnchor()
            .constraintLessThanOrEqualToAnchor(&holder.trailingAnchor()),
        fits,
    ]);
    holder
}

/// The text of a cell and the width it takes, at most [`WIDEST`].
fn cell(
    mtm: MainThreadMarker,
    spans: &[Span],
    side: Side,
    (header, base, colour): (bool, Text, &UIColor),
) -> (Retained<UITextView>, f64) {
    let alignment = match side {
        Side::Start => NSTextAlignment::Natural,
        Side::Centre => NSTextAlignment::Center,
        Side::End => NSTextAlignment::Right,
    };
    let mut spans = spans.to_vec();
    if header {
        for span in spans.iter_mut().filter(|span| span.style == Style::Plain) {
            span.style = Style::Bold;
        }
    }
    let base = if matches!(base, Text::Body) {
        Text::Subheadline
    } else {
        base
    };
    let text = aligned(&spans, base, colour, alignment);
    let width = text.size().width.ceil().min(WIDEST) + 2.0 * BESIDE + 1.0;
    let view = selectable(mtm, &text);
    view.setTextContainerInset(UIEdgeInsets {
        top: ABOVE,
        left: BESIDE,
        bottom: ABOVE,
        right: BESIDE,
    });
    (view, width)
}

fn rule(mtm: MainThreadMarker) -> Retained<UIView> {
    let rule = UIView::new(mtm);
    rule.setBackgroundColor(Some(&UIColor::separatorColor()));
    activate(&[rule.heightAnchor().constraintEqualToConstant(RULE)]);
    rule
}
