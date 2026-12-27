//! What a tab's menus offered last.

use std::cell::RefCell;

/// What the menus offered, so the picked item's tag can be read.
#[derive(Debug, Default)]
pub(crate) struct Offered {
    pub(crate) commands: Vec<String>,
    pub(crate) models: Vec<String>,
    pub(crate) efforts: Vec<String>,
    pub(crate) modes: Vec<String>,
    pub(crate) past: Vec<crate::Resume>,
    /// The agents the thread can be handed over to.
    pub(crate) others: Vec<crate::Agent>,
}

/// The tab's menus and what they offered last.
#[derive(Default)]
pub(crate) struct Menus {
    pub(crate) offered: RefCell<Offered>,
}

impl Menus {
    /// What the menus offer, to be set as one of them is built.
    #[cfg(feature = "own-agent")]
    pub(crate) fn offered_mut(&self) -> std::cell::RefMut<'_, Offered> {
        self.offered.borrow_mut()
    }

    pub(crate) fn offered(&self) -> std::cell::Ref<'_, Offered> {
        self.offered.borrow()
    }
}

#[cfg(feature = "selftest")]
impl Menus {
    /// Has the menus offered `models`, `efforts` and `modes`, as if they had shown.
    pub(crate) fn offer(&self, models: Vec<String>, efforts: Vec<String>, modes: Vec<String>) {
        let mut offered = self.offered.borrow_mut();
        offered.models = models;
        offered.efforts = efforts;
        offered.modes = modes;
    }
}
