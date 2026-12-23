//! The parts of a card being built that take a new text in place once its entry changes: the text of an open thought,
//! the lines of a tool's output and the link to the rest of them.

use std::cell::RefCell;

use objc2::Message;
use objc2::rc::Retained;
use objc2_app_kit::NSButton;

use crate::text::CardText;

/// The parts of the card being built that take a new text in place.
#[derive(Default)]
pub struct Parts {
    pub text: Option<Retained<CardText>>,
    /// The lines of a tool's output `text` shows.
    pub shown: Option<String>,
    pub more: Option<Retained<NSButton>>,
}

/// What `build` builds with the timeline's `inputs`, with the parts it noted there.
pub fn collect<R>(inputs: &RefCell<super::Inputs>, build: impl FnOnce() -> R) -> (R, Parts) {
    let before = inputs.borrow_mut().noted.replace(Parts::default());
    let built = build();
    let mut inputs = inputs.borrow_mut();
    let parts = inputs.noted.take().unwrap_or_default();
    inputs.noted = before;
    (built, parts)
}

/// Notes `text` as the text of the card being built in `ctx` that follows its entry: an open thought's, or the
/// lines `shown` of a tool's output.
pub fn note_text(ctx: &super::Ctx<'_>, text: &CardText, shown: Option<String>) {
    if let Some(parts) = ctx.inputs.borrow_mut().noted.as_mut() {
        parts.text = Some(text.retain());
        parts.shown = shown;
    }
}

/// Notes `link` as the one of the card being built in `ctx` that says how many more lines of output there are.
pub fn note_more(ctx: &super::Ctx<'_>, link: &NSButton) {
    if let Some(parts) = ctx.inputs.borrow_mut().noted.as_mut() {
        parts.more = Some(link.retain());
    }
}
