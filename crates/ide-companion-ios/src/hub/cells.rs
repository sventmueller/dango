//! The cells of the hub's list.

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{
    NSObjectUIAccessibility, UIActivityIndicatorView, UIActivityIndicatorViewStyle, UIApplication, UIButton,
    UIButtonConfiguration, UIButtonConfigurationCornerStyle, UIColor, UIContentSizeCategoryIsAccessibilityCategory,
    UIFont, UIFontDescriptorSymbolicTraits, UILayoutConstraintAxis, UIListContentConfiguration, UIStackView,
    UIStackViewAlignment, UIStackViewDistribution, UITableViewCell, UITableViewCellAccessoryType,
    UITableViewCellSelectionStyle, UIView,
};
use splat_i18n::{t, tf};

use super::{HubController, Tap};
use crate::appearance::{ns, symbol as image};
use crate::hub_model::cards::{self, Act, CardView};
use crate::hub_model::pages::Area;
use crate::hub_model::rows::{Going, Look, Row, To};
use crate::message_text::message;
use crate::screen;
use crate::ui_helpers::action;
use crate::view_kit::{Text, activate, label, stack, symbol};

/// What the cards' buttons go by.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Hand {
    /// What shows is what the Mac has, so the user may decide on it.
    pub(super) current: bool,
    /// The card being decided and the button that did.
    pub(super) busy: Option<(u64, Tap)>,
}

pub(super) fn cell(hub: &HubController, row: &Row, hand: &Hand) -> Retained<UITableViewCell> {
    let mtm = hub.mtm();
    match row {
        Row::Stale(line) => plain(mtm, "clock.arrow.circlepath", &UIColor::secondaryLabelColor(), line),
        Row::NothingWaits => {
            let line = t("Nichts wartet auf dich.");
            plain(mtm, "checkmark.circle", &UIColor::secondaryLabelColor(), line)
        }
        Row::NothingRuns => plain(
            mtm,
            "moon.zzz",
            &UIColor::secondaryLabelColor(),
            t("Gerade arbeitet kein Agent."),
        ),
        Row::Silence => {
            let line = t("Frag, was ansteht, oder gib einen Auftrag.");
            plain(
                mtm,
                "bubble.left.and.text.bubble.right",
                &UIColor::secondaryLabelColor(),
                line,
            )
        }
        Row::File { name, size, .. } => leading(
            mtm,
            "paperclip",
            &UIColor::tintColor(),
            (name, &screen::size(*size)),
            true,
        ),
        Row::Small { symbol, look, text, .. } => plain(mtm, symbol, &colour(*look), text),
        Row::Lead {
            symbol,
            look,
            title,
            below,
            to,
            ..
        } => leading(mtm, symbol, &colour(*look), (title, below), !matches!(to, To::Told(_))),
        Row::All(Area::Tasks) => link(mtm, t("Alle Aufgaben zeigen")),
        Row::All(_) => link(mtm, t("Alle Automationen zeigen")),
        Row::Earlier => link(mtm, t("Frühere zeigen")),
        Row::Marked(words) => plain(mtm, "hand.raised", &UIColor::systemOrangeColor(), words),
        Row::Text { who, own, text, .. } => said(mtm, who, *own, text),
        Row::Going { text, going, .. } => on_its_way(mtm, text, going),
        Row::Works => works(mtm),
        Row::Card(card) => of_card(hub, card, hand),
    }
}

pub(super) fn colour(look: Look) -> Retained<UIColor> {
    match look {
        Look::Asks => UIColor::systemOrangeColor(),
        Look::Failed => UIColor::systemRedColor(),
        Look::Works => UIColor::tintColor(),
        Look::Quiet => UIColor::secondaryLabelColor(),
    }
}

fn plain(mtm: MainThreadMarker, symbol: &str, tint: &UIColor, text: &str) -> Retained<UITableViewCell> {
    let content = UIListContentConfiguration::cellConfiguration(mtm);
    content.setText(Some(&ns(text)));
    let words = content.textProperties();
    words.setFont(&Text::Subheadline.font());
    words.setColor(&UIColor::secondaryLabelColor());
    words.setNumberOfLines(0);
    image(&content, symbol, tint);
    of(mtm, &content)
}

/// A row that leads to `title`, with `below` under it.
fn leading(
    mtm: MainThreadMarker,
    symbol: &str,
    tint: &UIColor,
    (title, below): (&str, &str),
    opens: bool,
) -> Retained<UITableViewCell> {
    let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
    content.setText(Some(&ns(title)));
    content.textProperties().setNumberOfLines(3);
    content.setSecondaryText(Some(&ns(below)));
    let second = content.secondaryTextProperties();
    second.setColor(&UIColor::secondaryLabelColor());
    second.setNumberOfLines(6);
    image(&content, symbol, tint);
    let cell = of(mtm, &content);
    if opens {
        cell.setAccessoryType(UITableViewCellAccessoryType::DisclosureIndicator);
    }
    cell.setSelectionStyle(UITableViewCellSelectionStyle::Default);
    cell
}

/// A row that shows more of a kind.
fn link(mtm: MainThreadMarker, title: &str) -> Retained<UITableViewCell> {
    let content = UIListContentConfiguration::cellConfiguration(mtm);
    content.setText(Some(&ns(title)));
    content.textProperties().setColor(&UIColor::tintColor());
    let cell = of(mtm, &content);
    cell.setSelectionStyle(UITableViewCellSelectionStyle::Default);
    cell
}

fn of(mtm: MainThreadMarker, content: &UIListContentConfiguration) -> Retained<UITableViewCell> {
    let cell = UITableViewCell::new(mtm);
    cell.setContentConfiguration(Some(ProtocolObject::from_ref(content)));
    cell.setSelectionStyle(UITableViewCellSelectionStyle::None);
    cell
}

/// A cell that holds `column` within its margins.
fn holding(mtm: MainThreadMarker, column: &UIView) -> Retained<UITableViewCell> {
    let cell = UITableViewCell::new(mtm);
    cell.setSelectionStyle(UITableViewCellSelectionStyle::None);
    let content = cell.contentView();
    column.setTranslatesAutoresizingMaskIntoConstraints(false);
    content.addSubview(column);
    let guide = content.layoutMarginsGuide();
    activate(&[
        column.topAnchor().constraintEqualToAnchor(&guide.topAnchor()),
        column.bottomAnchor().constraintEqualToAnchor(&guide.bottomAnchor()),
        column.leadingAnchor().constraintEqualToAnchor(&guide.leadingAnchor()),
        column.trailingAnchor().constraintEqualToAnchor(&guide.trailingAnchor()),
    ]);
    cell
}

fn column(mtm: MainThreadMarker, views: &[&UIView], spacing: f64) -> Retained<UIStackView> {
    let axis = UILayoutConstraintAxis::Vertical;
    stack(mtm, views, axis, spacing, UIStackViewAlignment::Fill)
}

fn bold(text: Text) -> Retained<UIFont> {
    text.with(UIFontDescriptorSymbolicTraits::TraitBold)
}

fn said(mtm: MainThreadMarker, who: &str, own: bool, text: &str) -> Retained<UITableViewCell> {
    let tint = if own {
        UIColor::tintColor()
    } else {
        UIColor::secondaryLabelColor()
    };
    let who = label(mtm, who, &bold(Text::Footnote), &tint, 1);
    let words: Retained<UIView> = if own {
        label(mtm, text, &Text::Body.font(), &UIColor::labelColor(), 0).into_super()
    } else {
        message(mtm, text, Text::Body, &UIColor::labelColor()).into_super()
    };
    if text.is_empty() {
        return holding(mtm, &who);
    }
    holding(mtm, &column(mtm, &[&who, &words], 4.0))
}

fn on_its_way(mtm: MainThreadMarker, text: &str, going: &Going) -> Retained<UITableViewCell> {
    let quiet = UIColor::secondaryLabelColor();
    let (name, tint, state) = match going {
        Going::Waits => ("clock", quiet, t("Geht hinaus, sobald der Mac antwortet").to_owned()),
        Going::Sending => ("arrow.up.circle", quiet, t("Wird gesendet …").to_owned()),
        Going::Refused(why) => (
            "exclamationmark.circle",
            UIColor::systemRedColor(),
            tf("Nicht gesendet: {}", &[why]),
        ),
    };
    let who = label(mtm, t("Du"), &bold(Text::Footnote), &UIColor::tintColor(), 1);
    let words = label(mtm, text, &Text::Body.font(), &UIColor::secondaryLabelColor(), 0);
    let state = line(mtm, name, &tint, &state);
    holding(mtm, &column(mtm, &[&who, &words, &state], 4.0))
}

fn works(mtm: MainThreadMarker) -> Retained<UITableViewCell> {
    let wheel = UIActivityIndicatorView::initWithActivityIndicatorStyle(
        UIActivityIndicatorView::alloc(mtm),
        UIActivityIndicatorViewStyle::Medium,
    );
    wheel.startAnimating();
    let font = Text::Subheadline.font();
    let words = label(
        mtm,
        t("Der Agent arbeitet …"),
        &font,
        &UIColor::secondaryLabelColor(),
        0,
    );
    crate::view_kit::hug(&wheel);
    let axis = UILayoutConstraintAxis::Horizontal;
    let row = stack(mtm, &[&wheel, &words], axis, 8.0, UIStackViewAlignment::Center);
    holding(mtm, &row)
}

/// `text` in the small style behind the symbol `name`.
fn line(mtm: MainThreadMarker, name: &str, tint: &UIColor, text: &str) -> Retained<UIView> {
    let picture = symbol(mtm, name, tint, Text::Footnote);
    let words = label(mtm, text, &Text::Footnote.font(), &UIColor::secondaryLabelColor(), 0);
    let axis = UILayoutConstraintAxis::Horizontal;
    stack(mtm, &[&picture, &words], axis, 6.0, UIStackViewAlignment::FirstBaseline).into_super()
}

fn of_card(hub: &HubController, card: &CardView, hand: &Hand) -> Retained<UITableViewCell> {
    let mtm = hub.mtm();
    let title = label(mtm, &card.title, &Text::Headline.font(), &UIColor::labelColor(), 0);
    let picture = symbol(mtm, card.symbol, &UIColor::tintColor(), Text::Headline);
    let axis = UILayoutConstraintAxis::Horizontal;
    let head = stack(mtm, &[&picture, &title], axis, 8.0, UIStackViewAlignment::FirstBaseline);
    let all = column(mtm, &[&head], 8.0);
    for fact in &card.facts {
        let font = Text::Subheadline.font();
        all.addArrangedSubview(&label(mtm, fact, &font, &UIColor::secondaryLabelColor(), 0));
    }
    if !card.text.is_empty() {
        all.addArrangedSubview(&label(mtm, &card.text, &Text::Body.font(), &UIColor::labelColor(), 0));
    }
    for mark in &card.marks {
        all.addArrangedSubview(&line(mtm, "hand.raised", &UIColor::systemOrangeColor(), mark));
    }
    if !card.note.is_empty() {
        all.addArrangedSubview(&line(mtm, "info.circle", &UIColor::secondaryLabelColor(), &card.note));
    }
    if let Some(outcome) = &card.outcome {
        let tint = if outcome.fails {
            UIColor::systemRedColor()
        } else {
            UIColor::secondaryLabelColor()
        };
        all.addArrangedSubview(&line(mtm, outcome.symbol, &tint, &outcome.text));
    }
    decide(hub, card, hand, &all);
    holding(mtm, &all)
}

/// Puts what the user can do with `card` at the end of `all`.
fn decide(hub: &HubController, card: &CardView, hand: &Hand, all: &UIStackView) {
    let mtm = hub.mtm();
    let button = |title: &str, filled: bool, tap: Tap| button(hub, card, hand, (title, filled), tap);
    let row = match &card.act {
        Act::Decided => return,
        Act::Elsewhere => {
            let words = t("Diese Karte kann erst eine neuere App entscheiden. Sieh sie am Mac an.");
            all.addArrangedSubview(&line(mtm, "macbook", &UIColor::secondaryLabelColor(), words));
            return;
        }
        Act::Choose(fits) => {
            let choices = column(mtm, &[], 8.0);
            for fit in fits {
                let tap = Tap::Project(fit.workspace.clone());
                choices.addArrangedSubview(&button(&cards::named(fit), false, tap));
            }
            choices.addArrangedSubview(&button(t("Verwerfen"), false, Tap::Discard));
            choices
        }
        Act::Decide(title) => {
            let size = UIApplication::sharedApplication(mtm).preferredContentSizeCategory();
            let axis = if UIContentSizeCategoryIsAccessibilityCategory(&size) {
                UILayoutConstraintAxis::Vertical
            } else {
                UILayoutConstraintAxis::Horizontal
            };
            let discard = button(t("Verwerfen"), false, Tap::Discard);
            let go = button(title, true, Tap::Go);
            let row = stack(mtm, &[&discard, &go], axis, 8.0, UIStackViewAlignment::Fill);
            row.setDistribution(UIStackViewDistribution::FillEqually);
            row
        }
    };
    all.addArrangedSubview(&row);
    if !hand.current {
        let words = t("Entscheiden kannst du, sobald der Mac wieder antwortet.");
        all.addArrangedSubview(&line(mtm, "wifi.slash", &UIColor::secondaryLabelColor(), words));
    }
}

fn button(
    hub: &HubController,
    card: &CardView,
    hand: &Hand,
    (title, filled): (&str, bool),
    tap: Tap,
) -> Retained<UIButton> {
    let mtm = hub.mtm();
    let config = if filled {
        UIButtonConfiguration::filledButtonConfiguration(mtm)
    } else {
        UIButtonConfiguration::grayButtonConfiguration(mtm)
    };
    config.setTitle(Some(&ns(title)));
    config.setCornerStyle(UIButtonConfigurationCornerStyle::Capsule);
    let busy = hand.busy.as_ref();
    config.setShowsActivityIndicator(busy.is_some_and(|(id, by)| *id == card.id && *by == tap));
    let shown = card.clone();
    let action = action(hub, move |hub: &HubController| hub.decide(&shown, &tap));
    let button = UIButton::buttonWithConfiguration_primaryAction(&config, Some(&action));
    button.setEnabled(hand.current && busy.is_none());
    button.setAccessibilityLabel(Some(&ns(&format!("{title}, {}", card.title))), mtm);
    activate(&[button.heightAnchor().constraintGreaterThanOrEqualToConstant(44.0)]);
    button
}
