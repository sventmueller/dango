//! The render thread (E5): one thread with its own run loop draws every terminal's frames, each paced by a
//! `CADisplayLink` of its view, which beats at the rate of the display the view is on. A surface that drew nothing in
//! the last display frame draws a new frame at once, so an echo is committed within a millisecond and shows with the
//! next display frame (B1); while frames keep coming, the link paces them. With nothing new for a few display frames it
//! pauses its link, and a new frame wakes it. `CAMetalDisplayLink`, made for this, refuses `nextDrawable` and so cannot
//! draw between its beats. Atlases, fonts and GPU buffers belong to this thread, an atlas shared by every surface with
//! the same face and scale; the main thread only hands over the layer's geometry, the colours and the overlay, and the
//! session's reader thread only says that a frame waits. A thread of the system's pool takes the drawables
//! (`drawables.rs`), so a layer that has none keeps no other surface waiting.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use block2::RcBlock;
use dispatch2::{DispatchQoS, DispatchQueue, GlobalQueueIdentifier};
use ide_core::{LockIgnoringPoison, LockRepairing};
use ide_terminal::{FrameSink, FrameSource, Snapshot};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, DefinedClass, Message, define_class, msg_send};
use objc2_core_foundation::{CFRetained, CFRunLoop, CGRect, CGSize};
use objc2_foundation::{NSObject, NSObjectProtocol, NSRunLoop, NSTimer};
use objc2_metal::{MTLCommandBuffer, MTLDevice, MTLDrawable, MTLTexture};
use objc2_quartz_core::{CADisplayLink, CAMetalDrawable, CAMetalLayer};

use crate::atlases::Atlas;
use crate::drawables::{Drawables, Next};
use crate::palette::Theme;
use crate::render::Overlay;
use crate::shape::Typography;
use crate::sprites::QuadCanvas;

/// How many display frames a surface waits with nothing new before it pauses its link.
const IDLE_FRAMES: u32 = 3;

/// How long a display link may stay silent before a woken surface draws by itself, as where a display's link never fires
/// (a virtual display, the self-tests' among them).
const LINK_SILENT: std::time::Duration = std::time::Duration::from_millis(100);

/// How many latencies a surface keeps for the bench.
const KEPT_LATENCIES: usize = 4096;

/// How long a frame that moved the cursor away from the overlay's colours and suggestion waits for the main thread's
/// overlay for it; a busy main thread delays the echo no longer than this.
const HOLD_MAX: std::time::Duration = std::time::Duration::from_millis(2);

/// Pictures committed so far.
static PRESENTED: AtomicU64 = AtomicU64::new(0);
/// Pictures committed with colours or a suggestion made for another cursor, which they then lack.
static STALE: AtomicU64 = AtomicU64::new(0);

/// An object that several threads use at the same time.
///
/// # Safety
/// Retaining and releasing the object and everything this module calls on it must be sound from any thread, also while
/// another thread uses it.
unsafe trait UsedByAnyThread {}

// SAFETY: Core Foundation's run loop functions are thread-safe, unlike `NSRunLoop`'s methods; other threads only add
// blocks to it and wake it, which is how it is told of work from outside.
unsafe impl UsedByAnyThread for CFRetained<CFRunLoop> {}

// SAFETY: Off the main thread only `nextDrawable` is called, which a render thread of its own is a common use of; what the
// main thread may set meanwhile and the call reads, `drawableSize`, is declared atomic.
unsafe impl UsedByAnyThread for Retained<CAMetalLayer> {}

/// What several threads hold at the same time.
struct Shareable<T: UsedByAnyThread>(T);

// SAFETY: As `UsedByAnyThread` demands of the object.
unsafe impl<T: UsedByAnyThread> Send for Shareable<T> {}
// SAFETY: As for `Send`.
unsafe impl<T: UsedByAnyThread> Sync for Shareable<T> {}

/// A display link on its way from the main thread, which makes it, to the render thread, which alone uses it from then
/// on. It is not `Sync`: Apple documents only `invalidate` as safe to call beside the thread the link runs on.
struct HandedLink(Retained<CADisplayLink>);

// SAFETY: The main thread keeps no reference and calls nothing on the link after making it, and the link joins its only
// run loop, the render thread's, once it arrived there; so no two threads ever use it at once.
unsafe impl Send for HandedLink {}

/// A drawable on its way from the thread that took it to the render thread, which alone draws into it.
struct HandedDrawable(Retained<ProtocolObject<dyn CAMetalDrawable>>);

// SAFETY: The thread that took the drawable calls nothing on it and keeps no reference, as its autorelease pool is
// drained before the drawable is handed over.
unsafe impl Send for HandedDrawable {}

/// The answer to request `number` of surface `id` for a drawable.
struct Answer {
    id: u64,
    number: u64,
    drawable: Option<HandedDrawable>,
}

/// What lies over a frame, as the view decides it on the main thread.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OverlayState {
    /// The view has the keyboard focus and its window is the key window.
    pub focused: bool,
    /// The cursor is in the visible phase of its blinking.
    pub cursor_on: bool,
    /// Something of the view stands in for the cursor, such as copy mode's, so the program's is not drawn.
    pub hide_cursor: bool,
    /// Text an input method is composing, shown at the cursor.
    pub marked: String,
    /// A suggestion for the rest of the line being typed and the cursor position it was made for.
    pub ghost: Option<(ide_terminal::Point, String)>,
    /// The colours of the command typed at the prompt.
    pub tint: Option<crate::tint::Tint>,
    /// A line drawn after the program ended, and where.
    pub final_line: Option<(usize, String)>,
    /// The bell's flash.
    pub flash: bool,
    /// How the window shows the terminal where it overrides the program's camera (F224).
    pub view: Option<ide_terminal::snapshot::Viewpoint>,
}

/// The face the frames are drawn in.
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    /// The family, as the settings name it.
    pub family: String,
    /// The size in points.
    pub size: f64,
    /// Ligatures, features and axes (F13).
    pub typography: Typography,
}

/// Where the layer is and how many pixels a point has.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    /// The layer's frame in the view, in points.
    pub frame: CGRect,
    /// Pixels per point.
    pub scale: f64,
}

impl Geometry {
    /// The layer's size in pixels.
    fn pixels(&self) -> CGSize {
        CGSize::new(
            (self.frame.size.width * self.scale).round(),
            (self.frame.size.height * self.scale).round(),
        )
    }
}

/// What the main thread changed since the render thread last looked.
#[derive(Default)]
struct Inputs {
    source: Option<FrameSource>,
    theme: Option<Theme>,
    face: Option<Face>,
    geometry: Option<Geometry>,
    overlay: OverlayState,
    /// Something above changed, so the next display frame draws even without a new frame of the session.
    dirty: bool,
    hidden: bool,
    closed: bool,
}

/// A surface as both threads share it.
struct Shared {
    id: u64,
    layer: Shareable<Retained<CAMetalLayer>>,
    inputs: Mutex<Inputs>,
    /// When the last key was pressed, in nanoseconds since the thread started; 0 once its frame showed.
    key_at: AtomicU64,
    latencies: Mutex<Vec<u32>>,
    /// The view's display link, made on the main thread and handed to the render thread's run loop.
    link: Mutex<Option<HandedLink>>,
}

impl Shared {
    /// What the surface draws from; after a panic halfway through changing it, the next display frame draws anew.
    fn inputs(&self) -> MutexGuard<'_, Inputs> {
        self.inputs
            .lock_repairing("terminal surface", |inputs| inputs.dirty = true)
    }
}

impl FrameSink for Shared {
    fn frame_ready(&self) {
        wake(self.id);
    }
}

/// The main thread's handle of a surface the render thread draws.
pub struct Renderer {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Renderer")
            .field("id", &self.shared.id)
            .finish_non_exhaustive()
    }
}

impl Renderer {
    /// A surface that draws into `layer` on the render thread.
    pub fn new(layer: &CAMetalLayer) -> Renderer {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let shared = Arc::new(Shared {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            layer: Shareable(layer.retain()),
            inputs: Mutex::new(Inputs::default()),
            key_at: AtomicU64::new(0),
            latencies: Mutex::new(Vec::new()),
            link: Mutex::new(None),
        });
        Renderer { shared }
    }

    /// Paces the surface with the display link of `view`, which follows the view from display to display; on the
    /// main thread, once the view exists.
    pub fn attach(&self, view: &objc2_app_kit::NSView) {
        let target = LinkTarget::new(self.shared.id);
        // SAFETY: `termRenderTick:` takes the link as its one argument; the target holds only the surface's id, and the
        // render thread invalidates the link when the surface goes.
        let link = unsafe { view.displayLinkWithTarget_selector(&target, objc2::sel!(termRenderTick:)) };
        *self.shared.link.lock_ignoring_poison() = Some(HandedLink(link));
        thread().added.lock_ignoring_poison().push(self.shared.clone());
        wake(self.shared.id);
    }

    /// Where the session's frames come from; the session tells this surface when one waits.
    pub fn sink(&self) -> Arc<dyn FrameSink> {
        self.shared.clone()
    }

    pub fn set_source(&self, source: FrameSource) {
        self.change(|inputs| inputs.source = Some(source));
    }

    pub fn set_theme(&self, theme: Theme) {
        self.change(|inputs| inputs.theme = Some(theme));
    }

    pub fn set_face(&self, face: Face) {
        self.change(|inputs| inputs.face = Some(face));
    }

    /// Lays out the layer at `geometry`; on the main thread, which owns the layer's place in the view.
    pub fn set_geometry(&self, geometry: Geometry) {
        let layer = &self.shared.layer.0;
        let pixels = geometry.pixels();
        objc2_quartz_core::CATransaction::begin();
        objc2_quartz_core::CATransaction::setDisableActions(true);
        layer.setFrame(geometry.frame);
        layer.setContentsScale(geometry.scale);
        if pixels.width >= 1.0 && pixels.height >= 1.0 && layer.drawableSize() != pixels {
            layer.setDrawableSize(pixels);
        }
        objc2_quartz_core::CATransaction::commit();
        self.change(|inputs| inputs.geometry = Some(geometry));
    }

    pub fn set_overlay(&self, overlay: OverlayState) {
        let same = self.shared.inputs().overlay == overlay;
        if !same {
            self.change(|inputs| inputs.overlay = overlay);
        }
    }

    /// Draws the latest frame again at the next display frame.
    pub fn redraw(&self) {
        self.change(|_| {});
    }

    /// Stops taking drawables for a hidden view while keeping its surface warm.
    pub fn set_visible(&self, visible: bool) {
        self.change(|inputs| inputs.hidden = !visible);
    }

    /// A key was pressed: the frame that next shows counts the time since for the bench (section 3 of the plan).
    pub fn key_pressed(&self) {
        let at = u64::try_from(epoch().elapsed().as_nanos()).unwrap_or(u64::MAX).max(1);
        self.shared.key_at.store(at, Ordering::Release);
    }

    /// The times from a key to the frame that showed after it, in microseconds, since this was asked last.
    pub fn take_latencies(&self) -> Vec<u32> {
        std::mem::take(&mut *self.shared.latencies.lock_ignoring_poison())
    }

    fn change(&self, f: impl FnOnce(&mut Inputs)) {
        {
            let mut inputs = self.shared.inputs();
            f(&mut inputs);
            inputs.dirty = true;
        }
        wake(self.shared.id);
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        self.shared.inputs().closed = true;
        wake(self.shared.id);
    }
}

/// What the render thread made and keeps, for the bench and the self-test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counters {
    /// Pictures of glyphs, line characters, text and underlines drawn into atlases so far.
    pub rasterized: u64,
    /// Atlases made so far, and those some surface still draws with.
    pub atlases: (u64, u64),
    /// Render pipelines compiled so far.
    pub pipelines: u64,
    /// Bytes of the textures and buffers the app's Metal device holds.
    pub gpu_bytes: usize,
    /// Pictures committed so far.
    pub presented: u64,
    /// Pictures of those whose line typed at the prompt lacked its colours or suggestion, as they were made for
    /// another cursor.
    pub stale: u64,
}

/// What the render thread made and keeps now.
pub fn counters() -> Counters {
    Counters {
        rasterized: crate::sprites::rasterized(),
        atlases: crate::atlases::counts(),
        pipelines: crate::gpu::pipelines_made(),
        gpu_bytes: crate::gpu::shared().map_or(0, |gpu| gpu.device().currentAllocatedSize()),
        presented: PRESENTED.load(Ordering::Relaxed),
        stale: STALE.load(Ordering::Relaxed),
    }
}

fn epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

/// The render thread as other threads reach it.
struct Thread {
    run_loop: Shareable<CFRetained<CFRunLoop>>,
    added: Mutex<Vec<Arc<Shared>>>,
    woken: Mutex<Vec<u64>>,
    answers: Mutex<Vec<Answer>>,
}

/// The render thread, started on first use.
fn thread() -> &'static Thread {
    static THREAD: OnceLock<Thread> = OnceLock::new();
    THREAD.get_or_init(|| {
        let (sender, receiver) = std::sync::mpsc::channel();
        let started = ide_core::thread::detach("ide-ui-terminal-render", move || {
            ide_core::priority::set_qos(ide_core::priority::Qos::UserInitiated);
            #[expect(clippy::expect_used, reason = "Core Foundation gives every thread a run loop")]
            let run_loop = CFRunLoop::current().expect("every thread has a run loop");
            let _ = sender.send(Shareable(run_loop));
            // A run loop without a source returns at once; the port keeps it waiting for display links and blocks.
            let port = objc2_foundation::NSMachPort::new();
            let current = NSRunLoop::currentRunLoop();
            // SAFETY: A port of this thread in the run loop's default mode, which keeps the loop alive.
            unsafe { current.addPort_forMode(&port, objc2_foundation::NSDefaultRunLoopMode) };
            loop {
                CFRunLoop::run();
            }
        });
        if let Err(unstarted) = started {
            ide_core::diag::report("starting the render thread", unstarted.error);
        }
        #[expect(clippy::expect_used, reason = "Core Foundation gives the main thread a run loop")]
        let run_loop = receiver
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap_or_else(|_| Shareable(CFRunLoop::main().expect("the main thread has a run loop")));
        Thread {
            run_loop,
            added: Mutex::new(Vec::new()),
            woken: Mutex::new(Vec::new()),
            answers: Mutex::new(Vec::new()),
        }
    })
}

/// Has the render thread look at surface `id` at once.
fn wake(id: u64) {
    let thread = thread();
    {
        let mut woken = thread.woken.lock_ignoring_poison();
        if woken.contains(&id) {
            return;
        }
        let needs_callback = woken.is_empty();
        woken.push(id);
        if !needs_callback {
            return;
        }
    }
    serve_soon(thread);
}

/// Takes the next drawable of `shared`'s layer on a thread of the system's pool, where waiting for it keeps nobody
/// else, and tells the render thread.
fn ask(shared: Arc<Shared>, number: u64) {
    let queue = DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(DispatchQoS::UserInitiated));
    queue.exec_async(move || {
        let drawable = ide_core::guarded(None, || {
            objc2::rc::autoreleasepool(|_| shared.layer.0.nextDrawable()).map(HandedDrawable)
        });
        let thread = thread();
        thread.answers.lock_ignoring_poison().push(Answer {
            id: shared.id,
            number,
            drawable,
        });
        serve_soon(thread);
    });
}

/// Has the render thread look at its queues at once.
fn serve_soon(thread: &Thread) {
    let block = RcBlock::new(|| ide_core::guarded((), serve_wakes));
    // SAFETY: The common modes are a constant of CoreFoundation; the block only touches the render thread's own state
    // and the shared queues, which are behind locks.
    unsafe {
        let modes = objc2_core_foundation::kCFRunLoopCommonModes;
        thread.run_loop.0.perform_block(modes.map(|m| m.as_ref()), Some(&block));
    }
    thread.run_loop.0.wake_up();
}

/// A surface on the render thread.
struct Surface {
    shared: Arc<Shared>,
    link: Retained<CADisplayLink>,
    atlas: Option<crate::atlases::Shared>,
    face: Option<Face>,
    theme: Option<Theme>,
    geometry: Option<Geometry>,
    overlay: OverlayState,
    source: Option<FrameSource>,
    frame: Option<Arc<Snapshot>>,
    /// The frame of the picture committed last.
    shown: Option<Arc<Snapshot>>,
    needs_draw: bool,
    idle: u32,
    /// When the display link last fired.
    last_beat: Option<Instant>,
    /// The new frame's wait for the main thread's overlay for it.
    held: Hold,
    drawables: Drawables<HandedDrawable, CGSize>,
    /// When a timer looks at the surface again should no drawable have come.
    look_at: Option<Instant>,
    lines: crate::lines::Lines,
    ring: crate::gpu::Ring,
    images: crate::images::ImageTextures,
    objects: crate::objects::ObjectLayer,
    surface: crate::surface_draw::SurfaceLayer,
}

thread_local! {
    static SURFACES: RefCell<HashMap<u64, Surface>> = RefCell::new(HashMap::new());
}

/// On the render thread: takes in new surfaces and starts the links of those that were woken.
fn serve_wakes() {
    let thread = thread();
    // An attachment queues its surface before its wake; draining in this order always sees that surface.
    let woken = std::mem::take(&mut *thread.woken.lock_ignoring_poison());
    let added: Vec<Arc<Shared>> = std::mem::take(&mut *thread.added.lock_ignoring_poison());
    for shared in added {
        let id = shared.id;
        let Some(link) = shared.link.lock_ignoring_poison().take().map(|link| link.0) else {
            continue;
        };
        // SAFETY: The render thread's own run loop in its common modes; the surface invalidates the link when it goes.
        unsafe { link.addToRunLoop_forMode(&NSRunLoop::currentRunLoop(), objc2_foundation::NSRunLoopCommonModes) };
        SURFACES.with(|surfaces| {
            surfaces.borrow_mut().insert(
                id,
                Surface {
                    shared,
                    link,
                    atlas: None,
                    face: None,
                    theme: None,
                    geometry: None,
                    overlay: OverlayState::default(),
                    source: None,
                    frame: None,
                    shown: None,
                    needs_draw: false,
                    idle: 0,
                    last_beat: None,
                    held: Hold::default(),
                    drawables: Drawables::default(),
                    look_at: None,
                    lines: crate::lines::Lines::default(),
                    ring: crate::gpu::Ring::default(),
                    images: crate::images::ImageTextures::default(),
                    objects: crate::objects::ObjectLayer::default(),
                    surface: crate::surface_draw::SurfaceLayer::default(),
                },
            );
        });
    }
    let answers = std::mem::take(&mut *thread.answers.lock_ignoring_poison());
    for Answer { id, number, drawable } in answers {
        with_surface(id, |surface| {
            !surface.drawables.answer(number, drawable, Instant::now()) || surface.tick()
        });
    }
    for id in woken {
        with_surface(id, Surface::wake_now);
    }
}

/// On the render thread: runs `f` with surface `id`, which goes when `f` says it does not live on.
fn with_surface(id: u64, f: impl FnOnce(&mut Surface) -> bool) {
    SURFACES.with(|surfaces| {
        let mut surfaces = surfaces.borrow_mut();
        if surfaces.get_mut(&id).is_some_and(|surface| !f(surface))
            && let Some(surface) = surfaces.remove(&id)
        {
            surface.link.invalidate();
        }
    });
}

impl Surface {
    /// Something changed: a surface that drew nothing in the last display frame draws now, so an echo that comes
    /// between two frames is committed at once and shows with the next (B1); a busy one waits for its link. Whether
    /// the surface lives on.
    fn wake_now(&mut self) -> bool {
        {
            let inputs = self.shared.inputs();
            if inputs.closed {
                return false;
            }
            if inputs.hidden {
                self.link.setPaused(true);
                self.drawables.let_go();
                return true;
            }
        }
        let silent = self.last_beat.is_none_or(|at| at.elapsed() > LINK_SILENT);
        let resting = self.link.isPaused() || self.idle > 0 || silent || self.held.waiting();
        if self.link.isPaused() {
            self.link.setPaused(false);
        }
        if !resting {
            return true;
        }
        self.tick()
    }

    /// A display frame, a frame between two or a drawable that came: takes what changed and, if anything did, draws
    /// it or asks for the drawable to do so; whether the surface lives on.
    fn tick(&mut self) -> bool {
        let dirty = {
            let mut inputs = self.shared.inputs();
            if inputs.closed {
                return false;
            }
            if inputs.hidden {
                self.link.setPaused(true);
                self.drawables.let_go();
                return true;
            }
            if let Some(source) = inputs.source.take() {
                self.frame = source.latest();
                self.source = Some(source);
            }
            if let Some(theme) = inputs.theme.take() {
                self.theme = Some(theme);
            }
            if let Some(face) = inputs.face.take() {
                self.face = Some(face);
                self.atlas = None;
            }
            if let Some(geometry) = inputs.geometry.take() {
                if self
                    .geometry
                    .is_none_or(|old| (old.scale - geometry.scale).abs() > f64::EPSILON)
                {
                    self.atlas = None;
                }
                self.geometry = Some(geometry);
            }
            self.overlay.clone_from(&inputs.overlay);
            std::mem::take(&mut inputs.dirty)
        };
        let fresh = self.source.as_ref().and_then(FrameSource::take);
        let arrived = fresh.is_some();
        if let Some(frame) = fresh {
            self.frame = Some(frame);
        }
        // Output that changes nothing, such as moving the cursor to where it is, makes a frame equal to the picture.
        let new_frame = (arrived || dirty || self.needs_draw) && self.shown != self.frame;
        self.needs_draw |= dirty || new_frame;
        if arrived && !self.needs_draw {
            // The link keeps its beat, at which the next frame is taken.
            self.idle = 0;
            return true;
        }
        if !self.needs_draw {
            self.idle += 1;
            if self.idle >= IDLE_FRAMES {
                self.link.setPaused(true);
            }
            return true;
        }
        let Some(geometry) = self.geometry.filter(|_| self.theme.is_some()) else {
            self.link.setPaused(true);
            return true;
        };
        self.idle = 0;
        let id = self.shared.id;
        // A drawable is held as briefly as can be, so one at hand is drawn into without waiting for the overlay.
        if new_frame
            && !self.drawables.ready()
            && self
                .held
                .waits(&self.overlay, self.frame.as_deref(), Instant::now(), || {
                    hold_over_later(id)
                })
        {
            return true;
        }
        match self.drawables.next(geometry.pixels(), Instant::now()) {
            Next::Draw(HandedDrawable(drawable)) => self.show(&drawable, new_frame),
            Next::Ask(number, after) => {
                ask(self.shared.clone(), number);
                self.look_after(after);
            }
            Next::Wait(after) => self.look_after(after),
        }
        true
    }

    /// Draws into `drawable` what waits to be, a `new_frame` of the session or something over the last.
    fn show(&mut self, drawable: &ProtocolObject<dyn CAMetalDrawable>, new_frame: bool) {
        static FIRST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        self.held = Hold::default();
        if !self.draw(drawable) {
            return;
        }
        ide_health::startup::mark_once(&FIRST, "first frame");
        self.needs_draw = false;
        PRESENTED.fetch_add(1, Ordering::Relaxed);
        if self
            .frame
            .as_deref()
            .is_some_and(|frame| overlay_behind(&self.overlay, frame))
        {
            STALE.fetch_add(1, Ordering::Relaxed);
        }
        if new_frame {
            self.note_latency();
        }
    }

    /// Has a timer look at the surface `after` this time, unless one does before.
    fn look_after(&mut self, after: std::time::Duration) {
        let now = Instant::now();
        let due = now + after;
        if self.look_at.is_none_or(|at| at <= now || at > due) {
            self.look_at = Some(due);
            look_later(self.shared.id, after);
        }
    }

    fn note_latency(&self) {
        let pressed = self.shared.key_at.swap(0, Ordering::AcqRel);
        if pressed == 0 {
            return;
        }
        let now = u64::try_from(epoch().elapsed().as_nanos()).unwrap_or(u64::MAX);
        let micros = u32::try_from(now.saturating_sub(pressed) / 1000).unwrap_or(u32::MAX);
        let mut kept = self.shared.latencies.lock_ignoring_poison();
        if kept.len() < KEPT_LATENCIES {
            kept.push(micros);
        }
    }

    /// The atlas of the surface's face and scale, shared with every other surface drawing with the same.
    fn atlas(&mut self, device: &ProtocolObject<dyn MTLDevice>, scale: f64) -> Option<crate::atlases::Shared> {
        if let Some(atlas) = &self.atlas {
            return Some(atlas.clone());
        }
        let face = self.face.clone().unwrap_or(Face {
            family: String::new(),
            size: 13.0,
            typography: Typography::default(),
        });
        let atlas = crate::atlases::shared(device, &face, scale)?;
        self.atlas = Some(atlas.clone());
        Some(atlas)
    }

    fn draw(&mut self, drawable: &ProtocolObject<dyn CAMetalDrawable>) -> bool {
        let _interval = ide_core::signpost::begin(ide_core::signpost::name!("terminal frame"));
        let (Some(theme), Some(geometry)) = (self.theme.clone(), self.geometry) else {
            return false;
        };
        let Some(gpu) = crate::gpu::shared() else { return false };
        let now = Instant::now();
        let Some(atlas) = self.atlas(gpu.device(), geometry.scale) else {
            return false;
        };
        let mut atlas = atlas.borrow_mut();
        let Atlas { fonts, sprites } = &mut *atlas;
        let bounds = CGRect::new(objc2_core_foundation::CGPoint::ZERO, geometry.frame.size);
        let quads = match self.frame.as_deref() {
            Some(screen) => {
                let drawn = overlay_of(&self.overlay);
                self.lines.quads(sprites, fonts, &theme, screen, &drawn, bounds)
            }
            None => {
                let paint = |canvas: &mut QuadCanvas| {
                    crate::render::Canvas::fill(canvas, theme.palette.background, 1.0, bounds);
                };
                crate::gpu::quads(sprites, fonts, &paint)
            }
        };
        let target = drawable.texture();
        let pixels = geometry.pixels();
        let screen = self.frame.clone();
        let images = screen.as_deref().filter(|screen| !screen.images.0.is_empty());
        let layers = match images {
            Some(screen) => {
                let placing = crate::images::placing(&fonts.metrics, geometry.scale, screen);
                self.images.layers(gpu.device(), &screen.images.0, placing)
            }
            None => crate::images::Layers::default(),
        };
        // In 3D the frame is drawn into a picture first, which then lies on the surface the camera looks at (F224).
        let camera = self
            .overlay
            .view
            .map(|view| view.0)
            .or_else(|| screen.as_deref().map(|screen| screen.camera.0))
            .filter(|camera| camera.kind != ide_terminal::ratty::CameraKind::Flat);
        let picture = camera.and_then(|_| self.surface.picture(gpu.device(), target.width(), target.height()));
        let drawn: &ProtocolObject<dyn MTLTexture> = picture.as_deref().unwrap_or(&target);
        let Some(buffer) = gpu.encode(
            drawn,
            pixels,
            &quads,
            sprites,
            (theme.palette.background, &layers),
            &mut self.ring,
        ) else {
            return false;
        };
        let objects = screen.as_deref().filter(|screen| !screen.objects.0.is_empty());
        if let Some(screen) = objects {
            let placing = crate::images::placing(&fonts.metrics, geometry.scale, screen);
            self.objects.encode(gpu, &buffer, drawn, screen, placing);
        }
        if let (Some(camera), Some(picture)) = (camera, &picture) {
            self.surface
                .encode(gpu, &buffer, (&target, picture), &camera, theme.palette.background);
        }
        let drawable: &ProtocolObject<dyn MTLDrawable> = ProtocolObject::from_ref(drawable);
        buffer.presentDrawable(drawable);
        buffer.commit();
        sprites.uploaded();
        self.shown.clone_from(&self.frame);
        let images_due = self.images.shown(images.is_some(), now);
        let objects_due = self.objects.shown(objects.is_some(), now);
        if self.surface.shown(camera.is_some(), now) || images_due || objects_due {
            release_later(self.shared.id);
        }
        self.sweep(now);
        true
    }

    /// Lets go of the textures and buffers of images, objects and the 3D view that frames went without for a while.
    fn sweep(&mut self, now: Instant) {
        self.images.sweep(now);
        self.objects.sweep(now);
        self.surface.sweep(now);
    }
}

/// A new frame's wait for the main thread, which hands over the colours and suggestion for its cursor right after it
/// heard of the frame, so the frame shows with them rather than without them for a display frame.
#[derive(Debug, Default, Clone, Copy)]
struct Hold {
    since: Option<Instant>,
}

impl Hold {
    /// Whether `frame` waits at `now`: while `overlay` was made for another cursor, at most `HOLD_MAX`; `arm` runs when
    /// a wait begins, to draw the frame once that passed.
    fn waits(&mut self, overlay: &OverlayState, frame: Option<&Snapshot>, now: Instant, arm: impl FnOnce()) -> bool {
        let since = match (frame.is_some_and(|frame| overlay_behind(overlay, frame)), self.since) {
            (false, _) => None,
            (true, Some(since)) => Some(since),
            (true, None) => {
                arm();
                Some(now)
            }
        };
        self.since = since.filter(|since| now.duration_since(*since) < HOLD_MAX);
        self.waiting()
    }

    fn waiting(&self) -> bool {
        self.since.is_some()
    }
}

/// Whether `overlay` colours or completes the line typed at the prompt for another cursor than `frame`'s; those parts
/// paint only at the cursor they were made for, so drawing `frame` with them shows the line without them.
fn overlay_behind(overlay: &OverlayState, frame: &Snapshot) -> bool {
    let cursor = frame.cursor.point;
    frame.display_offset == 0
        && (overlay.tint.as_ref().is_some_and(|tint| tint.cursor != cursor)
            || overlay.ghost.as_ref().is_some_and(|(point, _)| *point != cursor))
}

/// Draws surface `id`'s held frame once `HOLD_MAX` passed, should the main thread not have answered by then; on the
/// render thread.
fn hold_over_later(id: u64) {
    let block = RcBlock::new(move |_: NonNull<NSTimer>| {
        ide_core::guarded((), || {
            with_surface(id, |surface| !surface.held.waiting() || surface.tick());
        });
    });
    // SAFETY: The timer goes into the run loop of the render thread, which runs the block; the block touches only that
    // thread's surfaces, which no caller of the run loop holds borrowed.
    unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(HOLD_MAX.as_secs_f64(), false, &block) };
}

/// Looks at surface `id` again `after` this time if its picture still waits for a drawable by then, also where no display
/// link beats; on the render thread.
fn look_later(id: u64, after: std::time::Duration) {
    let block = RcBlock::new(move |_: NonNull<NSTimer>| {
        ide_core::guarded((), || {
            with_surface(id, |surface| {
                surface.look_at = None;
                !surface.drawables.waiting() || surface.tick()
            });
        });
    });
    // SAFETY: The timer goes into the run loop of the render thread, which runs the block; the block touches only that
    // thread's surfaces, which no caller of the run loop holds borrowed.
    unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(after.as_secs_f64(), false, &block) };
}

/// The overlay of `state` as the painter takes it.
fn overlay_of(state: &OverlayState) -> Overlay<'_> {
    Overlay {
        focused: state.focused,
        cursor_on: state.cursor_on,
        hide_cursor: state.hide_cursor,
        marked: &state.marked,
        ghost: state.ghost.as_ref().map(|(point, text)| (*point, text.as_str())),
        tint: state.tint.as_ref(),
        final_line: state.final_line.as_ref().map(|(line, text)| (*line, text.as_str())),
        flash: state.flash,
    }
}

/// Has surface `id` let go of what its frames stopped using once that went unused long enough, even when it draws
/// nothing until then; on the render thread.
fn release_later(id: u64) {
    let block = RcBlock::new(move |_: NonNull<NSTimer>| {
        ide_core::guarded((), || {
            SURFACES.with(|surfaces| {
                if let Some(surface) = surfaces.borrow_mut().get_mut(&id) {
                    surface.sweep(Instant::now());
                }
            });
        });
    });
    let after = crate::release::GRACE + std::time::Duration::from_millis(100);
    // SAFETY: The timer goes into the run loop of the render thread, which runs the block; the block touches only that
    // thread's surfaces, which no caller of the run loop holds borrowed.
    unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(after.as_secs_f64(), false, &block) };
}

/// Called on the render thread at each beat of the display link of surface `id`.
fn beat(id: u64) {
    with_surface(id, |surface| {
        surface.last_beat = Some(Instant::now());
        surface.tick()
    });
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `LinkTarget` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "TermRenderLinkTarget"]
    #[ivars = u64]
    struct LinkTarget;

    unsafe impl NSObjectProtocol for LinkTarget {}

    impl LinkTarget {
        #[unsafe(method(termRenderTick:))]
        fn tick(&self, _link: &CADisplayLink) {
            ide_core::guarded((), || beat(*self.ivars()));
        }
    }
);

impl LinkTarget {
    fn new(id: u64) -> Retained<LinkTarget> {
        let this = Self::alloc().set_ivars(id);
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }
}

#[cfg(test)]
#[path = "thread_tests.rs"]
mod tests;
