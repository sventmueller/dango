//! Saving the project dialog: the file goes out on its store's lane while the dialog shows that and takes no input; a
//! failure stays in the dialog, and a file that changed since it opened is the user's to reload or overwrite.

use ide_factory::workflow::WORKFLOW_FILE;
use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::util::ns;
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSAccessibility, NSAlertSecondButtonReturn, NSAlertThirdButtonReturn, NSControl, NSControlSize,
    NSProgressIndicator, NSProgressIndicatorStyle, NSView,
};
use splat_i18n::{t, tf};

use super::ProjectSheet;
use crate::host::host;
use crate::host::workflow_file::{OnChange, Unsaved};

/// The indicator that turns while the file is being written, hidden until then.
pub(super) fn progress(mtm: MainThreadMarker) -> Retained<NSProgressIndicator> {
    let progress = NSProgressIndicator::new(mtm);
    progress.setStyle(NSProgressIndicatorStyle::Spinning);
    progress.setControlSize(NSControlSize::Small);
    progress.setDisplayedWhenStopped(false);
    progress.setAccessibilityLabel(Some(&ns(t("Sichern"))));
    progress
}

/// Adds the controls in `view` that take input now to `found`.
fn enabled_controls(view: &NSView, found: &mut Vec<Retained<NSControl>>) {
    if let Some(control) = view.downcast_ref::<NSControl>()
        && control.isEnabled()
    {
        found.push(control.retain());
    }
    for child in view.subviews() {
        enabled_controls(&child, found);
    }
}

impl ProjectSheet {
    /// Takes the fields into the file and writes it, unless it has new errors.
    pub(super) fn save(&self) {
        if self.is_saving() {
            return;
        }
        let before = self.ivars().file.borrow().errors();
        if let Err(error) = self.take_fields() {
            return self.problem(&error.0);
        }
        let after = self.ivars().file.borrow().errors();
        if !after.is_empty() && after != before {
            return self.problem(&after.join("\n"));
        }
        self.write(OnChange::Refuse);
    }

    pub(super) fn is_saving(&self) -> bool {
        self.ivars().paused.borrow().is_some()
    }

    fn write(&self, on_change: OnChange) {
        self.pause();
        let text = self.ivars().file.borrow().text().to_string();
        let opened = self.ivars().opened.clone();
        let me = Weak::from(self);
        let then = Box::new(move |saved| {
            if let Some(sheet) = me.load() {
                sheet.saved(saved);
            }
        });
        host().save_project_file(self.ivars().target.root(), (opened, text), on_change, then);
    }

    /// Shows that the file is being written; the dialog takes no input until [`ProjectSheet::resume`].
    fn pause(&self) {
        let ui = self.ui();
        let mut controls = Vec::new();
        if let Some(content) = ui.panel.contentView() {
            enabled_controls(&content, &mut controls);
        }
        for control in &controls {
            control.setEnabled(false);
        }
        *self.ivars().paused.borrow_mut() = Some(controls);
        // SAFETY: Starting the animation of an indicator on the main thread, with no sender.
        unsafe { ui.progress.startAnimation(None) };
    }

    fn resume(&self) {
        let controls = self.ivars().paused.borrow_mut().take();
        for control in controls.unwrap_or_default() {
            control.setEnabled(true);
        }
        // SAFETY: Stopping the animation of an indicator on the main thread, with no sender.
        unsafe { self.ui().progress.stopAnimation(None) };
    }

    fn saved(&self, saved: Result<(), Unsaved>) {
        self.resume();
        match saved {
            Ok(()) => {
                self.close();
                self.ivars().target.refresh();
            }
            Err(Unsaved::Failed(why)) => self.problem(&why.0),
            Err(Unsaved::Changed) => {
                self.problem(t("Die Datei wurde inzwischen außerhalb geändert."));
                self.ask_about_change();
            }
        }
    }

    /// Asks what to do with a file that no longer holds what the dialog read.
    fn ask_about_change(&self) {
        let me = Weak::from(self);
        Alert::new(
            self.mtm(),
            &tf("„{}“ wurde inzwischen außerhalb geändert.", &[WORKFLOW_FILE]),
        )
        .warning()
        .informative(t("Sichern überschreibt diese Änderungen."))
        .button(t("Abbrechen"), Role::CancelOnReturn)
        .button(t("Neu laden"), Role::Plain)
        .button(t("Überschreiben"), Role::Destructive)
        .sheet(&self.ui().panel, move |response| {
            let Some(sheet) = me.load() else { return };
            if response == NSAlertSecondButtonReturn {
                sheet.ivars().reopens.set(true);
                sheet.close();
            } else if response == NSAlertThirdButtonReturn {
                sheet.write(OnChange::Overwrite);
            }
        });
    }
}
