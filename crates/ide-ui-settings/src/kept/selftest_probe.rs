//! What the self-test reads of a server's window.

use objc2::rc::Retained;
use objc2_app_kit::{NSTextField, NSView, NSWindow};

use super::KeptWindow;

fn collect(view: &NSView, texts: &mut Vec<String>) {
    if let Some(field) = view.downcast_ref::<NSTextField>() {
        texts.push(field.stringValue().to_string());
    }
    for inner in view.subviews().iter() {
        collect(&inner, texts);
    }
}

pub(crate) fn window(kept: &KeptWindow) -> Option<Retained<NSWindow>> {
    kept.window()
}

/// Every text the window shows.
pub(crate) fn texts(kept: &KeptWindow) -> Vec<String> {
    let mut texts = Vec::new();
    if let Some(view) = kept.window().and_then(|window| window.contentView()) {
        collect(&view, &mut texts);
    }
    texts
}
