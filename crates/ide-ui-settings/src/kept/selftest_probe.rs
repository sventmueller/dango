//! What the self-test reads from and does with a server's window, through the code its controls run.

use objc2::DefinedClass;
use objc2::rc::Retained;
use objc2_app_kit::{NSTextField, NSView, NSWindow};

use super::{KeptWindow, new_id};
use crate::model::kept::Ask;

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

pub(crate) fn press_add(kept: &KeptWindow) {
    kept.add_automation();
}

/// Types `name` and the script `text` into the open sheet and saves it with `save`; whether there is one.
pub(crate) fn fill_sheet(kept: &KeptWindow, (name, text): (&str, &str), save: bool) -> bool {
    let sheet = kept.ivars().sheet.borrow().clone();
    let Some(sheet) = sheet else { return false };
    super::sheet::selftest_probe::fill(&sheet, name, text);
    if save {
        super::sheet::selftest_probe::save(&sheet);
    }
    true
}

/// Runs the automation called `name` now, as its menu does; whether there is one.
pub(crate) fn run(kept: &KeptWindow, name: &str) -> bool {
    let entry = kept.entries().into_iter().find(|entry| entry.automation.name == name);
    let Some(entry) = entry else { return false };
    let (id, once) = (entry.automation.id, new_id());
    kept.change(Ask::Automations(ide_automations::wire::Call::Run { id, once }));
    true
}
