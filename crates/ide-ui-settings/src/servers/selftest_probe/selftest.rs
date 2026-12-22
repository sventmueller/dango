use objc2::DefinedClass;
use objc2_app_kit::NSModalResponse;

use crate::servers::ServersSettings;
use ide_ui_common::util::ns;

/// The rows the table of the user's servers or of the built-in languages shows, and how many it counts.
pub(crate) fn rows(owner: &ServersSettings, custom: bool) -> (Vec<Vec<String>>, isize) {
    let shown = owner.ivars().views.get().map_or(0, |views| {
        if custom {
            views.custom.numberOfRows()
        } else {
            views.built_in.numberOfRows()
        }
    });
    (owner.rows(custom), shown)
}

/// Selects `row` of the user's servers and clicks the remove button.
pub(crate) fn remove(owner: &ServersSettings, row: usize) {
    let Some(views) = owner.ivars().views.get() else { return };
    views
        .custom
        .selectRowIndexes_byExtendingSelection(&objc2_foundation::NSIndexSet::indexSetWithIndex(row), false);
    // SAFETY: `set_action` gave the button a target that answers its action with the sender.
    unsafe { views.remove.performClick(None) };
}

/// Asks for a server to add, as the add button does.
pub(crate) fn click_add(owner: &ServersSettings) {
    owner.ask();
}

/// Types `values` into the add sheet's fields in their order and ends it with `response`.
pub(crate) fn answer_add(owner: &ServersSettings, values: [&str; 3], response: NSModalResponse) -> bool {
    let Some(window) = owner.ivars().views.get().and_then(|v| v.custom.window()) else {
        return false;
    };
    let Some(sheet) = window.attachedSheet() else {
        return false;
    };
    fn collect(view: &objc2_app_kit::NSView, into: &mut Vec<objc2::rc::Retained<objc2_app_kit::NSTextField>>) {
        for subview in view.subviews().iter() {
            if let Some(field) = subview.downcast_ref::<objc2_app_kit::NSTextField>()
                && field.isEditable()
            {
                into.push(objc2::Message::retain(field));
            }
            collect(&subview, into);
        }
    }
    let mut fields = vec![];
    if let Some(content) = sheet.contentView() {
        collect(&content, &mut fields);
    }
    fields.sort_by(|a, b| {
        let y = |f: &objc2_app_kit::NSTextField| f.convertRect_toView(f.bounds(), None).origin.y;
        y(b).total_cmp(&y(a))
    });
    for (field, value) in fields.iter().zip(values) {
        field.setStringValue(&ns(value));
    }
    window.endSheet_returnCode(&sheet, response);
    fields.len() == 3
}

/// The problem the tab shows, if any.
pub(crate) fn problem(owner: &ServersSettings) -> Option<String> {
    let views = owner.ivars().views.get()?;
    (!views.problem.isHidden()).then(|| views.problem.stringValue().to_string())
}
