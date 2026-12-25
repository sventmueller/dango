//! The composer: a floating card at the bottom with the compose field, the `/` menu, the model, mode and sandbox
//! pills and the send button that stops a running turn.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSBezelStyle, NSBox, NSButton, NSCellImagePosition, NSColor, NSControlBorderShape, NSEvent, NSTintProminence,
    NSView,
};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::{t, tf};

use super::field::{ComposeField, Shape};
use super::style;
use super::ui;
use ide_ui_common::constant;
use ide_ui_common::paint;
use ide_ui_common::util::{ns, symbol};

/// The text view's height on one line, and at most before it scrolls.
pub(crate) const GROWS: Shape = Shape::Grows { min: 20.0, max: 180.0 };

/// The side of the send button at the default text size.
const SEND: f64 = 26.0;

/// What the pills below the text show of the session's settings and whether they take clicks.
pub(crate) struct Pills {
    pub(crate) model: ModelPill,
    pub(crate) mode: ModePill,
    pub(crate) sandbox: SandboxPill,
}

pub(crate) struct ModelPill {
    pub(crate) title: String,
    pub(crate) enabled: bool,
}

pub(crate) struct ModePill {
    pub(crate) title: String,
    pub(crate) symbol: &'static str,
    /// Whether the symbol stands before the title instead of behind it.
    pub(crate) symbol_leads: bool,
    pub(crate) enabled: bool,
    pub(crate) tip: Option<String>,
}

pub(crate) struct SandboxPill {
    pub(crate) symbol: &'static str,
    pub(crate) tint: Retained<NSColor>,
    /// What the switch does now, for VoiceOver.
    pub(crate) says: String,
    pub(crate) enabled: bool,
    pub(crate) tip: String,
}

pub(crate) struct Composer {
    card: Retained<NSBox>,
    pub(crate) field: Rc<ComposeField>,
    attach: Retained<NSButton>,
    slash: Retained<NSButton>,
    model: Retained<NSButton>,
    mode: Retained<NSButton>,
    sandbox: Retained<NSButton>,
    send: Retained<NSButton>,
    /// Whether the send button shows a running turn and something to send, once it was set.
    send_look: std::cell::Cell<Option<(bool, bool)>>,
}

/// The composer's card around `column`, which VoiceOver reads as the input.
fn card(mtm: MainThreadMarker, column: &NSView) -> Retained<NSBox> {
    let card = ui::framed_kept(
        mtm,
        column,
        &paint::border(),
        Some(&paint::raised()),
        10.0,
        ui::insets(10.0, 12.0, 8.0, 10.0),
    );
    ui::group(&card, t("Eingabe"));
    card
}

/// A borderless button with a title and a chevron, as the pills of the composer read.
fn pill(mtm: MainThreadMarker, target: &AnyObject, action: objc2::runtime::Sel, label: &str) -> Retained<NSButton> {
    // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(""), None, None, mtm) };
    ide_ui_common::util::set_action(&button, target, action);
    button.setBordered(false);
    button.setFont(Some(&style::chat_small()));
    button.setContentTintColor(Some(&paint::text_muted()));
    button.setImage(symbol("chevron.up.chevron.down", label).as_deref());
    button.setImagePosition(NSCellImagePosition::ImageTrailing);
    ide_ui_common::util::set_label(&button, Some(label));
    ui::hug(&button);
    button
}

impl Composer {
    /// The composer around `field`, whose parts it lays out itself.
    pub(crate) fn new(mtm: MainThreadMarker, field: Rc<ComposeField>, target: &AnyObject) -> Composer {
        let parts = Footer::new(mtm, target);
        let spacer = ui::spacer(mtm);
        let footer = ui::row(
            mtm,
            8.0,
            &[
                &parts.attach,
                &parts.slash,
                &parts.model,
                &spacer,
                &parts.mode,
                &parts.sandbox,
                &parts.send,
            ],
        );
        let column = ui::column(mtm, 8.0, &[&field.chips, &field.editor, &footer]);
        for stack in [&footer, &column] {
            ui::keep_spacing(stack, 8.0);
        }
        let card = card(mtm, &column);
        if let Some(mic) = &field.mic {
            mic.button
                .centerXAnchor()
                .constraintEqualToAnchor(&parts.send.centerXAnchor())
                .setActive(true);
        }
        field.set_label(t("Nachricht an Claude"));
        Composer {
            card,
            field,
            attach: parts.attach,
            slash: parts.slash,
            model: parts.model,
            mode: parts.mode,
            sandbox: parts.sandbox,
            send: parts.send,
            send_look: std::cell::Cell::new(None),
        }
    }

    pub(crate) fn card(&self) -> &NSBox {
        &self.card
    }

    /// Whether `event` happened on the card.
    pub(crate) fn is_hit(&self, event: &NSEvent) -> bool {
        let inside = self.card.convertPoint_fromView(event.locationInWindow(), None);
        objc2_foundation::NSPointInRect(inside, self.card.bounds())
    }

    pub(crate) fn show_pills(&self, pills: &Pills) {
        let Pills { model, mode, sandbox } = pills;
        self.model.setTitle(&ns(&model.title));
        self.model.setEnabled(model.enabled);
        self.mode.setTitle(&ns(&mode.title));
        self.mode.setImage(symbol(mode.symbol, &mode.title).as_deref());
        self.mode.setImagePosition(if mode.symbol_leads {
            NSCellImagePosition::ImageLeading
        } else {
            NSCellImagePosition::ImageTrailing
        });
        self.mode.setEnabled(mode.enabled);
        self.mode.setToolTip(mode.tip.as_deref().map(ns).as_deref());
        self.sandbox.setEnabled(sandbox.enabled);
        self.sandbox.setImage(symbol(sandbox.symbol, &sandbox.says).as_deref());
        self.sandbox.setContentTintColor(Some(&sandbox.tint));
        self.sandbox.setToolTip(Some(&ns(&sandbox.tip)));
    }

    /// Takes the text size the user chose for the agent tabs.
    pub(crate) fn text_size_changed(&self) {
        self.field.text_size_changed();
        self.model.setFont(Some(&style::chat_small()));
        self.mode.setFont(Some(&style::chat_small()));
        for button in [&self.attach, &self.slash] {
            ui::resize_symbol(button, style::chat(13.0));
        }
        ui::resize_symbol(&self.sandbox, style::chat(12.0));
        size_send(&self.send);
    }

    /// Names the agent the message goes to, for VoiceOver.
    pub(crate) fn set_agent(&self, agent: &str) {
        self.field.set_label(&tf("Nachricht an {}", &[agent]));
    }

    pub(crate) fn set_placeholder(&self, text: &str) {
        self.field.set_placeholder(text);
    }

    pub(crate) fn text(&self) -> String {
        self.field.text()
    }

    pub(crate) fn clear(&self) {
        self.field.clear();
    }

    pub(crate) fn set_text(&self, text: &str) {
        self.field.set_text(text);
    }

    /// Moves the keyboard focus in `window` to the text, remembering where it was.
    pub(crate) fn take_focus(&self, window: &objc2_app_kit::NSWindow) {
        self.field.take_focus_in(window);
    }

    /// Gives the keyboard focus in `window` back to where it was before the composer took it.
    pub(crate) fn give_back_focus(&self, window: &objc2_app_kit::NSWindow) {
        self.field.give_back_focus(window);
    }

    /// The border of the card, in the system's accent colour while the composer has the keyboard focus.
    pub(crate) fn show_focus(&self, focused: bool) {
        let color = if focused { paint::accent() } else { paint::border() };
        self.card.setBorderColor(&color);
    }

    /// The send button as a stop button while a turn runs, dimmed when there is nothing to send.
    pub(crate) fn show_running(&self, running: bool, can_send: bool) {
        if self.send_look.replace(Some((running, can_send))) == Some((running, can_send)) {
            return;
        }
        let glass = has_glass(&self.send);
        let (send, stop) = send_symbols(glass);
        let (name, label) = if running && !can_send {
            (stop, t("Stoppen"))
        } else {
            (send, t("Senden"))
        };
        self.send.setImage(symbol(name, label).as_deref());
        self.send.setToolTip(Some(&ns(label)));
        ide_ui_common::util::set_label(&self.send, Some(label));
        let active = running || can_send;
        if !glass {
            let tint = if active { paint::accent() } else { paint::text_faint() };
            self.send.setContentTintColor(Some(&tint));
        }
        self.send.setEnabled(active);
    }

    pub(crate) fn has_focus(&self) -> bool {
        self.field.has_focus()
    }
}

/// The controls of the composer's footer.
struct Footer {
    attach: Retained<NSButton>,
    slash: Retained<NSButton>,
    model: Retained<NSButton>,
    mode: Retained<NSButton>,
    sandbox: Retained<NSButton>,
    send: Retained<NSButton>,
}

impl Footer {
    fn new(mtm: MainThreadMarker, target: &AnyObject) -> Footer {
        let attach = ui::symbol_button(
            mtm,
            "plus",
            t("Dateien oder Bilder anhängen"),
            style::chat(13.0),
            target,
            sel!(ideAgentAttach:),
            0,
        );
        let slash = ui::symbol_button(
            mtm,
            "slash.circle",
            t("Befehle"),
            style::chat(13.0),
            target,
            sel!(ideAgentSlash:),
            0,
        );
        let model = pill(mtm, target, sel!(ideAgentModelMenu:), t("Modell und Denktiefe"));
        let mode = pill(mtm, target, sel!(ideAgentModeMenu:), t("Freigabemodus"));
        let sandbox = ui::symbol_button(
            mtm,
            "shield",
            t("Sandbox"),
            style::chat(12.0),
            target,
            sel!(ideAgentSandbox:),
            0,
        );
        let send = send_button(mtm, target);
        Footer {
            attach,
            slash,
            model,
            mode,
            sandbox,
            send,
        }
    }
}

/// Whether AppKit draws `button` as Liquid Glass, which it can from macOS 26 on.
fn has_glass(button: &NSButton) -> bool {
    button.respondsToSelector(sel!(setTintProminence:))
}

/// The symbols of the send button for sending and stopping: bare on a glass button, which draws its own circle,
/// else filled circles.
fn send_symbols(glass: bool) -> (&'static str, &'static str) {
    if glass {
        ("arrow.up", "stop.fill")
    } else {
        ("arrow.up.circle.fill", "stop.circle.fill")
    }
}

/// The round send button: a glass button tinted in the accent colour, or a filled circle symbol before macOS 26.
fn send_button(mtm: MainThreadMarker, target: &AnyObject) -> Retained<NSButton> {
    let send = ui::symbol_button(mtm, "arrow.up", t("Senden"), 12.0, target, sel!(ideAgentSend:), 0);
    let glass = has_glass(&send);
    send.setImage(symbol(send_symbols(glass).0, t("Senden")).as_deref());
    if glass {
        send.setBordered(true);
        send.setBezelStyle(NSBezelStyle::Glass);
        send.setBorderShape(NSControlBorderShape::Circle);
        send.setTintProminence(NSTintProminence::Primary);
        send.setContentTintColor(None);
    } else {
        send.setContentTintColor(Some(&paint::accent()));
    }
    ui::fixed_width(&send, SEND);
    ui::fixed_height(&send, SEND);
    size_send(&send);
    send
}

/// Gives the send button the size that goes with the text size.
fn size_send(send: &NSButton) {
    let (points, weight) = if has_glass(send) {
        (12.0, constant!(objc2_app_kit::NSFontWeightBold))
    } else {
        (22.0, constant!(objc2_app_kit::NSFontWeightRegular))
    };
    send.setSymbolConfiguration(Some(
        &objc2_app_kit::NSImageSymbolConfiguration::configurationWithPointSize_weight(style::chat(points), weight),
    ));
    let side = Some(style::chat(SEND));
    ui::resize(send, side, side);
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
