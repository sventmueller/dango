//! The rows of the order screen.

use std::cell::RefCell;

use ide_companion::{Change, DECLINED_ANSWER, FileChange, OrderAction, OrderCheck, OrderRequest, OrderView, Status};
use objc2::rc::{Retained, Weak};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{
    NSLineBreakMode, NSObjectUIAccessibility, UIBackgroundConfiguration, UIButton, UIButtonConfiguration,
    UIButtonConfigurationCornerStyle, UIButtonConfigurationSize, UIButtonType, UIColor, UIContentSizeCategoryAdjusting,
    UIControlEvents, UIFontDescriptorSymbolicTraits, UILayoutConstraintAxis, UIListContentConfiguration, UIStackView,
    UIStackViewAlignment, UIStackViewDistribution, UITableView, UITableViewCell, UITableViewCellSelectionStyle,
    UITableViewCellStyle, UITextBorderStyle, UITextField, UIView,
};
use splat_i18n::t;

use super::OrderController;
use crate::appearance::{cell, ns, status_colour, status_text, symbol};
use crate::order_model::action_title;
use crate::ui_helpers::action;
use crate::view_kit::{Text, activate, label, stack, symbol as image_view};

fn status_symbol(status: Status) -> &'static str {
    match status {
        Status::Running => "play.circle.fill",
        Status::Waiting => "hand.raised.circle.fill",
        Status::Idle => "checkmark.circle",
        Status::Failed => "xmark.octagon.fill",
    }
}

pub(super) fn state(table: &UITableView, view: &OrderView, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
    let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
    let words = if view.state.is_empty() {
        status_text(view.status)
    } else {
        &view.state
    };
    content.setText(Some(&ns(words)));
    if view.state.is_empty() {
        content.setSecondaryText(Some(&ns(&crate::appearance::status_word(view.status))));
    }
    content.secondaryTextProperties().setColor(&status_colour(view.status));
    symbol(&content, status_symbol(view.status), &status_colour(view.status));
    cell(table, &content, false, mtm)
}

/// A cell without reuse that holds `view` inside its margins.
pub(super) fn holding(view: &UIView, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
    let cell = UITableViewCell::initWithStyle_reuseIdentifier(
        UITableViewCell::alloc(mtm),
        UITableViewCellStyle::Default,
        None,
    );
    cell.setSelectionStyle(UITableViewCellSelectionStyle::None);
    let content = cell.contentView();
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    content.addSubview(view);
    let margins = content.layoutMarginsGuide();
    activate(&[
        view.topAnchor().constraintEqualToAnchor(&margins.topAnchor()),
        view.bottomAnchor().constraintEqualToAnchor(&margins.bottomAnchor()),
        view.leadingAnchor().constraintEqualToAnchor(&margins.leadingAnchor()),
        view.trailingAnchor().constraintEqualToAnchor(&margins.trailingAnchor()),
    ]);
    cell
}

/// The description's cell, reusing the view in `cache` while the text is the same.
pub(super) fn description(
    cache: &RefCell<Option<(String, Retained<UIView>)>>,
    text: &str,
    mtm: MainThreadMarker,
) -> Retained<UITableViewCell> {
    let mut cache = cache.borrow_mut();
    let message = match &*cache {
        Some((shown, message)) if shown == text => message.clone(),
        _ => {
            let message = crate::message_text::message(mtm, text, Text::Body, &UIColor::labelColor()).into_super();
            *cache = Some((text.to_owned(), message.clone()));
            message
        }
    };
    holding(&message, mtm)
}

pub(super) fn criterion(table: &UITableView, text: &str, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
    let content = UIListContentConfiguration::cellConfiguration(mtm);
    content.setText(Some(&ns(text)));
    symbol(&content, "checklist", &UIColor::secondaryLabelColor());
    cell(table, &content, false, mtm)
}

pub(super) fn check(table: &UITableView, check: &OrderCheck, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
    let content = UIListContentConfiguration::valueCellConfiguration(mtm);
    content.setText(Some(&ns(&check.name)));
    let (name, colour, words) = if check.passed {
        ("checkmark.circle.fill", UIColor::systemGreenColor(), t("Bestanden"))
    } else {
        ("xmark.circle.fill", UIColor::systemRedColor(), t("Fehlgeschlagen"))
    };
    content.setSecondaryText(Some(&ns(words)));
    symbol(&content, name, &colour);
    cell(table, &content, false, mtm)
}

/// What `change` is called and the symbol and colour of its row.
pub(crate) fn change_look(change: Change) -> (&'static str, &'static str, Retained<UIColor>) {
    match change {
        Change::Added => (t("Hinzugefügt"), "plus.circle.fill", UIColor::systemGreenColor()),
        Change::Modified => (t("Geändert"), "pencil.circle.fill", UIColor::systemOrangeColor()),
        Change::Deleted => (t("Gelöscht"), "minus.circle.fill", UIColor::systemRedColor()),
        Change::Renamed => (t("Umbenannt"), "arrow.right.circle.fill", UIColor::systemBlueColor()),
        Change::Untracked => (
            t("Nicht versioniert"),
            "questionmark.circle.fill",
            UIColor::systemGrayColor(),
        ),
    }
}

pub(super) fn file(table: &UITableView, file: &FileChange, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
    let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
    content.setText(Some(&ns(&file.path)));
    content.textProperties().setFont(&Text::Subheadline.mono());
    content.textProperties().setNumberOfLines(1);
    content
        .textProperties()
        .setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
    let (words, name, colour) = change_look(file.change);
    let line = match (file.added, file.removed) {
        (Some(added), Some(removed)) => format!("{words} · +{added} −{removed}"),
        _ => words.to_owned(),
    };
    content.setSecondaryText(Some(&ns(&line)));
    content
        .secondaryTextProperties()
        .setColor(&UIColor::secondaryLabelColor());
    symbol(&content, name, &colour);
    cell(table, &content, true, mtm)
}

pub(super) fn action_row(
    table: &UITableView,
    act: OrderAction,
    busy: bool,
    mtm: MainThreadMarker,
) -> Retained<UITableViewCell> {
    let content = UIListContentConfiguration::cellConfiguration(mtm);
    content.setText(Some(&ns(action_title(act))));
    let colour = match (busy, act) {
        (true, _) => UIColor::tertiaryLabelColor(),
        (false, OrderAction::Abort) => UIColor::systemRedColor(),
        (false, _) => UIColor::tintColor(),
    };
    content.textProperties().setColor(&colour);
    cell(table, &content, false, mtm)
}

/// The prominent button of `act`, alone in its section on the grouped background.
pub(super) fn primary(owner: &OrderController, act: OrderAction, enabled: bool) -> Retained<UITableViewCell> {
    let mtm = owner.mtm();
    let config = UIButtonConfiguration::filledButtonConfiguration(mtm);
    config.setTitle(Some(&ns(action_title(act))));
    config.setButtonSize(UIButtonConfigurationSize::Large);
    config.setCornerStyle(UIButtonConfigurationCornerStyle::Capsule);
    let tap = action(owner, move |owner: &OrderController| owner.perform(act));
    let button = UIButton::buttonWithConfiguration_primaryAction(&config, Some(&tap));
    button.setEnabled(enabled);
    let cell = holding(&button, mtm);
    cell.setBackgroundConfiguration(Some(&UIBackgroundConfiguration::clearConfiguration(mtm)));
    cell
}

/// How a small button looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Small {
    /// Filled, for what the user most likely does.
    Primary,
    /// Gray with a red title, for a refusal.
    Refusal,
}

fn small(mtm: MainThreadMarker, title: &str, look: Small) -> Retained<UIButtonConfiguration> {
    let config = match look {
        Small::Primary => UIButtonConfiguration::filledButtonConfiguration(mtm),
        Small::Refusal => {
            let config = UIButtonConfiguration::grayButtonConfiguration(mtm);
            config.setBaseForegroundColor(Some(&UIColor::systemRedColor()));
            config
        }
    };
    config.setTitle(Some(&ns(title)));
    config.setButtonSize(UIButtonConfigurationSize::Medium);
    config.setCornerStyle(UIButtonConfigurationCornerStyle::Capsule);
    config
}

/// A request: a question with a field for the answer, or a permission with buttons to allow or refuse it.
pub(super) fn request(
    owner: &OrderController,
    request: &OrderRequest,
    draft: &str,
    busy: bool,
) -> Retained<UITableViewCell> {
    let mtm = owner.mtm();
    let (name, kind) = if request.permission {
        ("hand.raised.fill", t("Freigabe"))
    } else {
        ("questionmark.bubble.fill", t("Frage"))
    };
    let kind_label = label(mtm, kind, &Text::Footnote.font(), &UIColor::secondaryLabelColor(), 1);
    kind_label.setContentHuggingPriority_forAxis(1.0, UILayoutConstraintAxis::Horizontal);
    let head = stack(
        mtm,
        &[
            &image_view(mtm, name, &UIColor::systemOrangeColor(), Text::Footnote),
            &kind_label,
        ],
        UILayoutConstraintAxis::Horizontal,
        6.0,
        UIStackViewAlignment::Center,
    );
    if !request.permission {
        head.addArrangedSubview(&decline(owner, &request.id, busy));
    }
    let text = label(
        mtm,
        &request.text,
        &Text::Body.with(UIFontDescriptorSymbolicTraits::TraitBold),
        &UIColor::labelColor(),
        0,
    );
    let controls = if request.permission {
        permission(owner, &request.id, busy)
    } else {
        question(owner, &request.id, draft, busy)
    };
    let column = stack(
        mtm,
        &[&head, &text, &controls],
        UILayoutConstraintAxis::Vertical,
        8.0,
        UIStackViewAlignment::Fill,
    );
    column.setCustomSpacing_afterView(12.0, &text);
    holding(&column, mtm)
}

/// The close button that declines question `id`, which the agent hears as declined and goes on.
fn decline(owner: &OrderController, id: &str, busy: bool) -> Retained<UIButton> {
    let mtm = owner.mtm();
    let id = id.to_owned();
    let close = UIButton::buttonWithType(UIButtonType::Close, mtm);
    let tap = action(owner, move |owner: &OrderController| owner.answer(&id, DECLINED_ANSWER));
    close.addAction_forControlEvents(&tap, UIControlEvents::PrimaryActionTriggered);
    close.setAccessibilityLabel(Some(&ns(t("Abbrechen"))), mtm);
    close.setEnabled(!busy);
    crate::view_kit::hug(&close);
    close
}

fn permission(owner: &OrderController, id: &str, busy: bool) -> Retained<UIStackView> {
    let mtm = owner.mtm();
    let buttons: Vec<Retained<UIButton>> = [(t("Erlauben"), true), (t("Ablehnen"), false)]
        .into_iter()
        .map(|(title, allow)| {
            let id = id.to_owned();
            let tap = action(owner, move |owner: &OrderController| owner.decide(&id, allow));
            let look = if allow { Small::Primary } else { Small::Refusal };
            let button = UIButton::buttonWithConfiguration_primaryAction(&small(mtm, title, look), Some(&tap));
            button.setEnabled(!busy);
            button
        })
        .collect();
    let row = stack(
        mtm,
        &[&buttons[0], &buttons[1]],
        UILayoutConstraintAxis::Horizontal,
        8.0,
        UIStackViewAlignment::Fill,
    );
    row.setDistribution(UIStackViewDistribution::FillEqually);
    row
}

fn question(owner: &OrderController, id: &str, draft: &str, busy: bool) -> Retained<UIStackView> {
    let mtm = owner.mtm();
    let field = UITextField::new(mtm);
    field.setBorderStyle(UITextBorderStyle::RoundedRect);
    field.setPlaceholder(Some(&ns(t("Antwort"))));
    field.setText(Some(&ns(draft)));
    field.setFont(Some(&Text::Body.font()));
    field.setAdjustsFontForContentSizeCategory(true);
    field.setEnabled(!busy);
    let weak = Weak::from(&*field);
    let request = id.to_owned();
    let typed = action(owner, move |owner: &OrderController| {
        if let Some(field) = weak.load() {
            owner.draft(&request, field.text().map(|t| t.to_string()).unwrap_or_default());
        }
    });
    field.addAction_forControlEvents(&typed, UIControlEvents::EditingChanged);
    let weak = Weak::from(&*field);
    let request = id.to_owned();
    let send = action(owner, move |owner: &OrderController| {
        if let Some(field) = weak.load() {
            let text = field.text().map(|t| t.to_string()).unwrap_or_default();
            field.resignFirstResponder();
            owner.answer(&request, &text);
        }
    });
    let button =
        UIButton::buttonWithConfiguration_primaryAction(&small(mtm, t("Antworten"), Small::Primary), Some(&send));
    button.setEnabled(!busy);
    crate::view_kit::hug(&button);
    stack(
        mtm,
        &[&field, &button],
        UILayoutConstraintAxis::Horizontal,
        8.0,
        UIStackViewAlignment::Center,
    )
}
