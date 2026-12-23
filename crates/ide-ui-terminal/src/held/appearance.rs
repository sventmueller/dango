//! What a terminal view draws its text with.

use std::cell::{Cell, Ref, RefCell};
use std::rc::Rc;

use ide_ui_terminal_render::palette::{self, Theme};
use ide_ui_terminal_render::render::Fonts;

/// What a terminal view draws its text with.
pub(crate) struct Appearance {
    pub(crate) size: Cell<f64>,
    pub(crate) fonts: RefCell<Option<Rc<Fonts>>>,
    pub(crate) theme: RefCell<Theme>,
}

impl Appearance {
    /// Fonts of `size` points, in the light theme until the view learns its appearance.
    pub(crate) fn new(size: f64) -> Appearance {
        Appearance {
            size: Cell::new(size),
            fonts: RefCell::new(None),
            theme: RefCell::new(palette::theme(false, false)),
        }
    }

    pub(crate) fn size(&self) -> f64 {
        self.size.get()
    }

    /// Draws with fonts of `size` points from now on; whether that changed the size.
    pub(crate) fn set_size(&self, size: f64) -> bool {
        if (self.size.replace(size) - size).abs() < f64::EPSILON {
            return false;
        }
        self.fonts.borrow_mut().take();
        true
    }

    pub(crate) fn theme(&self) -> Ref<'_, Theme> {
        self.theme.borrow()
    }
}
