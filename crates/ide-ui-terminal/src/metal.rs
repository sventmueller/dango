//! The visible terminal has a Metal surface. One out of view, in a hidden tab or a window covered by others or on
//! another Space, keeps it warm for a while and parks it after (`warm`).

mod warm;

use std::cell::{Cell, RefCell};
use std::time::Instant;

use ide_terminal::Session;
use ide_ui_terminal_render::constant;
use ide_ui_terminal_render::thread::Renderer;
use objc2::DefinedClass;
use objc2::rc::Retained;
use objc2_app_kit::NSWindowOcclusionState;
use objc2_quartz_core::CAMetalLayer;

use crate::view::TerminalView;

/// The warm-up of Metal kept for the hidden terminal views.
pub(crate) type Hidden = warm::Hidden;

/// The GPU surface of a terminal view, while it has one.
pub(crate) struct Metal {
    supported: bool,
    surface: RefCell<Option<Surface>>,
    hidden_since: Cell<Option<Instant>>,
    /// Output came while the surface was out of view, which the view takes up once it shows.
    missed: Cell<bool>,
    /// How many frames of output the view took up on the main thread, for the self-test.
    #[cfg(feature = "selftest")]
    taken: Cell<u64>,
}

struct Surface {
    renderer: Renderer,
    layer: Retained<CAMetalLayer>,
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

    /// Whether the terminal shows: in the selected tab of a window that is on screen and not covered entirely.
    pub(crate) fn in_front(view: &TerminalView) -> bool {
        !view.isHiddenOrHasHiddenAncestor()
            && view.window().is_some_and(|window| {
                ide_ui_common::util::window_in_front(&window)
                    && window.occlusionState().contains(NSWindowOcclusionState::Visible)
            })
    }

    pub(crate) fn update_surface_visibility(&self, view: &TerminalView) {
        let in_front = Self::in_front(view);
        view.ivars()
            .process
            .with(|session| session.set_images_visible(in_front));
        if !self.supported {
            return;
        }
        let state = crate::host::state();
        if in_front {
            if self.hidden_since.take().is_some() {
                state.hidden.borrow_mut().forget(view.id());
                self.with_renderer(|renderer| renderer.set_visible(true));
                self.take_missed(view);
            } else if !self.has_renderer() {
                self.start_surface(view);
            }
        } else if self.has_renderer() && self.hidden_since.get().is_none() {
            let id = view.id();
            let since = Instant::now();
            self.hidden_since.set(Some(since));
            self.with_renderer(|renderer| renderer.set_visible(false));
            let cooled = state.hidden.borrow_mut().hide(id, place(view), since);
            ide_core::main_after(warm::PARK_AFTER, move || check_parking(id, since));
            for view in cooled {
                if let Some(since) = crate::find(view).and_then(|view| view.ivars().metal.hidden_since.get()) {
                    ide_core::main_soon(move || check_parking(view, since));
                }
            }
        }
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

    /// The terminal shows again: it takes up the frame that waited, which also re-arms the session's redraw event.
    fn take_missed(&self, view: &TerminalView) {
        if self.missed.replace(false) {
            view.ivars().screen.frame_published(view);
        }
    }

    #[cfg(feature = "selftest")]
    pub(crate) fn count_taken(&self) {
        self.taken.set(self.taken.get() + 1);
    }

    fn start_surface(&self, view: &TerminalView) {
        let (Some(layer), Some(parent)) = (ide_ui_terminal_render::gpu::layer(), view.layer()) else {
            return;
        };
        let renderer = Renderer::new(&layer);
        let appearance = &view.ivars().appearance;
        let _ = appearance.fonts(view);
        renderer.set_face(appearance.face());
        renderer.set_theme(appearance.theme().clone());
        layer.setContentsGravity(constant!(objc2_quartz_core::kCAGravityTopLeft));
        parent.addSublayer(&layer);
        self.surface.replace(Some(Surface { renderer, layer }));
        let screen = &view.ivars().screen;
        screen.redraw_layer(view);
        self.connect_renderer(view);
        screen.repaint(view);
        self.with_renderer(|renderer| renderer.attach(view));
    }

    pub(crate) fn connect_renderer(&self, view: &TerminalView) {
        self.with_renderer(|renderer| {
            if let Some(source) = view.with_session(|session| session.render_to_when_ready(renderer.sink())) {
                renderer.set_source(source);
            }
        });
    }

    fn park_surface(&self, view: &TerminalView) {
        let surface = self.surface.borrow_mut().take();
        // The surface that comes back takes the screen anew and re-arms the redraw event.
        self.missed.set(false);
        if let Some(surface) = surface {
            view.with_session(Session::detach_renderer);
            surface.layer.removeFromSuperlayer();
            view.ivars().screen.forget();
            view.ivars().state.stale.set(true);
        }
    }
}

impl TerminalView {
    /// How many frames of output the view took up on the main thread, for the self-test.
    #[cfg(feature = "selftest")]
    pub fn frames_taken(&self) -> u64 {
        self.ivars().metal.taken.get()
    }
}

/// The tab group and window the terminal is in, for which surfaces stay warm.
fn place(view: &TerminalView) -> Option<warm::Place> {
    let window = view.window()?;
    let address = Retained::as_ptr(&window).addr();
    let group = window
        .tabGroup()
        .map_or(address, |group| Retained::as_ptr(&group).addr());
    Some(warm::Place { group, window: address })
}

/// Parks the surface of terminal `id`, out of view since `since`, once its time came, or looks again then.
fn check_parking(id: u64, since: Instant) {
    let state = crate::host::state();
    let Some(view) = crate::find(id) else {
        state.hidden.borrow_mut().forget(id);
        return;
    };
    let metal = &view.ivars().metal;
    if metal.hidden_since.get() != Some(since) {
        return;
    }
    if Metal::in_front(&view) {
        metal.hidden_since.set(None);
        state.hidden.borrow_mut().forget(id);
        metal.with_renderer(|renderer| renderer.set_visible(true));
        metal.take_missed(&view);
        return;
    }
    let park_at = state.hidden.borrow().park_at(id).unwrap_or(since + warm::PARK_AFTER);
    let now = Instant::now();
    if now < park_at {
        ide_core::main_after(park_at - now, move || check_parking(id, since));
        return;
    }
    metal.hidden_since.set(None);
    state.hidden.borrow_mut().forget(id);
    metal.park_surface(&view);
}
