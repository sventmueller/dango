//! What the terminal draws at the shell's prompt without the input field: the suggestion and the command's colours.

pub(crate) mod model;

use std::cell::{Ref, RefCell};

use ide_terminal::{Point, TypedLine};
use ide_ui_terminal_render::tint::Tint;

use self::model::{Dismissed, Ghost};

/// What a pass over the prompt's line saw: whether the terminal suggests there, and the line with the cursor.
pub(crate) type Seen = (bool, Option<(TypedLine, Point)>);

/// What the terminal draws at the shell's prompt without the field: the suggestion and the command's colours.
#[derive(Default)]
pub(crate) struct RawPrompt {
    /// The suggestion drawn from the cursor on.
    pub(crate) ghost: RefCell<Option<Ghost>>,
    /// The colours of the command typed at the prompt.
    pub(crate) tint: RefCell<Option<Tint>>,
    pub(crate) dismissed: RefCell<Dismissed>,
    /// What the last pass over the prompt's line saw.
    pub(crate) seen: RefCell<Option<Seen>>,
}

impl RawPrompt {
    pub(crate) fn ghost(&self) -> Ref<'_, Option<Ghost>> {
        self.ghost.borrow()
    }

    pub(crate) fn tint(&self) -> Ref<'_, Option<Tint>> {
        self.tint.borrow()
    }
}
