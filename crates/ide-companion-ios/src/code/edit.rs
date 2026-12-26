//! Changing a file from the code screen (E263): the Mac hands out a file's fingerprint only when it may be changed,
//! and refuses the new text when the file changed since or waits unsaved in an editor there.

use ide_companion::{Action, FileText, Want};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_foundation::NSArray;
use objc2_ui_kit::UIBarButtonItem;
use splat_i18n::t;

use super::CodeController;
use crate::screen;

/// Shows the reload button, with an edit button beside it while `file` may be changed.
pub(super) fn offer(this: &CodeController, file: Option<FileText>) {
    let mtm = this.mtm();
    let editable = file.filter(|f| f.revision.is_some());
    let weak = objc2::rc::Weak::from(this);
    let mut items: Vec<Retained<UIBarButtonItem>> = vec![screen::bar_item(
        mtm,
        t("Neu laden"),
        Some("arrow.clockwise"),
        false,
        move || {
            if let Some(this) = weak.load() {
                this.load(true);
            }
        },
    )];
    if let Some(file) = editable {
        let weak = objc2::rc::Weak::from(this);
        items.push(screen::bar_item(
            mtm,
            t("Bearbeiten"),
            Some("square.and.pencil"),
            false,
            move || {
                if let Some(this) = weak.load() {
                    edit(&this, &file);
                }
            },
        ));
    }
    this.navigationItem()
        .setRightBarButtonItems(Some(&NSArray::from_retained_slice(&items)));
}

/// Opens `file` in the writing sheet and has the Mac save what comes back, then shows the file again.
fn edit(this: &CodeController, file: &FileText) {
    let Want::File { workspace, path } = this.ivars().want.clone() else {
        return;
    };
    let Some(revision) = file.revision.clone() else { return };
    let demo = this.ivars().demo;
    let weak = objc2::rc::Weak::from(this);
    let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
    let (writing, hint) = this.ivars().unsaved.borrow().edit(file);
    crate::write_sheet::present_code(this, (&name, hint, t("Sichern")), writing, move |text| {
        let Some(this) = weak.load() else { return };
        let action = Action::SaveFile {
            workspace,
            path,
            text: text.clone(),
            revision: revision.clone(),
        };
        screen::perform(&*this, action, demo, move |this: &CodeController, saved| {
            this.ivars().unsaved.borrow_mut().answered(text, revision, saved);
            this.load(false);
        });
    });
}
