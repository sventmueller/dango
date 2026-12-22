use objc2::DefinedClass;
use objc2::rc::Retained;
use objc2_app_kit::{NSModalResponse, NSUserInterfaceItemIdentification, NSWindow};

use crate::ci::{API_FIELD, CiSettings, List};
use ide_ui_common::util::ns;

/// The rows the table of `list` shows, and how many it counts.
pub(crate) fn rows(owner: &CiSettings, list: List) -> (Vec<[String; 2]>, isize) {
    let shown = owner.ivars().views.get().map_or(0, |views| match list {
        List::Hosts => views.hosts.numberOfRows(),
        List::Apps => views.apps.numberOfRows(),
    });
    (owner.rows(list), shown)
}

/// Selects `row` of `list` and clicks its remove button.
pub(crate) fn remove(owner: &CiSettings, list: List, row: usize) {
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
pub(crate) fn click_add(owner: &CiSettings) {
    owner.ask_host();
}

/// Types `place` and `api` into the add sheet, picks the service at `service`, and ends it with `response`.
pub(crate) fn answer_add(
    owner: &CiSettings,
    (place, api): (&str, &str),
    service: isize,
    response: NSModalResponse,
) -> bool {
    let Some((window, sheet)) = add_sheet(owner) else {
        return false;
    };
    fill_add(owner, (place, api), service);
    window.endSheet_returnCode(&sheet, response);
    true
}

fn add_sheet(owner: &CiSettings) -> Option<(Retained<NSWindow>, Retained<NSWindow>)> {
    let window = owner.ivars().views.get()?.hosts.window()?;
    let sheet = window.attachedSheet()?;
    Some((window, sheet))
}

/// Types `place` and `api` into the add sheet and picks the service at `service`; the services its menu offers.
pub(crate) fn fill_add(owner: &CiSettings, (place, api): (&str, &str), service: isize) -> Vec<String> {
    let Some((_, sheet)) = add_sheet(owner) else {
        return Vec::new();
    };
    let mut offered = Vec::new();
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
            let is_api = field.identifier().is_some_and(|name| name.to_string() == API_FIELD);
            field.setStringValue(&ns(if is_api { api } else { place }));
        }
        if let Some(popup) = view.downcast_ref::<objc2_app_kit::NSPopUpButton>() {
            popup.selectItemAtIndex(service);
            offered = popup.itemTitles().iter().map(|title| title.to_string()).collect();
        }
    }
    offered
}

/// The problem the tab shows, if any.
pub(crate) fn problem(owner: &CiSettings) -> Option<String> {
    let views = owner.ivars().views.get()?;
    (!views.problem.isHidden()).then(|| views.problem.stringValue().to_string())
}
