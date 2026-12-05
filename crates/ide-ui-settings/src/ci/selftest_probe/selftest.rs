use objc2::DefinedClass;
use objc2_app_kit::NSModalResponse;

use crate::ci::{CiSettings, List};
use ide_ui_common::util::ns;

/// The rows the table of `list` shows, and how many it counts.
pub fn rows(owner: &CiSettings, list: List) -> (Vec<[String; 2]>, isize) {
    let shown = owner.ivars().views.get().map_or(0, |views| match list {
        List::Hosts => views.hosts.numberOfRows(),
        List::Apps => views.apps.numberOfRows(),
    });
    (owner.rows(list), shown)
}

/// Selects `row` of `list` and clicks its remove button.
pub fn remove(owner: &CiSettings, list: List, row: usize) {
    let Some(views) = owner.ivars().views.get() else { return };
    let (table, button) = match list {
        List::Hosts => (&views.hosts, &views.remove_host),
        List::Apps => (&views.apps, &views.remove_app),
    };
    table.selectRowIndexes_byExtendingSelection(&objc2_foundation::NSIndexSet::indexSetWithIndex(row), false);
    // SAFETY: `set_action` gave the button a target that answers its action with the sender.
    unsafe { button.performClick(None) };
}

/// Asks for a host to add, as the add button does.
pub fn click_add(owner: &CiSettings) {
    owner.ask_host();
}

/// Types `place` into the add sheet, picks the service at `service`, and ends it with `response`.
pub fn answer_add(owner: &CiSettings, place: &str, service: isize, response: NSModalResponse) -> bool {
    let Some(window) = owner.ivars().views.get().and_then(|v| v.hosts.window()) else {
        return false;
    };
    let Some(sheet) = window.attachedSheet() else {
        return false;
    };
    fn collect(view: &objc2_app_kit::NSView, into: &mut Vec<objc2::rc::Retained<objc2_app_kit::NSView>>) {
        for subview in view.subviews().iter() {
            collect(&subview, into);
            into.push(subview);
        }
    }
    let mut views = vec![];
    if let Some(content) = sheet.contentView() {
        collect(&content, &mut views);
    }
    for view in &views {
        if let Some(field) = view.downcast_ref::<objc2_app_kit::NSTextField>()
            && field.isEditable()
        {
            field.setStringValue(&ns(place));
        }
        if let Some(popup) = view.downcast_ref::<objc2_app_kit::NSPopUpButton>() {
            popup.selectItemAtIndex(service);
        }
    }
    window.endSheet_returnCode(&sheet, response);
    true
}

/// The problem the tab shows, if any.
pub fn problem(owner: &CiSettings) -> Option<String> {
    let views = owner.ivars().views.get()?;
    (!views.problem.isHidden()).then(|| views.problem.stringValue().to_string())
}
