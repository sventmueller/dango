//! The place of a panel or page without content: a symbol, a title, a line of explanation and maybe a button, centred
//! as macOS shows it.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2_app_kit::{
    NSBezelStyle, NSButton, NSColor, NSControlSize, NSFont, NSImageSymbolConfiguration, NSImageView, NSLayoutAttribute,
    NSStackView, NSTextAlignment, NSTextField, NSUserInterfaceLayoutOrientation,
};

use crate::style;
use crate::ui_size::{self, Aspect};
use crate::util::{borderless_button, is_own_symbol, label, ns, set_action, symbol, symbol_at};

/// The button of a place without content and where it sends its action.
pub enum EmptyButton<'a> {
    /// Text in the accent colour without a bezel, sending `action` to `target`, or along the responder chain without.
    Link {
        /// The button's title.
        title: &'a str,
        /// The object that answers the action.
        target: Option<&'a AnyObject>,
        /// The action the button sends.
        action: Sel,
    },
    /// A push button at the regular control size, sending `action` to `target`.
    Push {
        /// The button's title.
        title: &'a str,
        /// The object that answers the action.
        target: &'a AnyObject,
        /// The action the button sends.
        action: Sel,
    },
}

/// What a place without content shows.
pub struct EmptyState<'a> {
    /// The SF Symbol, or one the app draws itself, above the title.
    pub symbol: &'a str,
    /// The title, which also describes the symbol for VoiceOver.
    pub title: &'a str,
    /// The line of explanation below the title.
    pub detail: &'a str,
    /// The width at which the explanation wraps, usually [`style::EXPLANATION_WIDTH`].
    pub width: f64,
    /// The title in the semibold weight instead of the bold one.
    pub semibold: bool,
    /// The button below the explanation.
    pub button: Option<EmptyButton<'a>>,
}

/// A stack of `state`'s symbol, title, explanation and button, centred.
pub fn empty_state(mtm: MainThreadMarker, state: EmptyState<'_>) -> Retained<NSStackView> {
    let stack = NSStackView::new(mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setAlignment(NSLayoutAttribute::CenterX);
    ui_size::follow_spacing(&stack, style::space::M);
    if let Some(view) = symbol_view(mtm, state.symbol, state.title) {
        stack.addArrangedSubview(&view);
    }
    let heading = label(mtm, state.title);
    let font = if state.semibold {
        style::bold(style::HEADING)
    } else {
        NSFont::boldSystemFontOfSize(style::HEADING)
    };
    ui_size::set_font(&heading, &font);
    heading.setAlignment(NSTextAlignment::Center);
    stack.addArrangedSubview(&heading);
    let explanation = NSTextField::wrappingLabelWithString(&ns(state.detail), mtm);
    ui_size::set_system_font(&explanation, style::BODY);
    explanation.setTextColor(Some(&NSColor::secondaryLabelColor()));
    explanation.setAlignment(NSTextAlignment::Center);
    explanation.setPreferredMaxLayoutWidth(state.width);
    stack.addArrangedSubview(&explanation);
    if let Some(button) = state.button {
        stack.addArrangedSubview(&empty_button(mtm, button));
    }
    stack
}

/// The symbol `name` at the empty state's size in the light weight, following the interface size.
fn symbol_view(mtm: MainThreadMarker, name: &str, description: &str) -> Option<Retained<NSImageView>> {
    let own = is_own_symbol(name);
    let image = if own {
        symbol_at(name, description, style::EMPTY_SYMBOL)
    } else {
        symbol(name, description)
    }?;
    let view = NSImageView::imageViewWithImage(&image, mtm);
    let (name, description) = (name.to_owned(), description.to_owned());
    ui_size::keep(&*view, Aspect::Symbol, move |view| {
        let points = ui_size::scaled(style::EMPTY_SYMBOL);
        if own {
            view.setImage(symbol_at(&name, &description, points).as_deref());
        }
        view.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(
            points,
            crate::constant!(objc2_app_kit::NSFontWeightLight),
        )));
    });
    view.setContentTintColor(Some(&NSColor::tertiaryLabelColor()));
    Some(view)
}

fn empty_button(mtm: MainThreadMarker, button: EmptyButton<'_>) -> Retained<NSButton> {
    match button {
        EmptyButton::Link { title, target, action } => {
            let button = borderless_button(mtm, title, target, action);
            ui_size::set_system_font(&button, style::BODY);
            button.setContentTintColor(Some(&NSColor::controlAccentColor()));
            button
        }
        EmptyButton::Push { title, target, action } => {
            // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
            let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, mtm) };
            set_action(&button, target, action);
            button.setBezelStyle(NSBezelStyle::Push);
            ui_size::follow_control_size(&button, NSControlSize::Regular);
            ui_size::set_system_font(&button, NSFont::systemFontSize());
            button
        }
    }
}
