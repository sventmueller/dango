//! The self-test's hooks of `choosing.rs`, kept out of its production code.

use ide_core::settings::Settings;
use objc2::DefinedClass;

use crate::languages::choosing::Choosing;
use crate::model::language_choices::{checker_menu, choose_checker};

impl Choosing {
    /// Keeps the last item of the menu of who checks the shown language, or the first, and gives its words.
    pub(crate) fn pick_checker(&self, last: bool) -> Option<String> {
        let language = self.ivars().language.borrow().clone()?;
        let menu = checker_menu(&Settings::load_user(), &language)?;
        let place = if last { menu.items().len() - 1 } else { 0 };
        self.choose(Some(place), choose_checker);
        menu.items().get(place).cloned()
    }
}
