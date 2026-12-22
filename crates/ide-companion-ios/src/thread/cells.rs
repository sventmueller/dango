//! The rows of a thread's history: the user's bubbles, the agent's messages, thoughts, tool calls, to-dos and notices.

use std::collections::HashMap;
use std::path::PathBuf;

use ide_companion::{Line, Role, Step, without_images};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{
    NSLineBreakMode, UIActivityIndicatorView, UIActivityIndicatorViewStyle, UIBackgroundConfiguration, UIColor,
    UIImage, UILayoutConstraintAxis, UIStackView, UIStackViewAlignment, UITableViewCell, UITableViewCellSelectionStyle,
    UITableViewCellStyle, UIView,
};
use splat_i18n::{t, tf};

use super::attach::{picture, tile};
use super::text::{inline, message};
use crate::feed::{Row, Sending};
use crate::markdown::{Mark, checklist, spans};
use crate::view_kit::{Text, activate, hug, label, round, stack, symbol};
use ide_companion::prompts::Unsent;

/// Where a row's view sits between the cell's margins.
enum Place {
    Full,
    Trailing,
    Centre,
}

/// The cell of `row`; a thought shows its text when `expanded`, a group of tool calls points down.
pub(super) fn cell(
    mtm: MainThreadMarker,
    row: &Row,
    expanded: bool,
    thumbs: &HashMap<PathBuf, Retained<UIImage>>,
) -> Retained<UITableViewCell> {
    let (view, place, room) = match row {
        Row::Prompt {
            text, images, state, ..
        } => {
            let pictures = images
                .iter()
                .filter_map(|path| thumbs.get(path).cloned().or_else(|| picture(path)))
                .collect::<Vec<_>>();
            (bubble(mtm, text, &pictures, Some(state.clone())), Place::Trailing, 10.0)
        }
        Row::Trimmed => (trimmed(mtm), Place::Centre, 8.0),
        Row::Tools { count, unfinished, .. } => (tools(mtm, *count, *unfinished, expanded), Place::Full, 10.0),
        // The thread's controller makes this row, whose tiles act on it.
        Row::Pictures { .. } => (UIView::new(mtm), Place::Full, 0.0),
        Row::Compacting => (
            step(mtm, &spinner(mtm), t("Verdichtet den Kontext …")),
            Place::Full,
            10.0,
        ),
        Row::Line(line) => match line.role {
            Role::User => (user(mtm, line, thumbs), Place::Trailing, 10.0),
            Role::Agent => (
                message(mtm, &line.text, Text::Body, &UIColor::labelColor()).into_super(),
                Place::Full,
                10.0,
            ),
            Role::Thought => (thought(mtm, line, expanded), Place::Full, 10.0),
            Role::Tool => (tool(mtm, line), Place::Full, 4.0),
            Role::Todos => (todos(mtm, &line.text), Place::Full, 8.0),
            Role::Notice => (notice(mtm, &line.text), Place::Centre, 8.0),
            Role::Request => (
                step(
                    mtm,
                    &symbol_view(mtm, "hand.raised", &UIColor::secondaryLabelColor()),
                    &line.text,
                ),
                Place::Full,
                4.0,
            ),
        },
    };
    around(mtm, &view, &place, room)
}

/// The cell of the pictures in `strip`.
pub(super) fn pictures(mtm: MainThreadMarker, strip: &UIView) -> Retained<UITableViewCell> {
    around(mtm, strip, &Place::Full, 8.0)
}

/// A cell with `view` at `place`, `room` points from its top and bottom.
fn around(mtm: MainThreadMarker, view: &UIView, place: &Place, room: f64) -> Retained<UITableViewCell> {
    let cell = UITableViewCell::initWithStyle_reuseIdentifier(
        UITableViewCell::alloc(mtm),
        UITableViewCellStyle::Default,
        None,
    );
    cell.setSelectionStyle(UITableViewCellSelectionStyle::None);
    cell.setBackgroundConfiguration(Some(&UIBackgroundConfiguration::clearConfiguration(mtm)));
    let content = cell.contentView();
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    content.addSubview(view);
    let margins = content.layoutMarginsGuide();
    let (leading, trailing) = match place {
        Place::Full => (
            view.leadingAnchor().constraintEqualToAnchor(&margins.leadingAnchor()),
            view.trailingAnchor().constraintEqualToAnchor(&margins.trailingAnchor()),
        ),
        Place::Trailing => (
            view.leadingAnchor()
                .constraintGreaterThanOrEqualToAnchor_constant(&margins.leadingAnchor(), 48.0),
            view.trailingAnchor().constraintEqualToAnchor(&margins.trailingAnchor()),
        ),
        Place::Centre => (
            view.leadingAnchor()
                .constraintGreaterThanOrEqualToAnchor(&margins.leadingAnchor()),
            view.centerXAnchor().constraintEqualToAnchor(&margins.centerXAnchor()),
        ),
    };
    activate(&[
        view.topAnchor()
            .constraintEqualToAnchor_constant(&content.topAnchor(), room),
        view.bottomAnchor()
            .constraintEqualToAnchor_constant(&content.bottomAnchor(), -room),
        leading,
        trailing,
    ]);
    cell
}

/// The user's message in a tinted bubble under the thumbnails of its `images`; one that is still `sending` dimmed, with
/// how far it got under it.
fn bubble(
    mtm: MainThreadMarker,
    text: &str,
    images: &[Retained<UIImage>],
    sending: Option<Sending>,
) -> Retained<UIView> {
    let failed = sending.as_ref().is_some_and(|state| state.retries() || state.recalls());
    let (fill, ink) = if failed {
        (UIColor::systemGray5Color(), UIColor::labelColor())
    } else {
        (UIColor::tintColor(), UIColor::whiteColor())
    };
    let words = label(mtm, text.trim(), &Text::Body.font(), &ink, 0);
    words.setTranslatesAutoresizingMaskIntoConstraints(false);
    let bubble = UIView::new(mtm);
    bubble.setBackgroundColor(Some(&fill));
    round(&bubble, 18.0);
    bubble.addSubview(&words);
    activate(&[
        words
            .topAnchor()
            .constraintEqualToAnchor_constant(&bubble.topAnchor(), 8.0),
        words
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&bubble.bottomAnchor(), -8.0),
        words
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&bubble.leadingAnchor(), 13.0),
        words
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&bubble.trailingAnchor(), -13.0),
    ]);
    let tiles: Vec<Retained<UIView>> = images.iter().map(|image| tile(mtm, image)).collect();
    let tiles: Vec<&UIView> = tiles.iter().map(|tile| &**tile).collect();
    let row = stack(
        mtm,
        &tiles,
        UILayoutConstraintAxis::Horizontal,
        6.0,
        UIStackViewAlignment::Center,
    );
    row.setHidden(tiles.is_empty());
    bubble.setHidden(text.trim().is_empty());
    let Some(state) = sending else {
        if tiles.is_empty() {
            return bubble;
        }
        return stack(
            mtm,
            &[&row, &bubble],
            UILayoutConstraintAxis::Vertical,
            4.0,
            UIStackViewAlignment::Trailing,
        )
        .into_super();
    };
    let (note, colour) = match &state {
        Sending::Pending => (t("Wird gesendet …").to_owned(), UIColor::secondaryLabelColor()),
        Sending::Failed(why) if !why.is_empty() => (why.clone(), UIColor::systemRedColor()),
        Sending::Failed(_) => (t("Nicht gesendet").to_owned(), UIColor::systemRedColor()),
        Sending::Refused(why) => (tf("Abgelehnt: {}", &[why]), UIColor::systemRedColor()),
        Sending::Unclear => (t("Unklar, ob angekommen").to_owned(), UIColor::systemOrangeColor()),
        Sending::Unsent(why) => (unsent(*why).to_owned(), UIColor::systemRedColor()),
        Sending::Queued => (
            t("Wartet auf die Antwort zur Anfrage").to_owned(),
            UIColor::secondaryLabelColor(),
        ),
    };
    if matches!(state, Sending::Pending | Sending::Queued) {
        bubble.setAlpha(0.6);
        row.setAlpha(0.6);
    }
    let note = label(mtm, &note, &Text::Caption.font(), &colour, 3);
    let offer = if state.recalls() {
        t("Ins Eingabefeld übernehmen")
    } else {
        t("Erneut senden")
    };
    let again = label(mtm, offer, &Text::Caption.font(), &UIColor::tintColor(), 1);
    again.setHidden(!state.retries() && !state.recalls());
    stack(
        mtm,
        &[&row, &bubble, &note, &again],
        UILayoutConstraintAxis::Vertical,
        4.0,
        UIStackViewAlignment::Trailing,
    )
    .into_super()
}

/// A user line in its bubble, under the photos this iPhone kept of it in place of the note that names them.
fn user(mtm: MainThreadMarker, line: &Line, thumbs: &HashMap<PathBuf, Retained<UIImage>>) -> Retained<UIView> {
    let photos: Vec<Retained<UIImage>> = (line.command.as_deref())
        .zip(crate::sent_images::folder())
        .map(|(command, folder)| crate::sent_images::files(&folder, command))
        .unwrap_or_default()
        .iter()
        .map_while(|path| thumbs.get(path).cloned())
        .collect();
    if photos.is_empty() {
        return bubble(mtm, &line.text, &[], None);
    }
    bubble(mtm, without_images(&line.text), &photos, None)
}

/// What the row of a prompt that can no longer go under its id says.
fn unsent(why: Unsent) -> &'static str {
    match why {
        Unsent::Expired => t("Nicht gesendet: abgelaufen"),
        Unsent::ImageGone => t("Nicht gesendet: Bild fehlt"),
        Unsent::Unclear => t("Unklar, ob angekommen"),
    }
}

/// A quiet heading such as "Denkprozess ›", whose chevron points down while what it stands for is `expanded`.
fn disclosure(mtm: MainThreadMarker, title: &str, expanded: bool) -> Retained<UIStackView> {
    let chevron = if expanded { "chevron.down" } else { "chevron.right" };
    let words = label(mtm, title, &Text::Body.font(), &UIColor::secondaryLabelColor(), 1);
    words.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    stack(
        mtm,
        &[
            &words,
            &symbol(mtm, chevron, &UIColor::secondaryLabelColor(), Text::Footnote),
        ],
        UILayoutConstraintAxis::Horizontal,
        6.0,
        UIStackViewAlignment::Center,
    )
}

/// A thought: a quiet heading, and its text below when expanded.
fn thought(mtm: MainThreadMarker, line: &Line, expanded: bool) -> Retained<UIView> {
    let title = if line.streaming {
        t("Denkt …")
    } else {
        t("Denkprozess")
    };
    let column = stack(
        mtm,
        &[&disclosure(mtm, title, expanded)],
        UILayoutConstraintAxis::Vertical,
        6.0,
        UIStackViewAlignment::Leading,
    );
    if expanded {
        column.addArrangedSubview(&message(
            mtm,
            &line.text,
            Text::Footnote,
            &UIColor::secondaryLabelColor(),
        ));
    }
    column.into_super()
}

/// Tool calls in a row as one heading: how many ran, and how many of them still run.
fn tools(mtm: MainThreadMarker, count: usize, unfinished: usize, expanded: bool) -> Retained<UIView> {
    let mut title = tf("{} Befehle ausgeführt", &[&count.to_string()]);
    if unfinished > 0 {
        let n = unfinished.to_string();
        let running = if unfinished == 1 {
            tf("{} läuft noch", &[&n])
        } else {
            tf("{} laufen noch", &[&n])
        };
        title = format!("{title} · {running}");
    }
    stack(
        mtm,
        &[&disclosure(mtm, &title, expanded)],
        UILayoutConstraintAxis::Vertical,
        0.0,
        UIStackViewAlignment::Leading,
    )
    .into_super()
}

fn symbol_view(mtm: MainThreadMarker, name: &str, tint: &UIColor) -> Retained<UIView> {
    symbol(mtm, name, tint, Text::Subheadline).into_super()
}

/// A tool call: a spinner while it runs, else a symbol for where it stands.
fn tool(mtm: MainThreadMarker, line: &Line) -> Retained<UIView> {
    let status: Retained<UIView> = match line.tool.unwrap_or(Step::Done) {
        Step::Running => spinner(mtm),
        Step::Pending => symbol_view(mtm, "circle", &UIColor::tertiaryLabelColor()),
        Step::Done => symbol_view(mtm, "checkmark.circle.fill", &UIColor::systemGreenColor()),
        Step::Failed => symbol_view(mtm, "xmark.circle.fill", &UIColor::systemRedColor()),
    };
    step(mtm, &status, &line.text)
}

/// The small spinner of something under way.
fn spinner(mtm: MainThreadMarker) -> Retained<UIView> {
    let spinner = UIActivityIndicatorView::initWithActivityIndicatorStyle(
        UIActivityIndicatorView::alloc(mtm),
        UIActivityIndicatorViewStyle::Medium,
    );
    spinner.startAnimating();
    hug(&spinner);
    spinner.into_super()
}

/// A compact row: `status` in a column of its own, then `text` dimmed.
fn step(mtm: MainThreadMarker, status: &UIView, text: &str) -> Retained<UIView> {
    let slot = UIView::new(mtm);
    status.setTranslatesAutoresizingMaskIntoConstraints(false);
    slot.addSubview(status);
    activate(&[
        slot.widthAnchor().constraintEqualToConstant(22.0),
        status.centerXAnchor().constraintEqualToAnchor(&slot.centerXAnchor()),
        status.centerYAnchor().constraintEqualToAnchor(&slot.centerYAnchor()),
        slot.heightAnchor()
            .constraintGreaterThanOrEqualToAnchor(&status.heightAnchor()),
    ]);
    let words = label(mtm, text, &Text::Subheadline.font(), &UIColor::secondaryLabelColor(), 2);
    words.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    stack(
        mtm,
        &[&slot, &words],
        UILayoutConstraintAxis::Horizontal,
        8.0,
        UIStackViewAlignment::Center,
    )
    .into_super()
}

/// The agent's to-do list as a checklist on a card.
fn todos(mtm: MainThreadMarker, text: &str) -> Retained<UIView> {
    let column = stack(
        mtm,
        &[],
        UILayoutConstraintAxis::Vertical,
        8.0,
        UIStackViewAlignment::Fill,
    );
    for (mark, item) in checklist(text) {
        let (name, tint, colour) = match mark {
            Mark::Done => (
                "checkmark.circle.fill",
                UIColor::systemGreenColor(),
                UIColor::secondaryLabelColor(),
            ),
            Mark::Doing => ("circle.dotted.circle", UIColor::tintColor(), UIColor::labelColor()),
            Mark::Open => ("circle", UIColor::tertiaryLabelColor(), UIColor::labelColor()),
        };
        let words = label(mtm, "", &Text::Subheadline.font(), &colour, 0);
        words.setAttributedText(Some(&inline(&spans(&item), Text::Subheadline, &colour)));
        let row = stack(
            mtm,
            &[&symbol(mtm, name, &tint, Text::Subheadline), &words],
            UILayoutConstraintAxis::Horizontal,
            10.0,
            UIStackViewAlignment::FirstBaseline,
        );
        column.addArrangedSubview(&row);
    }
    column.setLayoutMarginsRelativeArrangement(true);
    column.setDirectionalLayoutMargins(objc2_ui_kit::NSDirectionalEdgeInsets {
        top: 12.0,
        leading: 14.0,
        bottom: 12.0,
        trailing: 14.0,
    });
    column.setBackgroundColor(Some(&UIColor::secondarySystemBackgroundColor()));
    round(&column, 14.0);
    column.into_super()
}

/// A status line such as an error or a retry, centred and small.
/// The quiet line above a thread whose older entries were left out (E406).
fn trimmed(mtm: MainThreadMarker) -> Retained<UIView> {
    let dim = UIColor::secondaryLabelColor();
    let words = label(mtm, t("Ältere Einträge fehlen hier"), &Text::Footnote.font(), &dim, 0);
    stack(
        mtm,
        &[&symbol(mtm, "clock.arrow.circlepath", &dim, Text::Footnote), &words],
        UILayoutConstraintAxis::Horizontal,
        6.0,
        UIStackViewAlignment::FirstBaseline,
    )
    .into_super()
}

fn notice(mtm: MainThreadMarker, text: &str) -> Retained<UIView> {
    let dim = UIColor::secondaryLabelColor();
    let words = label(mtm, text, &Text::Footnote.font(), &dim, 0);
    stack(
        mtm,
        &[&symbol(mtm, "info.circle", &dim, Text::Footnote), &words],
        UILayoutConstraintAxis::Horizontal,
        6.0,
        UIStackViewAlignment::FirstBaseline,
    )
    .into_super()
}
