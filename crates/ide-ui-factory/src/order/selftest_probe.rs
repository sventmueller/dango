//! The self-test's hooks of `order.rs`.

use super::*;

use crate::selftest::OrderSeen;

impl OrderTab {
    /// What the tab shows: the texts of its condition and body, its buttons and its commands.
    pub(crate) fn seen(&self) -> OrderSeen {
        self.read_if_stale();
        if !self.ivars().shown.get() {
            self.show_detail();
        }
        let ui = self.ui();
        let mut seen = OrderSeen {
            texts: Vec::new(),
            buttons: Vec::new(),
            bar: ui
                .bar
                .arrangedSubviews()
                .iter()
                .filter(|view| view.downcast_ref::<NSPopUpButton>().is_none())
                .filter_map(|view| view.downcast_ref::<NSButton>().map(|b| b.title().to_string()))
                .collect(),
            strip_spread: ui
                .body
                .arrangedSubviews()
                .iter()
                .find(|view| {
                    objc2_app_kit::NSAccessibility::accessibilityLabel(&**view)
                        .is_some_and(|label| label.to_string() == t("Stationen"))
                })
                .is_some_and(|strip| {
                    let horizontal = NSLayoutConstraintOrientation::Horizontal;
                    let column = ui.body.constraints();
                    let pull = strip
                        .constraintsAffectingLayoutForOrientation(horizontal)
                        .iter()
                        .filter(|constraint| column.containsObject(constraint) && constraint.priority() < 1000.0)
                        .map(|constraint| constraint.priority())
                        .fold(0.0, f32::max);
                    let hug = std::iter::once(strip.clone())
                        .chain(strip.subviews().iter())
                        .map(|view| {
                            view.downcast_ref::<NSStackView>()
                                .map_or(0.0, |stack| stack.huggingPriorityForOrientation(horizontal))
                        })
                        .fold(f32::MAX, f32::min);
                    strip.frame().size.width > strip.fittingSize().width + 1.0 || hug <= pull
                }),
        };
        for view in [&*ui.condition as &NSView, &ui.request.card, &ui.body] {
            collect(view, &mut seen);
        }
        for item in &ui.items {
            seen.buttons.push((item.title().to_string(), item.isEnabled()));
        }
        seen
    }

    /// Reads the order where a reload came while the tab was out of view, as coming into view does.
    pub(crate) fn read_if_stale(&self) {
        if self.ivars().stale.get() {
            self.read_order();
        }
    }

    /// Runs `command` as its button does.
    pub(crate) fn press(&self, command: Command) {
        self.read_if_stale();
        self.run(command);
    }

    /// Presses "Erlauben" or "Ablehnen" in the request card; whether the card shows them.
    pub(crate) fn decide_with(&self, allow: bool) -> bool {
        let request = &self.ui().request;
        if request.card.isHidden() || request.permission.isHidden() {
            return false;
        }
        self.decide(allow);
        true
    }

    /// Types `text` into the request card's answer and sends it, as "Antwort senden" does; whether the field shows.
    pub(crate) fn answer_with(&self, text: &str) -> bool {
        let request = &self.ui().request;
        if request.card.isHidden() || request.answer_line.isHidden() {
            return false;
        }
        request.answer.setStringValue(&ns(text));
        self.answer();
        true
    }
}

/// The texts and buttons under `view` that show; hidden ones, such as the card of a request that does not wait, do
/// not count.
fn collect(view: &NSView, seen: &mut OrderSeen) {
    if view.isHidden() {
        return;
    }
    if let Some(button) = view.downcast_ref::<NSButton>() {
        seen.buttons.push((button.title().to_string(), button.isEnabled()));
        return;
    }
    if let Some(field) = view.downcast_ref::<NSTextField>() {
        seen.texts.push(field.stringValue().to_string());
        return;
    }
    for child in view.subviews().iter() {
        collect(&child, seen);
    }
}
