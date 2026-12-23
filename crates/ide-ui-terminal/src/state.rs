//! What the terminal views of the app share, which the app keeps in its state.

use std::cell::RefCell;
use std::collections::HashMap;

use objc2::DefinedClass;
use objc2::rc::{Retained, Weak};

use crate::held::metal::warm::Hidden;
use crate::held::palette::Palette;
use crate::view::TerminalView;

/// The terminal views of every window by id.
#[derive(Default)]
pub struct State {
    pub(crate) views: RefCell<HashMap<u64, Weak<TerminalView>>>,
    /// The command palette while it shows.
    pub(crate) palette: RefCell<Option<Palette>>,
    pub(crate) hidden: RefCell<Hidden>,
    images: ide_terminal::graphics::ImageBudget,
}

impl State {
    /// The one limit on the pixels of every terminal's images, which a host hands out as `Host::image_budget`.
    pub fn image_budget(&self) -> &ide_terminal::graphics::ImageBudget {
        &self.images
    }

    /// What the terminals hold, for the app's account of its memory (E315): each history, read off the main thread,
    /// copy mode's copy of it while that is on, and the images and transmissions under way of all terminals together.
    /// A hidden terminal's surface and atlas need no relief under pressure, since it parks them within
    /// `held::metal::warm::KEEP_WARM` anyway.
    pub fn held(&self) -> Vec<ide_core::memory::held::Part> {
        use ide_core::memory::held::{Kind, Part};
        let views: Vec<Retained<TerminalView>> = self.views.borrow().values().filter_map(Weak::load).collect();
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
        parts.push(Part::own(Kind::Images, self.images.used()));
        parts.push(Part::own(Kind::Transfers, self.images.loading()));
        parts
    }
}
