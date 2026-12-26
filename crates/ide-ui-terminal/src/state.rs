//! What the terminal views of the app share, which the app keeps in its state.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::DefinedClass;
use objc2::rc::Retained;

use crate::held::palette::Palette;
use crate::view::{TerminalView, Views};

/// The terminal views of every window and the command palette.
#[derive(Default)]
pub struct State {
    pub(crate) views: Rc<Views>,
    pub(crate) palette: RefCell<Option<Palette>>,
}

impl State {
    pub fn find(&self, id: u64) -> Option<Retained<TerminalView>> {
        self.views.open.load(id)
    }

    /// The terminals open now in every window, in the order they opened.
    pub fn all(&self) -> Vec<Retained<TerminalView>> {
        self.views.open.live()
    }

    /// What the terminals hold, for the app's account of its memory: each history, read off the main thread, copy
    /// mode's copy of it while that is on, and the images and transmissions under way of all terminals together. A
    /// hidden terminal's surface and atlas need no relief under pressure, since it parks them within
    /// `held::metal::warm::KEEP_WARM` anyway.
    pub fn held(&self) -> Vec<ide_core::memory::held::Part> {
        use ide_core::memory::held::{Kind, Part};
        let views = self.all();
        let mut parts: Vec<Part> = views
            .iter()
            .filter_map(|view| view.with_session(ide_terminal::Session::history_bytes))
            .map(|bytes| Part::later(Kind::TerminalHistory, move || bytes() as u64))
            .collect();
        parts.extend(
            views
                .iter()
                .map(|view| Part::own(Kind::TerminalHistory, view.ivars().copy.held())),
        );
        parts.push(Part::own(Kind::Images, self.views.images.used()));
        parts.push(Part::own(Kind::Transfers, self.views.images.loading()));
        parts
    }
}
