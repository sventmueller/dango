//! What the self-test does with the sheet of an automation.

use ide_ui_common::util::ns;
use objc2::DefinedClass;

use super::AutomationSheet;

pub(crate) fn fill(sheet: &AutomationSheet, name: &str, text: &str) {
    if let Some(ui) = sheet.ivars().ui.get() {
        ui.name.setStringValue(&ns(name));
        ui.text.setString(&ns(text));
    }
}

pub(crate) fn save(sheet: &AutomationSheet) {
    sheet.save();
}
