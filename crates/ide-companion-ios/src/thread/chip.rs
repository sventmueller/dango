//! The chip in the open bar that names the thread's model and effort, the effort in the secondary colour, and opens a
//! menu to choose either.

use std::ptr::NonNull;

use block2::RcBlock;
use ide_companion::Action;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSArray, NSAttributedString, NSDictionary, NSMutableAttributedString, NSString};
use objc2_ui_kit::{
    NSDirectionalEdgeInsets, NSLineBreakMode, NSObjectUIAccessibility, UIAction, UIButton, UIButtonConfiguration,
    UIButtonConfigurationCornerStyle, UIColor, UIFont, UIMenu, UIMenuElement, UIMenuElementState, UIMenuOptions,
};
use splat_i18n::t;

use crate::appearance::{guarded, ns};
use crate::feed::{Chip, Feed};
use crate::view_kit::Text;

/// What the user chose: a model's id, an effort's id or a permission mode's id.
#[derive(Clone)]
pub(super) enum Choice {
    Model(String),
    Effort(String),
    Mode(String),
}

impl Choice {
    /// Notes the choice in `feed` at `now`, which shows it at once, and gives the command that has thread `session`
    /// run with it.
    pub(super) fn note(self, session: String, feed: &mut Feed, now: f64) -> Action {
        match self {
            Choice::Model(id) => {
                feed.configure(Some(&id), None, now);
                Action::Configure {
                    session,
                    model: Some(id),
                    effort: None,
                }
            }
            Choice::Effort(id) => {
                feed.configure(None, Some(&id), now);
                Action::Configure {
                    session,
                    model: None,
                    effort: Some(id),
                }
            }
            Choice::Mode(mode) => {
                feed.set_mode(&mode, now);
                Action::SetMode { session, mode }
            }
        }
    }
}

/// The chip, hidden until it has something to show.
pub(super) fn chip(mtm: MainThreadMarker) -> Retained<UIButton> {
    let button =
        UIButton::buttonWithConfiguration_primaryAction(&UIButtonConfiguration::plainButtonConfiguration(mtm), None);
    button.setShowsMenuAsPrimaryAction(true);
    button.setHidden(true);
    button
}

/// Has `button` show `chip` and offer its models and efforts, calling `choose` with the one picked; a thread that
/// offers none still names its model, on a chip without a menu (E407).
pub(super) fn show(button: &UIButton, chip: &Chip, choose: impl Fn(Choice) + Clone + 'static) {
    let mtm = button.mtm();
    let config = UIButtonConfiguration::grayButtonConfiguration(mtm);
    config.setCornerStyle(UIButtonConfigurationCornerStyle::Capsule);
    config.setAttributedTitle(Some(&title(chip)));
    config.setContentInsets(NSDirectionalEdgeInsets {
        top: 0.0,
        leading: 14.0,
        bottom: 0.0,
        trailing: 14.0,
    });
    config.setTitleLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    button.setConfiguration(Some(&config));
    let spoken = [&chip.model, &chip.effort]
        .into_iter()
        .flatten()
        .map(|s| s.label.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let spoken = if spoken.is_empty() {
        t("Standardmodell")
    } else {
        &spoken
    };
    button.setAccessibilityLabel(Some(&ns(spoken)), mtm);
    button.setUserInteractionEnabled(chip.offers());
    if !chip.offers() {
        button.setMenu(None);
        return;
    }
    let section = |heading: &str, items: Vec<Retained<UIMenuElement>>| {
        UIMenu::menuWithTitle_image_identifier_options_children(
            &ns(heading),
            None,
            None,
            UIMenuOptions::DisplayInline,
            &NSArray::from_retained_slice(&items),
            mtm,
        )
        .into_super()
    };
    let models = chip
        .models
        .iter()
        .map(|s| {
            item(
                mtm,
                &s.label,
                chip.model.as_ref() == Some(s),
                Choice::Model(s.id.clone()),
                &choose,
            )
        })
        .collect();
    let efforts = chip
        .efforts
        .iter()
        .map(|s| {
            item(
                mtm,
                &s.label,
                chip.effort.as_ref() == Some(s),
                Choice::Effort(s.id.clone()),
                &choose,
            )
        })
        .collect();
    let mut sections = Vec::new();
    if !chip.models.is_empty() {
        sections.push(section(t("Modell"), models));
    }
    if !chip.efforts.is_empty() {
        sections.push(section(t("Denktiefe"), efforts));
    }
    button.setMenu(Some(&UIMenu::menuWithTitle_children(
        &ns(""),
        &NSArray::from_retained_slice(&sections),
        mtm,
    )));
}

fn item(
    mtm: MainThreadMarker,
    label: &str,
    current: bool,
    choice: Choice,
    choose: &(impl Fn(Choice) + Clone + 'static),
) -> Retained<UIMenuElement> {
    let choose = choose.clone();
    let block = RcBlock::new(move |_: NonNull<UIAction>| guarded((), || choose(choice.clone())));
    // SAFETY: the action copies the block, which holds what it calls weakly.
    let action = unsafe {
        UIAction::actionWithTitle_image_identifier_handler(&ns(label), None, None, RcBlock::as_ptr(&block), mtm)
    };
    if current {
        action.setState(UIMenuElementState::On);
    }
    action.into_super()
}

/// The model in the label's colour and the effort after it in the secondary one; the default model's name where the
/// thread names neither.
fn title(chip: &Chip) -> Retained<NSAttributedString> {
    let font = Text::Subheadline.font();
    let run = NSMutableAttributedString::new();
    let model = chip.model.as_ref().map(|s| s.label.as_str()).filter(|l| !l.is_empty());
    let effort = chip.effort.as_ref().map(|s| s.label.as_str()).filter(|l| !l.is_empty());
    let model = model.or(effort.is_none().then(|| t("Standardmodell")));
    if let Some(model) = model {
        run.appendAttributedString(&piece(model, &font, &UIColor::labelColor()));
    }
    if let Some(effort) = effort {
        let text = if model.is_some() {
            format!(" {effort}")
        } else {
            effort.to_owned()
        };
        run.appendAttributedString(&piece(&text, &font, &UIColor::secondaryLabelColor()));
    }
    run.into_super()
}

pub(super) fn piece(text: &str, font: &UIFont, colour: &UIColor) -> Retained<NSAttributedString> {
    // SAFETY: the attribute names are immutable strings UIKit exports.
    let (f, c) = unsafe {
        (
            objc2_ui_kit::NSFontAttributeName,
            objc2_ui_kit::NSForegroundColorAttributeName,
        )
    };
    let keys: [&NSString; 2] = [f, c];
    let values: [&AnyObject; 2] = [font.as_ref(), colour.as_ref()];
    let attributes = NSDictionary::from_slices(&keys, &values);
    // SAFETY: each attribute holds the type UIKit expects for its name: a font and a colour.
    unsafe { NSAttributedString::initWithString_attributes(NSAttributedString::alloc(), &ns(text), Some(&attributes)) }
}
