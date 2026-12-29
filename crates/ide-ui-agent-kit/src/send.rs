//! The round button beside a message field: it sends, and stops the agent while there is nothing to send.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSBezelStyle, NSButton, NSControlBorderShape, NSImageSymbolConfiguration, NSTintProminence};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::t;

use ide_ui_common::util::{ns, set_label, symbol};
use ide_ui_common::{constant, paint};

use crate::{style, ui};

/// The side of the button at the default text size.
const SIDE: f64 = 26.0;

/// Whether AppKit draws `button` as Liquid Glass, which it can from macOS 26 on.
fn has_glass(button: &NSButton) -> bool {
    button.respondsToSelector(sel!(setTintProminence:))
}

/// The symbols for sending and stopping: bare on a glass button, which draws its own circle, else filled circles.
fn symbols(glass: bool) -> (&'static str, &'static str) {
    if glass {
        ("arrow.up", "stop.fill")
    } else {
        ("arrow.up.circle.fill", "stop.circle.fill")
    }
}

/// The button, which sends `action` to `target`: glass tinted in the accent colour, or a filled circle symbol before
/// macOS 26.
pub fn button(mtm: MainThreadMarker, target: &AnyObject, action: Sel) -> Retained<NSButton> {
    let send = ui::symbol_button(mtm, "arrow.up", t("Senden"), 12.0, target, action, 0);
    let glass = has_glass(&send);
    send.setImage(symbol(symbols(glass).0, t("Senden")).as_deref());
    if glass {
        send.setBordered(true);
        send.setBezelStyle(NSBezelStyle::Glass);
        send.setBorderShape(NSControlBorderShape::Circle);
        send.setTintProminence(NSTintProminence::Primary);
        send.setContentTintColor(None);
    } else {
        send.setContentTintColor(Some(&paint::accent()));
    }
    ui::fixed_width(&send, SIDE);
    ui::fixed_height(&send, SIDE);
    fit(&send);
    send
}

/// Gives `send` the size that goes with the text size.
pub fn fit(send: &NSButton) {
    let (points, weight) = if has_glass(send) {
        (12.0, constant!(objc2_app_kit::NSFontWeightBold))
    } else {
        (22.0, constant!(objc2_app_kit::NSFontWeightRegular))
    };
    send.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(
        style::chat(points),
        weight,
    )));
    let side = Some(style::chat(SIDE));
    ui::resize(send, side, side);
}

/// Shows `send` as the stop button where it `stops`, dimmed while it is not `active`.
pub fn show(send: &NSButton, stops: bool, active: bool) {
    let glass = has_glass(send);
    let (go, stop) = symbols(glass);
    let (name, label) = if stops { (stop, t("Stoppen")) } else { (go, t("Senden")) };
    send.setImage(symbol(name, label).as_deref());
    send.setToolTip(Some(&ns(label)));
    set_label(send, Some(label));
    if !glass {
        let tint = if active { paint::accent() } else { paint::text_faint() };
        send.setContentTintColor(Some(&tint));
    }
    send.setEnabled(active);
}
