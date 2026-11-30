//! The visible terminal has a Metal surface. One out of view, in a hidden tab or a window covered by others or on
//! another Space, keeps it warm for a while and parks it after (`warm`).

mod warm;

use std::cell::{Cell, RefCell};
use std::time::Instant;

use objc2::DefinedClass;
use objc2::rc::Retained;
use objc2_app_kit::NSWindowOcclusionState;
use objc2_quartz_core::CAMetalLayer;
use term_render::constant;
use term_render::thread::Renderer;
use term_session::Session;

use crate::view::TerminalView;

thread_local! {
    static HIDDEN: RefCell<warm::Hidden> = RefCell::new(warm::Hidden::default());
}

pub(super) struct Metal {
    pub(super) supported: bool,
    surface: RefCell<Option<Surface>>,
    hidden_since: Cell<Option<Instant>>,
    /// Output came while the surface was out of view, which the view takes up once it shows.
    missed: Cell<bool>,
    /// How many frames of output the view took up on the main thread, for the self-test.
    #[cfg(feature = "selftest")]
    pub(super) taken: Cell<u64>,
}

struct Surface {
    renderer: Renderer,
    layer: Retained<CAMetalLayer>,
}

impl Metal {
    pub(super) fn new() -> Self {
        Self {
            supported: term_render::gpu::shared().is_some(),
            surface: RefCell::new(None),
            hidden_since: Cell::new(None),
            missed: Cell::new(false),
            #[cfg(feature = "selftest")]
            taken: Cell::new(0),
        }
    }
}

impl TerminalView {
    pub(super) fn with_renderer<R>(&self, f: impl FnOnce(&Renderer) -> R) -> Option<R> {
        self.ivars()
            .metal
            .surface
            .borrow()
            .as_ref()
            .map(|surface| f(&surface.renderer))
    }

    pub(super) fn has_renderer(&self) -> bool {
        self.ivars().metal.surface.borrow().is_some()
    }

    /// Whether the terminal shows: in the selected tab of a window that is on screen and not covered entirely.
    pub(super) fn in_front(&self) -> bool {
        !self.isHiddenOrHasHiddenAncestor()
            && self.window().is_some_and(|window| {
                crate::kit::window_in_front(&window)
                    && window.occlusionState().contains(NSWindowOcclusionState::Visible)
            })
    }

    pub(super) fn update_surface_visibility(&self) {
        let metal = &self.ivars().metal;
        if !metal.supported {
            return;
        }
        if self.in_front() {
            if metal.hidden_since.take().is_some() {
                HIDDEN.with(|hidden| hidden.borrow_mut().forget(self.id()));
                self.with_renderer(|renderer| renderer.set_visible(true));
                self.take_missed();
            } else if !self.has_renderer() {
                self.start_surface();
            }
        } else if self.has_renderer() && metal.hidden_since.get().is_none() {
            let id = self.id();
            let since = Instant::now();
            metal.hidden_since.set(Some(since));
            self.with_renderer(|renderer| renderer.set_visible(false));
            let cooled = HIDDEN.with(|hidden| hidden.borrow_mut().hide(id, self.place(), since));
            term_base::main_after(warm::PARK_AFTER, move || check_parking(id, since));
            for view in cooled {
                if let Some(since) = crate::find(view).and_then(|view| view.ivars().metal.hidden_since.get()) {
                    term_base::main_soon(move || check_parking(view, since));
                }
            }
        }
    }

    /// Whether the terminal keeps its surface out of view, where the render thread takes the frames on its own and the
    /// view does nothing on the main thread per frame of output until it shows again.
    pub(super) fn warm_out_of_view(&self) -> bool {
        self.ivars().metal.hidden_since.get().is_some()
    }

    /// Output came while the terminal was out of view; its frame waits until it shows.
    pub(super) fn miss_frame(&self) {
        self.ivars().metal.missed.set(true);
    }

    /// The terminal shows again: it takes up the frame that waited, which also re-arms the session's redraw event.
    fn take_missed(&self) {
        if self.ivars().metal.missed.replace(false) {
            self.frame_published();
        }
    }

    /// How many frames of output the view took up on the main thread, for the self-test.
    #[cfg(feature = "selftest")]
    pub fn frames_taken(&self) -> u64 {
        self.ivars().metal.taken.get()
    }

    /// The tab group and window the terminal is in, for which surfaces stay warm.
    fn place(&self) -> Option<warm::Place> {
        let window = self.window()?;
        let address = Retained::as_ptr(&window).addr();
        let group = window
            .tabGroup()
            .map_or(address, |group| Retained::as_ptr(&group).addr());
        Some(warm::Place { group, window: address })
    }

    fn start_surface(&self) {
        let (Some(layer), Some(parent)) = (term_render::gpu::layer(), self.layer()) else {
            return;
        };
        let renderer = Renderer::new(&layer);
        let _ = self.fonts();
        renderer.set_face(self.render_face());
        renderer.set_theme(self.ivars().theme.borrow().clone());
        layer.setContentsGravity(constant!(objc2_quartz_core::kCAGravityTopLeft));
        parent.addSublayer(&layer);
        self.ivars().metal.surface.replace(Some(Surface { renderer, layer }));
        self.redraw_layer();
        self.connect_renderer();
        self.repaint();
        self.with_renderer(|renderer| renderer.attach(self));
    }

    pub(super) fn connect_renderer(&self) {
        self.with_renderer(|renderer| {
            if let Some(source) = self.with_session(|session| session.render_to_when_ready(renderer.sink())) {
                renderer.set_source(source);
            }
        });
    }

    fn park_surface(&self) {
        let surface = self.ivars().metal.surface.borrow_mut().take();
        // The surface that comes back takes the screen anew and re-arms the redraw event.
        self.ivars().metal.missed.set(false);
        if let Some(surface) = surface {
            self.with_session(Session::detach_renderer);
            surface.layer.removeFromSuperlayer();
            self.ivars().screen.borrow_mut().take();
            self.ivars().state.stale.set(true);
        }
    }
}

/// Parks the surface of terminal `id`, out of view since `since`, once its time came, or looks again then.
fn check_parking(id: u64, since: Instant) {
    let Some(view) = crate::find(id) else {
        HIDDEN.with(|hidden| hidden.borrow_mut().forget(id));
        return;
    };
    let metal = &view.ivars().metal;
    if metal.hidden_since.get() != Some(since) {
        return;
    }
    if view.in_front() {
        metal.hidden_since.set(None);
        HIDDEN.with(|hidden| hidden.borrow_mut().forget(id));
        view.with_renderer(|renderer| renderer.set_visible(true));
        view.take_missed();
        return;
    }
    let park_at = HIDDEN
        .with(|hidden| hidden.borrow().park_at(id))
        .unwrap_or(since + warm::PARK_AFTER);
    let now = Instant::now();
    if now < park_at {
        term_base::main_after(park_at - now, move || check_parking(id, since));
        return;
    }
    metal.hidden_since.set(None);
    HIDDEN.with(|hidden| hidden.borrow_mut().forget(id));
    view.park_surface();
}
