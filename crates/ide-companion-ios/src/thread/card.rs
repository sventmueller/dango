//! The card of a request that waits for the user, pinned above the input: what is asked, a button per answer and,
//! where the agent can decline it without stopping its turn, one that declines it (E284); a question the Mac describes
//! in full gets its panel instead.

use std::ptr::NonNull;

use block2::RcBlock;
use ide_companion::{CANCEL_CHOICE, Choice, Request, RequestKind};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_ui_kit::{
    NSDirectionalEdgeInsets, NSLineBreakMode, NSObjectUIAccessibility, UIAction, UIButton, UIButtonConfiguration,
    UIButtonConfigurationCornerStyle, UIButtonConfigurationSize, UIButtonType, UIColor, UIFontDescriptorSymbolicTraits,
    UILayoutConstraintAxis, UIStackViewAlignment, UIStackViewDistribution, UIView,
};

use crate::appearance::ns;
use crate::thread_model::requests::{self, Layout};
use crate::view_kit::{Text, hug, label, round, stack, symbol};

/// The card of `request`; a tap on a button calls `choose` with its choice's id or [`CANCEL_CHOICE`],
/// `answered` names the choice already sent, which disables the buttons.
pub(super) fn card(
    mtm: MainThreadMarker,
    request: &Request,
    answered: Option<&str>,
    choose: impl Fn(&str) + Clone + 'static,
) -> Retained<UIView> {
    let (name, kind) = requests::head(request.kind);
    let kind_label = label(mtm, kind, &Text::Footnote.font(), &UIColor::secondaryLabelColor(), 1);
    kind_label.setContentHuggingPriority_forAxis(1.0, UILayoutConstraintAxis::Horizontal);
    let head = stack(
        mtm,
        &[
            &symbol(mtm, name, &UIColor::systemOrangeColor(), Text::Footnote),
            &kind_label,
        ],
        UILayoutConstraintAxis::Horizontal,
        6.0,
        UIStackViewAlignment::Center,
    );
    if request.declinable {
        head.addArrangedSubview(&close(mtm, request, answered, choose.clone()));
    }
    // Nobody can allow what they do not see, so a permission shows whole.
    let shows_whole = request.kind == RequestKind::Permission;
    let title = label(
        mtm,
        &request.title,
        &Text::Subheadline.with(UIFontDescriptorSymbolicTraits::TraitBold),
        &UIColor::labelColor(),
        if shows_whole { 0 } else { 2 },
    );
    let column = stack(
        mtm,
        &[&head, &title],
        UILayoutConstraintAxis::Vertical,
        4.0,
        UIStackViewAlignment::Fill,
    );
    let mut last: Retained<UIView> = title.clone().into_super();
    let detail = request.detail.trim();
    if !detail.is_empty() {
        let font = match request.kind {
            RequestKind::Permission => Text::Footnote.mono(),
            RequestKind::Question | RequestKind::Plan => Text::Subheadline.font(),
        };
        let lines = if shows_whole { 0 } else { 4 };
        let words = label(mtm, detail, &font, &UIColor::secondaryLabelColor(), lines);
        if lines > 0 {
            words.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        }
        column.addArrangedSubview(&words);
        last = words.into_super();
    }
    column.setCustomSpacing_afterView(10.0, &last);
    column.addArrangedSubview(&buttons(mtm, request, answered, choose));
    column.setLayoutMarginsRelativeArrangement(true);
    column.setDirectionalLayoutMargins(NSDirectionalEdgeInsets {
        top: 12.0,
        leading: 14.0,
        bottom: 12.0,
        trailing: 14.0,
    });
    column.setBackgroundColor(Some(&UIColor::secondarySystemBackgroundColor()));
    round(&column, 18.0);
    column.into_super()
}

/// The answers as [`requests::layout`] lays them; the first that allows is the filled one and those that refuse are red.
fn buttons(
    mtm: MainThreadMarker,
    request: &Request,
    answered: Option<&str>,
    choose: impl Fn(&str) + Clone + 'static,
) -> Retained<UIView> {
    let primary = requests::primary(&request.choices);
    let mut buttons: Vec<Retained<UIView>> = request
        .choices
        .iter()
        .enumerate()
        .map(|(n, choice)| button(mtm, choice, primary == Some(n), answered, choose.clone()))
        .collect();
    let column = stack(
        mtm,
        &[],
        UILayoutConstraintAxis::Vertical,
        8.0,
        UIStackViewAlignment::Fill,
    );
    match requests::layout(&request.choices) {
        Layout::Row => column.addArrangedSubview(&row(mtm, &buttons)),
        Layout::Over(top) => {
            column.addArrangedSubview(&buttons.remove(top));
            column.addArrangedSubview(&row(mtm, &buttons));
        }
        Layout::Column => {
            for button in &buttons {
                column.addArrangedSubview(button);
            }
        }
    }
    column.into_super()
}

fn row(mtm: MainThreadMarker, buttons: &[Retained<UIView>]) -> Retained<UIView> {
    let row = stack(
        mtm,
        &[],
        UILayoutConstraintAxis::Horizontal,
        8.0,
        UIStackViewAlignment::Fill,
    );
    row.setDistribution(UIStackViewDistribution::FillEqually);
    for button in buttons {
        row.addArrangedSubview(button);
    }
    row.into_super()
}

fn button(
    mtm: MainThreadMarker,
    choice: &Choice,
    primary: bool,
    answered: Option<&str>,
    choose: impl Fn(&str) + 'static,
) -> Retained<UIView> {
    let config = if primary {
        UIButtonConfiguration::filledButtonConfiguration(mtm)
    } else {
        UIButtonConfiguration::grayButtonConfiguration(mtm)
    };
    if !choice.allows {
        config.setBaseForegroundColor(Some(&UIColor::systemRedColor()));
    }
    config.setTitle(Some(&ns(&choice.label)));
    config.setButtonSize(UIButtonConfigurationSize::Small);
    config.setCornerStyle(UIButtonConfigurationCornerStyle::Capsule);
    config.setShowsActivityIndicator(answered == Some(choice.id.as_str()));
    let id = choice.id.clone();
    let block = RcBlock::new(move |_: NonNull<UIAction>| choose(&id));
    // SAFETY: the action copies the block, which only calls back into the app.
    let action = unsafe { UIAction::actionWithHandler(RcBlock::as_ptr(&block), mtm) };
    let button = UIButton::buttonWithConfiguration_primaryAction(&config, Some(&action));
    button.setEnabled(answered.is_none());
    button.into_super().into_super()
}

/// The round close button at the card's top trailing corner, which declines the request and never stops the turn.
fn close(
    mtm: MainThreadMarker,
    request: &Request,
    answered: Option<&str>,
    choose: impl Fn(&str) + 'static,
) -> Retained<UIView> {
    let block = RcBlock::new(move |_: NonNull<UIAction>| choose(CANCEL_CHOICE));
    // SAFETY: the action copies the block, which only calls back into the app.
    let action = unsafe { UIAction::actionWithHandler(RcBlock::as_ptr(&block), mtm) };
    let button = UIButton::buttonWithType(UIButtonType::Close, mtm);
    button.addAction_forControlEvents(&action, objc2_ui_kit::UIControlEvents::PrimaryActionTriggered);
    button.setAccessibilityLabel(Some(&ns(requests::decline(request.kind))), mtm);
    button.setEnabled(answered.is_none());
    hug(&button);
    button.into_super().into_super()
}
