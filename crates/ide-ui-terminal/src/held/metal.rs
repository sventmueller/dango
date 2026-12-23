//! The GPU surface of a terminal view, while it has one, and which hidden views keep theirs (`warm`).

pub(crate) mod warm;

use std::cell::{Cell, RefCell};
use std::time::Instant;

use ide_ui_terminal_render::thread::Renderer;
use objc2::rc::Retained;
use objc2_quartz_core::CAMetalLayer;

/// The GPU surface of a terminal view, while it has one.
pub(crate) struct Metal {
    pub(crate) supported: bool,
    pub(crate) surface: RefCell<Option<Surface>>,
    pub(crate) hidden_since: Cell<Option<Instant>>,
    /// Output came while the surface was out of view, which the view takes up once it shows.
    pub(crate) missed: Cell<bool>,
    /// How many frames of output the view took up on the main thread, for the self-test.
    #[cfg(feature = "selftest")]
    pub(crate) taken: Cell<u64>,
}

pub(crate) struct Surface {
    pub(crate) renderer: Renderer,
    pub(crate) layer: Retained<CAMetalLayer>,
}

impl Metal {
    pub(crate) fn new() -> Self {
        Self {
            supported: ide_ui_terminal_render::gpu::shared().is_some(),
            surface: RefCell::new(None),
            hidden_since: Cell::new(None),
            missed: Cell::new(false),
            #[cfg(feature = "selftest")]
            taken: Cell::new(0),
        }
    }

    /// Whether the Mac has a GPU the view draws with.
    pub(crate) fn supported(&self) -> bool {
        self.supported
    }

    pub(crate) fn with_renderer<R>(&self, f: impl FnOnce(&Renderer) -> R) -> Option<R> {
        self.surface.borrow().as_ref().map(|surface| f(&surface.renderer))
    }

    pub(crate) fn has_renderer(&self) -> bool {
        self.surface.borrow().is_some()
    }

    /// Whether the terminal keeps its surface out of view, where the render thread takes the frames on its own and the
    /// view does nothing on the main thread per frame of output until it shows again.
    pub(crate) fn warm_out_of_view(&self) -> bool {
        self.hidden_since.get().is_some()
    }

    /// Output came while the terminal was out of view; its frame waits until it shows.
    pub(crate) fn miss_frame(&self) {
        self.missed.set(true);
    }

    #[cfg(feature = "selftest")]
    pub(crate) fn count_taken(&self) {
        self.taken.set(self.taken.get() + 1);
    }
}
