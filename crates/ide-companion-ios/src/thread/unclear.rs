//! A tap on a prompt whose arrival is unclear (E412): send it again under its id, which the server reconciles with
//! the thread and runs at most once, or, after a warning that it may run twice, anew as a new prompt.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_foundation::NSIndexPath;
use objc2_ui_kit::{UIAlertAction, UIAlertActionStyle, UIAlertController, UIAlertControllerStyle};
use splat_i18n::t;

use super::ThreadController;
use crate::appearance::ns;

impl ThreadController {
    /// Offers both ways for unclear prompt `id`, whose row is at `path`.
    pub(super) fn offer_unclear(&self, id: &str, path: &NSIndexPath) {
        let mtm = self.mtm();
        let sheet = UIAlertController::alertControllerWithTitle_message_preferredStyle(
            Some(&ns(t("Unklar, ob angekommen"))),
            None,
            UIAlertControllerStyle::ActionSheet,
            mtm,
        );
        let (weak, again) = (Weak::from(self), id.to_owned());
        let send_again = RcBlock::new(move |_: NonNull<UIAlertAction>| {
            if let Some(this) = weak.load() {
                this.retry(&again);
            }
        });
        sheet.addAction(&UIAlertAction::actionWithTitle_style_handler(
            Some(&ns(t("Erneut senden"))),
            UIAlertActionStyle::Default,
            Some(&send_again),
            mtm,
        ));
        let (weak, anew) = (Weak::from(self), id.to_owned());
        let send_anew = RcBlock::new(move |_: NonNull<UIAlertAction>| {
            if let Some(this) = weak.load() {
                this.confirm_anew(&anew);
            }
        });
        sheet.addAction(&UIAlertAction::actionWithTitle_style_handler(
            Some(&ns(t("Trotzdem neu senden"))),
            UIAlertActionStyle::Destructive,
            Some(&send_anew),
            mtm,
        ));
        sheet.addAction(&UIAlertAction::actionWithTitle_style_handler(
            Some(&ns(t("Abbrechen"))),
            UIAlertActionStyle::Cancel,
            None,
            mtm,
        ));
        if let (Some(popover), Some(table)) = (sheet.popoverPresentationController(), self.ivars().table.get()) {
            match table.cellForRowAtIndexPath(path) {
                Some(cell) => popover.setSourceView(Some(&cell)),
                None => popover.setSourceView(Some(table)),
            }
        }
        self.presentViewController_animated_completion(&sheet, true, None);
    }

    /// Asks whether prompt `id` goes anew although it may run twice, and sends it so once the user agrees.
    fn confirm_anew(&self, id: &str) {
        let mtm = self.mtm();
        let alert = UIAlertController::alertControllerWithTitle_message_preferredStyle(
            Some(&ns(t("Trotzdem neu senden?"))),
            Some(&ns(t("Kam der Prompt doch an, führt der Agent ihn zweimal aus."))),
            UIAlertControllerStyle::Alert,
            mtm,
        );
        alert.addAction(&UIAlertAction::actionWithTitle_style_handler(
            Some(&ns(t("Abbrechen"))),
            UIAlertActionStyle::Cancel,
            None,
            mtm,
        ));
        let (weak, id) = (Weak::from(self), id.to_owned());
        let anew = RcBlock::new(move |_: NonNull<UIAlertAction>| {
            if let Some(this) = weak.load() {
                this.send_anew(&id);
            }
        });
        alert.addAction(&UIAlertAction::actionWithTitle_style_handler(
            Some(&ns(t("Trotzdem neu senden"))),
            UIAlertActionStyle::Destructive,
            Some(&anew),
            mtm,
        ));
        self.presentViewController_animated_completion(&alert, true, None);
    }
}
