//! The switch of the settings sync in the General tab (E112): greyed with the reason while iCloud Drive is off, and
//! a way around a refused access, picking the folder in an open panel.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSButton, NSColor, NSOpenPanel, NSSwitch, NSTextField};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::t;

use super::form::{self, Row};
use ide_ui_common::util::{guarded, ns, set_action};

pub(crate) struct SyncIvars {
    switch: RefCell<Option<Retained<NSSwitch>>>,
    note: RefCell<Option<Retained<NSTextField>>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `SyncSettings` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDESyncSettings"]
    #[ivars = SyncIvars]
    pub(crate) struct SyncSettings;

    unsafe impl NSObjectProtocol for SyncSettings {}

    impl SyncSettings {
        #[unsafe(method(ideToggleSettingsSync:))]
        fn toggle(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = form::is_on(sender);
                crate::host::host().set_sync_enabled(on);
                self.reload();
            });
        }

        #[unsafe(method(ideChooseSyncFolder:))]
        fn choose(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let mtm = self.mtm();
                let panel = NSOpenPanel::openPanel(mtm);
                panel.setCanChooseDirectories(true);
                panel.setCanChooseFiles(false);
                panel.setCanCreateDirectories(true);
                panel.setMessage(Some(&ns(t(
                    "Wähle einen Ordner in iCloud Drive, den deine Macs für den Abgleich teilen.",
                ))));
                if panel.runModal() != objc2_app_kit::NSModalResponseOK {
                    return;
                }
                let picked = panel.URL().and_then(|url| url.path()).map(|p| p.to_string());
                if let Some(picked) = picked {
                    crate::host::host().use_sync_folder(std::path::Path::new(&picked));
                }
                self.reload();
            });
        }
    }
);

impl SyncSettings {
    fn new(mtm: MainThreadMarker) -> Retained<SyncSettings> {
        let this = Self::alloc(mtm).set_ivars(SyncIvars {
            switch: RefCell::new(None),
            note: RefCell::new(None),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// Shows the switch and the note as the sync is now.
    fn reload(&self) {
        let (Some(switch), Some(note)) = (self.ivars().switch.borrow().clone(), self.ivars().note.borrow().clone())
        else {
            return;
        };
        let host = crate::host::host();
        let on = host.sync_enabled();
        let available = host.sync_available();
        form::set_on(&switch, on);
        switch.setEnabled(available || on);
        let (text, warn) = crate::model::sync::note(&host.sync_status(), available);
        note.setStringValue(&ns(&text));
        let color = if warn {
            NSColor::systemRedColor()
        } else {
            NSColor::secondaryLabelColor()
        };
        note.setTextColor(Some(&color));
    }
}

/// The rows of the General tab for the settings sync; `keep` holds the object their controls send their actions to.
pub(crate) fn rows(mtm: MainThreadMarker, keep: &RefCell<Option<Retained<NSObject>>>) -> Vec<Row> {
    let target = SyncSettings::new(mtm);
    let switch = form::switch(mtm, &target, sel!(ideToggleSettingsSync:), false);
    // SAFETY: The button sends its action to the target, which answers it, set right below.
    let choose = unsafe { NSButton::buttonWithTitle_target_action(&ns(t("Ordner wählen …")), None, None, mtm) };
    set_action(&choose, &target, sel!(ideChooseSyncFolder:));
    let note = form::note_field(mtm, "", form::TEXT);
    *target.ivars().switch.borrow_mut() = Some(switch.clone());
    *target.ivars().note.borrow_mut() = Some(note.clone());
    target.reload();
    let rows = vec![
        Row::new(mtm, t("Über iCloud Drive mit meinen anderen Macs abgleichen"), &switch),
        Row::under(&note),
        Row::new(mtm, t("Ordner"), &choose),
    ];
    *keep.borrow_mut() = Some(Retained::into_super(target));
    rows
}
