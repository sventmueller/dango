//! The self-test's hooks of `order.rs`.

use super::*;

use crate::selftest::OrderSeen;

impl OrderTab {
    /// What the tab shows: the texts of its condition and body, its buttons and its commands.
    pub(crate) fn seen(&self) -> OrderSeen {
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
        };
        for view in [&*ui.condition as &NSView, &ui.request.card, &ui.body] {
            collect(view, &mut seen);
        }
        for item in &ui.items {
            seen.buttons.push((item.title().to_string(), item.isEnabled()));
        }
        seen
    }

    /// Runs `command` as its button does.
    pub(crate) fn press(&self, command: Command) {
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
