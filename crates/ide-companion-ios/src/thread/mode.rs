//! The chip in the open bar that names the permission mode a thread runs in, with the mode's symbol, and opens a menu
//! of the modes it offers in their sections (E402). It stays grey whatever the mode, Bypass too (E27).

use std::ptr::NonNull;

use block2::RcBlock;
use ide_companion::ModeChoice;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSArray, NSCopying, NSMutableAttributedString};
use objc2_ui_kit::{
    NSDirectionalEdgeInsets, NSLineBreakMode, NSObjectUIAccessibility, UIAction, UIButton, UIButtonConfiguration,
    UIButtonConfigurationCornerStyle, UIColor, UIImage, UIImageSymbolConfiguration, UIImageSymbolScale, UIMenu,
    UIMenuElement, UIMenuElementAttributes, UIMenuElementState, UIMenuOptions,
};
use splat_i18n::t;

use super::chip::{Choice, piece};
use crate::appearance::{guarded, ns};
use crate::view_kit::Text;

/// The symbol of the Mac's mode pill, for modes that bring none.
const FALLBACK: &str = "slider.horizontal.3";

/// Has `button` show the checked ones of `modes` and offer all of them, calling `choose` with the one picked.
pub(super) fn show(button: &UIButton, modes: &[ModeChoice], choose: impl Fn(Choice) + Clone + 'static) {
    let mtm = button.mtm();
    let checked: Vec<&ModeChoice> = modes.iter().filter(|m| m.checked).collect();
    let config = UIButtonConfiguration::grayButtonConfiguration(mtm);
    config.setCornerStyle(UIButtonConfigurationCornerStyle::Capsule);
    config.setImage(image(checked.first().copied()).as_deref());
    config.setPreferredSymbolConfigurationForImage(Some(
        &UIImageSymbolConfiguration::configurationWithTextStyle_scale(
            Text::Subheadline.style(),
            UIImageSymbolScale::Small,
        ),
    ));
    config.setImagePadding(5.0);
    config.setBaseForegroundColor(Some(&UIColor::labelColor()));
    config.setAttributedTitle(Some(&title(&checked)));
    config.setContentInsets(NSDirectionalEdgeInsets {
        top: 0.0,
        leading: 12.0,
        bottom: 0.0,
        trailing: 14.0,
    });
    config.setTitleLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    button.setConfiguration(Some(&config));
    button.setAccessibilityLabel(Some(&ns(t("Freigabemodus"))), mtm);
    let spoken = checked.iter().map(|m| m.label.as_str()).collect::<Vec<_>>().join(", ");
    button.setAccessibilityValue(Some(&ns(&spoken)), mtm);
    let mut sections: Vec<u8> = modes.iter().map(|m| m.section).collect();
    sections.sort_unstable();
    sections.dedup();
    let groups: Vec<Retained<UIMenuElement>> = sections
        .into_iter()
        .map(|section| {
            let items: Vec<Retained<UIMenuElement>> = modes
                .iter()
                .filter(|m| m.section == section)
                .map(|m| item(mtm, m, &choose))
                .collect();
            UIMenu::menuWithTitle_image_identifier_options_children(
                &ns(""),
                None,
                None,
                UIMenuOptions::DisplayInline,
                &NSArray::from_retained_slice(&items),
                mtm,
            )
            .into_super()
        })
        .collect();
    button.setMenu(Some(&UIMenu::menuWithTitle_children(
        &ns(t("Freigabemodus")),
        &NSArray::from_retained_slice(&groups),
        mtm,
    )));
}

/// `full`, the chip with the mode's name, as only its symbol, for a bar too narrow for both chips whole; the bar makes
/// it round.
pub(super) fn symbol_only(full: &UIButtonConfiguration) -> Retained<UIButtonConfiguration> {
    let config = full.copy();
    config.setAttributedTitle(None);
    config.setImagePadding(0.0);
    config.setPreferredSymbolConfigurationForImage(Some(
        &UIImageSymbolConfiguration::configurationWithTextStyle_scale(
            Text::Subheadline.style(),
            UIImageSymbolScale::Medium,
        ),
    ));
    config.setContentInsets(NSDirectionalEdgeInsets {
        top: 0.0,
        leading: 0.0,
        bottom: 0.0,
        trailing: 0.0,
    });
    config
}

fn image(mode: Option<&ModeChoice>) -> Option<Retained<UIImage>> {
    let named = mode.and_then(|m| m.symbol.as_deref()).unwrap_or(FALLBACK);
    UIImage::systemImageNamed(&ns(named)).or_else(|| UIImage::systemImageNamed(&ns(FALLBACK)))
}

fn item(
    mtm: MainThreadMarker,
    mode: &ModeChoice,
    choose: &(impl Fn(Choice) + Clone + 'static),
) -> Retained<UIMenuElement> {
    let choose = choose.clone();
    let id = mode.id.clone();
    let block = RcBlock::new(move |_: NonNull<UIAction>| guarded((), || choose(Choice::Mode(id.clone()))));
    // SAFETY: the action copies the block, which holds what it calls weakly.
    let action = unsafe {
        UIAction::actionWithTitle_image_identifier_handler(
            &ns(&mode.label),
            image(Some(mode)).as_deref(),
            None,
            RcBlock::as_ptr(&block),
            mtm,
        )
    };
    if mode.checked {
        action.setState(UIMenuElementState::On);
    }
    if !mode.enabled {
        action.setAttributes(UIMenuElementAttributes::Disabled);
    }
    action.into_super()
}

/// The first checked mode in the label's colour, the own agent's approval after its profile in the secondary one.
fn title(checked: &[&ModeChoice]) -> Retained<objc2_foundation::NSAttributedString> {
    let font = Text::Subheadline.font();
    let run = NSMutableAttributedString::new();
    for (at, mode) in checked.iter().enumerate() {
        let (text, colour) = if at == 0 {
            (mode.label.clone(), UIColor::labelColor())
        } else {
            (format!(" {}", mode.label), UIColor::secondaryLabelColor())
        };
        run.appendAttributedString(&piece(&text, &font, &colour));
    }
    run.into_super()
}
