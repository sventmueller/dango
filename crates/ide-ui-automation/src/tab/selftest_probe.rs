//! What the self-test reads of an automation's tab and does with it.

use ide_ui_common::util::ns;

use super::*;
use crate::model::Kind;

impl AutomationTab {
    pub(crate) fn is_filled(&self) -> bool {
        self.ivars().form.borrow().is_some()
    }

    /// Fills the form as a user does, with the kind of work, the name and the text; whether it took them.
    pub(crate) fn fill_in(&self, kind: Kind, name: &str, text: &str) -> bool {
        let picked = {
            let form = self.ivars().form.borrow();
            let Some(form) = form.as_ref() else { return false };
            form.name.setStringValue(&ns(name));
            form.text.setString(&ns(text));
            form.pick(kind)
        };
        self.edited();
        picked && self.unsaved()
    }

    pub(crate) fn press_save(&self) {
        self.save();
    }

    pub(crate) fn press_run(&self) {
        let id = self.ivars().id.clone();
        self.change(Call::Run {
            id,
            once: crate::new_id(),
        });
    }
}

impl Form {
    fn pick(&self, kind: Kind) -> bool {
        let at = self.kinds().iter().position(|offered| *offered == kind);
        if let Some(at) = at.and_then(|at| isize::try_from(at).ok()) {
            self.kind.selectItemAtIndex(at);
        }
        at.is_some()
    }
}
