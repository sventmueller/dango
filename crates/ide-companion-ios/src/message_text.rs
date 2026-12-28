//! An agent's message drawn from its markdown: text runs as attributed labels, code blocks in monospaced boxes.

use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker};
use objc2_foundation::{NSAttributedString, NSMutableAttributedString};
use objc2_ui_kit::{
    NSMutableParagraphStyle, UIColor, UILayoutConstraintAxis, UIStackView, UIStackViewAlignment, UIView,
};

use crate::markdown::{Block, Span, blocks};
use crate::message_table;
use crate::styled_text::{append, paragraph, piece, selectable};
use crate::view_kit::{Text, activate, round, stack};

/// Room between paragraphs, and between list items.
const PARAGRAPH: f64 = 10.0;
const ITEM: f64 = 4.0;

pub(crate) fn message(mtm: MainThreadMarker, text: &str, base: Text, colour: &UIColor) -> Retained<UIStackView> {
    let column = stack(
        mtm,
        &[],
        UILayoutConstraintAxis::Vertical,
        PARAGRAPH,
        UIStackViewAlignment::Fill,
    );
    let run = NSMutableAttributedString::new();
    for block in blocks(text) {
        match block {
            Block::Code(code) => {
                flush(mtm, &column, &run);
                column.addArrangedSubview(&code_box(mtm, &code));
            }
            Block::Table(table) => {
                flush(mtm, &column, &run);
                column.addArrangedSubview(&message_table::view(mtm, &table, base, colour));
            }
            Block::Paragraph(spans) => append(&run, &spans, base, colour, &paragraph(0.0, PARAGRAPH)),
            Block::Heading(spans) => append(&run, &spans, Text::Headline, colour, &paragraph(0.0, ITEM)),
            Block::Item { marker, depth, spans } => {
                let indent = 16.0 * depth as f64;
                let style = paragraph(indent, ITEM);
                style.setHeadIndent(indent + if marker == "•" { 14.0 } else { 22.0 });
                let mut all = vec![Span::plain(format!("{marker} "))];
                all.extend(spans);
                append(&run, &all, base, colour, &style);
            }
        }
    }
    flush(mtm, &column, &run);
    column
}

/// Puts the text gathered in `run` into `column` and empties it.
fn flush(mtm: MainThreadMarker, column: &UIStackView, run: &NSMutableAttributedString) {
    if run.length() == 0 {
        return;
    }
    let view = selectable(
        mtm,
        &NSAttributedString::initWithAttributedString(NSAttributedString::alloc(), run),
    );
    column.addArrangedSubview(&view);
    run.setAttributedString(&NSAttributedString::new());
}

fn code_box(mtm: MainThreadMarker, code: &str) -> Retained<UIView> {
    let style = NSMutableParagraphStyle::new();
    let text = selectable(
        mtm,
        &piece(code, &Text::Footnote.mono(), &UIColor::labelColor(), None, &style),
    );
    text.setTranslatesAutoresizingMaskIntoConstraints(false);
    let view = UIView::new(mtm);
    view.setBackgroundColor(Some(&UIColor::secondarySystemBackgroundColor()));
    round(&view, 10.0);
    view.addSubview(&text);
    activate(&[
        text.topAnchor()
            .constraintEqualToAnchor_constant(&view.topAnchor(), 10.0),
        text.bottomAnchor()
            .constraintEqualToAnchor_constant(&view.bottomAnchor(), -10.0),
        text.leadingAnchor()
            .constraintEqualToAnchor_constant(&view.leadingAnchor(), 12.0),
        text.trailingAnchor()
            .constraintEqualToAnchor_constant(&view.trailingAnchor(), -12.0),
    ]);
    view
}
