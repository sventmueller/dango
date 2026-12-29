//! The sheet that sets the central workspace up the first time.

use block2::RcBlock;
use ide_ui_common::build;
use ide_ui_common::util::guarded;
use ide_ui_settings::form;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::{NSButton, NSModalResponse, NSWindow};
use splat_i18n::t;

use super::{CentralPage, Purpose};

/// The highest the part above the buttons gets before it scrolls.
const TALLEST: f64 = 520.0;

pub(super) struct Sheet {
    window: Retained<NSWindow>,
    done: Retained<NSButton>,
}

impl Sheet {
    pub(super) fn may_finish(&self, may: bool) {
        self.done.setEnabled(may);
    }

    pub(super) fn close(&self) {
        form::sheet::end(&self.window);
    }
}

/// Shows the sheet on `parent`, unless that has one already.
pub(crate) fn set_up(parent: &NSWindow) {
    if parent.attachedSheet().is_some() {
        return;
    }
    let mtm = parent.mtm();
    let page = CentralPage::for_purpose(mtm, Purpose::SetUp);
    let window = form::sheet::window(mtm);
    let done = build::push_button(mtm, t("Fertig"), &page, sel!(ideCentralDone:));
    done.setKeyEquivalent(&ide_ui_common::util::ns("\r"));
    done.setEnabled(false);
    let cancel = build::push_button(mtm, t("Abbrechen"), &page, sel!(ideCentralCancel:));
    cancel.setKeyEquivalent(&ide_ui_common::util::ns("\u{1b}"));
    let content = crate::sheet::framed(mtm, &page.view(), (TALLEST, false), &[], &[&cancel, &done]);
    window.setContentView(Some(&content));
    let _ = page.ivars().sheet.set(Sheet {
        window: window.clone(),
        done,
    });
    // The block keeps the page, whose controls hold it only weakly, until the sheet is through.
    let kept = RcBlock::new(move |_: NSModalResponse| {
        guarded((), || {
            let _ = &page;
        });
    });
    parent.beginSheet_completionHandler(&window, Some(&kept));
}
