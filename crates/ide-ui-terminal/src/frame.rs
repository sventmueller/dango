//! How a terminal view brings its screen up: a snapshot per frame of output, drawn with Core Graphics or on the GPU,
//! and the blinking cursor.

mod blink;
mod model;

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::time::Instant;

use ide_terminal::{Session, Snapshot};
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSGraphicsContext, NSWindowOcclusionState};
use objc2_core_graphics::CGContext;
use objc2_foundation::{NSObject, NSObjectProtocol, NSRect, NSRunLoop};
use objc2_quartz_core::CADisplayLink;
use splat_i18n::t;

use self::blink::Blink;
use self::model::{Frame, Frames, blinks, final_line, redrawn_lines};
use super::view::TerminalView;
use ide_ui_common::util::{FlagGuard, guarded};
use ide_ui_terminal_render::constant;
use ide_ui_terminal_render::palette::Theme;
use ide_ui_terminal_render::render::{self, Overlay};

/// How long after a redraw event the session may send the next: a frame at 120 Hz.
const REARM_AFTER: std::time::Duration = std::time::Duration::from_millis(8);

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `FrameTarget` does not implement Drop.
    /// The target of a terminal view's display link, which finds the view by its id so the link does not retain it.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDETerminalFrameTarget"]
    #[ivars = u64]
    struct FrameTarget;

    unsafe impl NSObjectProtocol for FrameTarget {}

    impl FrameTarget {
        #[unsafe(method(ideTerminalFrame:))]
        fn frame(&self, _link: &CADisplayLink) {
            guarded((), || {
                if let Some(view) = super::find(*self.ivars()) {
                    view.ivars().screen.display_frame(&view);
                }
            });
        }
    }
);

impl FrameTarget {
    fn new(mtm: MainThreadMarker, id: u64) -> Retained<FrameTarget> {
        let this = Self::alloc(mtm).set_ivars(id);
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }
}

/// The frame a terminal view shows, and what brings up the next one and blinks its cursor.
#[derive(Default)]
pub(crate) struct Screen {
    /// The frame the view reads what it shows from, such as links and VoiceOver's text.
    shown: RefCell<Option<Arc<Snapshot>>>,
    frames: Frames,
    /// The session's redraw event is re-armed a display frame after the last one, not at once.
    rearm_pending: Cell<bool>,
    /// Takes the snapshots of output that came within a frame of the last, paused while none waits.
    link: RefCell<Option<Retained<CADisplayLink>>>,
    blink: Blink,
    /// The view is drawing a picture of itself, which only Core Graphics can.
    picturing: Cell<bool>,
}

/// Whether some part of `view`'s window shows on screen; the display link does not fire while none does.
fn on_display(view: &TerminalView) -> bool {
    view.window()
        .is_some_and(|window| window.occlusionState().contains(NSWindowOcclusionState::Visible))
}

impl Screen {
    pub(crate) fn snapshot(&self) -> Option<Arc<Snapshot>> {
        self.shown.borrow().clone()
    }

    /// Lets go of the frame, as the view parks its renderer; it takes a new one once it shows again.
    pub(crate) fn forget(&self) {
        self.shown.borrow_mut().take();
        self.frames.fall_behind();
    }

    /// The view draws a picture of itself with Core Graphics until the guard drops.
    pub(crate) fn picture(&self) -> FlagGuard<'_> {
        FlagGuard::raise(&self.picturing)
    }

    pub(crate) fn picturing(&self) -> bool {
        self.picturing.get()
    }

    pub(crate) fn stop(&self) {
        self.blink.stop();
        // The run loop keeps a link, and with it its target, until it is invalidated.
        if let Some(link) = self.link.borrow_mut().take() {
            link.invalidate();
        }
    }

    /// The view left its window, where nothing of it shows.
    pub(crate) fn left_window(&self) {
        self.blink.stop();
        self.pause_frames();
    }

    /// Output arrived; a new snapshot follows at once or with the display's next frame, unless the view is out of
    /// sight.
    pub(crate) fn redraw_requested(&self, view: &TerminalView) {
        let ivars = view.ivars();
        let metal = &ivars.metal;
        if metal.has_renderer() {
            if metal.warm_out_of_view() {
                return metal.miss_frame();
            }
            return self.frame_published(view);
        }
        if metal.supported() {
            // A view created in a window not yet on screen hears of no notification once it shows, as in a native tab
            // the app selects itself; it looks again when its program writes.
            metal.update_surface_visibility(view);
            if metal.has_renderer() {
                return self.frame_published(view);
            }
            ivars.raw.suggest(view);
            self.frames.fall_behind();
            return;
        }
        ivars.raw.suggest(view);
        let hidden = view.isHiddenOrHasHiddenAncestor() || !on_display(view);
        match self.frames.ask(Instant::now(), hidden) {
            Frame::Stale | Frame::Pending => {}
            Frame::Now => self.refresh(view, self.frames.is_stale()),
            Frame::Next => self.run_frames(view),
        }
    }

    fn run_frames(&self, view: &TerminalView) {
        let mut link = self.link.borrow_mut();
        let link = link.get_or_insert_with(|| {
            let target = FrameTarget::new(view.mtm(), view.id());
            // SAFETY: `ideTerminalFrame:` takes the link as its one argument; the target holds only the view's id, and
            // the view invalidates the link when it goes.
            let link = unsafe { view.displayLinkWithTarget_selector(&target, sel!(ideTerminalFrame:)) };
            let modes = constant!(objc2_foundation::NSRunLoopCommonModes);
            // SAFETY: The main run loop in its common modes, so output still shows while the user drags a size.
            unsafe { link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), modes) };
            link
        });
        if link.isPaused() {
            link.setPaused(false);
        }
    }

    fn pause_frames(&self) {
        if let Some(link) = self.link.borrow().as_ref() {
            link.setPaused(true);
        }
    }

    /// A frame of the display: takes the snapshot that waits, or pauses the link once none does.
    fn display_frame(&self, view: &TerminalView) {
        if !self.frames.display(view.isHiddenOrHasHiddenAncestor()) {
            return self.pause_frames();
        }
        self.refresh(view, self.frames.is_stale());
    }

    /// Takes the snapshot that output out of sight left waiting, before the view draws a picture of itself.
    pub(crate) fn catch_up(&self, view: &TerminalView) {
        let ivars = view.ivars();
        if ivars.metal.supported() && !ivars.metal.has_renderer() {
            let snapshot = view.with_session(Session::snapshot).map(Arc::new);
            *self.shown.borrow_mut() = snapshot;
            return;
        }
        if self.frames.waits() {
            self.refresh(view, true);
        }
    }

    /// Publishes mouse-driven viewport changes without building a snapshot in the event handler.
    pub(crate) fn refresh_interactive(&self, view: &TerminalView) {
        if !view.with_session(Session::request_frame).unwrap_or(false) {
            self.refresh(view, true);
        }
    }

    /// The reader thread published a frame, which the render thread draws on its own (E5): the view keeps it for
    /// what it reads of the screen, such as links and VoiceOver, and follows the cursor's blinking.
    pub(crate) fn frame_published(&self, view: &TerminalView) {
        let ivars = view.ivars();
        #[cfg(feature = "selftest")]
        ivars.metal.count_taken();
        if self.take_latest_frame(view) && ivars.process.exited() {
            self.repaint(view);
        }
        ivars.field.follow_screen(view);
        ivars.raw.suggest(view);
        // Re-armed a display frame later rather than at once, so the reader thread wakes the main thread at most that
        // often while output streams; the frame is taken again then, so the last one is never missed.
        if !self.rearm_pending.replace(true) {
            let id = view.id();
            ide_core::main_after(REARM_AFTER, move || {
                if let Some(view) = crate::host::find(id) {
                    view.ivars().screen.rearm(&view);
                }
            });
        }
        ivars.latency.frame_published();
        self.follow_frame(view);
    }

    fn rearm(&self, view: &TerminalView) {
        self.rearm_pending.set(false);
        view.with_session(Session::rearm);
        if self.take_latest_frame(view) {
            let ivars = view.ivars();
            ivars.raw.suggest_if_moved(view);
            if ivars.process.exited() {
                self.repaint(view);
            }
            self.follow_frame(view);
        }
    }

    fn follow_frame(&self, view: &TerminalView) {
        let ivars = view.ivars();
        self.update_blink(view);
        ivars.voice.announce(view);
        ivars.scroller.update(view);
        ivars.copy.output(view);
        ivars.blocks.follow(view);
    }

    /// Keeps the session's latest frame for what the view reads of the screen; whether it was new.
    fn take_latest_frame(&self, view: &TerminalView) -> bool {
        let Some(Some(frame)) = view.with_session(Session::latest) else {
            return false;
        };
        let mut shown = self.shown.borrow_mut();
        let new = shown.as_ref().is_none_or(|old| !Arc::ptr_eq(old, &frame));
        *shown = Some(frame);
        self.frames.up_to_date();
        new
    }

    /// Draws again what lies over the frame, after the focus, the cursor's blinking, composed text, the bell or the
    /// program's end changed it.
    pub(crate) fn repaint(&self, view: &TerminalView) {
        let metal = &view.ivars().metal;
        if metal.has_renderer() {
            let overlay = self.overlay_state(view);
            metal.with_renderer(|renderer| renderer.set_overlay(overlay));
        } else if !metal.supported() {
            view.setNeedsDisplay(true);
        }
    }

    /// What lies over the frame now, for the render thread.
    fn overlay_state(&self, view: &TerminalView) -> ide_ui_terminal_render::thread::OverlayState {
        let mut state = ide_ui_terminal_render::thread::OverlayState::default();
        self.with_frame(view, |_, _, overlay| {
            state = overlay_state_of(overlay, view.ivars().view3d.camera());
        });
        state
    }

    /// Takes a snapshot of the screen and marks the lines that changed for drawing; `all` marks every line. With the
    /// render thread, the reader thread's frame is built anew instead, as the owner scrolled, selected or resized.
    pub(crate) fn refresh(&self, view: &TerminalView, all: bool) {
        let ivars = view.ivars();
        if ivars.metal.has_renderer() {
            view.with_session(Session::republish);
            self.frame_published(view);
            self.repaint(view);
            return;
        }
        if ivars.metal.supported() {
            self.frames.fall_behind();
            return;
        }
        ivars.field.follow_screen(view);
        ivars.raw.suggest(view);
        let Some(screen) = view.with_session(Session::snapshot) else {
            view.setNeedsDisplay(true);
            return;
        };
        self.frames.taken(Instant::now());
        ivars.latency.frame_taken();
        let m = view.metrics();
        let width = view.bounds().size.width;
        let previous = self.shown.borrow_mut().replace(Arc::new(screen));
        {
            let screen = self.shown.borrow();
            let Some(now) = screen.as_ref() else { return };
            let changed = previous
                .as_deref()
                .filter(|_| !all && !overlay_leaves_its_line(view))
                .and_then(|before| now.changed_lines(before));
            match redrawn_lines(previous.as_deref(), now, changed) {
                Some(lines) => {
                    for line in lines {
                        // A line's glyphs may reach into the lines next to it.
                        let mut rect = m.line_rect(line, width);
                        rect.origin.y -= m.cell_height;
                        rect.size.height += 2.0 * m.cell_height;
                        view.setNeedsDisplayInRect(rect);
                    }
                }
                None => view.setNeedsDisplay(true),
            }
        }
        self.update_blink(view);
        ivars.voice.announce(view);
        ivars.scroller.update(view);
        ivars.blocks.follow(view);
    }

    /// Draws with Core Graphics, where there is no GPU and for pictures of the view.
    pub(crate) fn draw(&self, view: &TerminalView, dirty: NSRect) {
        let _interval = ide_core::signpost::begin(ide_core::signpost::name!("terminal frame"));
        let Some(context) = NSGraphicsContext::currentContext() else {
            return;
        };
        let ctx = context.CGContext();
        // Drawing the window into a bitmap passes a rectangle beyond the view and does not clip to it.
        let dirty = render::intersect(dirty, view.bounds());
        CGContext::clip_to_rect(Some(&ctx), dirty);
        let fonts = view.ivars().appearance.fonts(view);
        self.with_frame(view, |theme, screen, overlay| match screen {
            Some(screen) => render::draw(&ctx, &fonts, theme, screen, overlay, dirty),
            None => render::fill(&ctx, theme.palette.background, dirty),
        });
        view.ivars().latency.frame_drawn();
    }

    /// Runs `f` with what a frame shows: the colours, the screen once the session has started, and what lies over it.
    fn with_frame(&self, view: &TerminalView, f: impl FnOnce(&Theme, Option<&Snapshot>, &Overlay)) {
        let ivars = view.ivars();
        let theme = ivars.appearance.theme();
        let kept = self.shown.borrow();
        // Core Graphics reads the camera from the snapshot, so the window's goes into a copy of it.
        let shown = ivars.view3d.camera().zip(kept.as_deref()).map(|(camera, screen)| {
            let mut shown = screen.clone();
            shown.camera = ide_terminal::snapshot::Viewpoint(camera);
            shown
        });
        let screen = shown.as_ref().or(kept.as_deref());
        let marked = ivars.keys.marked();
        let ghost = ivars.raw.ghost();
        let tint = ivars.raw.tint();
        let final_line = screen.and_then(|screen| ended_line(screen, ivars.process.exited()));
        let overlay = Overlay {
            focused: ivars.presence.focused(),
            cursor_on: self.blink.shows(),
            hide_cursor: view.in_copy_mode(),
            marked: &marked,
            ghost: ghost.as_ref().map(|ghost| (ghost.point, ghost.shown.as_str())),
            tint: tint.as_ref(),
            final_line,
            flash: ivars.bell.flashing(Instant::now()),
        };
        f(&theme, screen, &overlay);
    }

    /// The render thread's layer follows a change of size or scale, which Core Graphics drawing gets from AppKit.
    pub(crate) fn redraw_layer(&self, view: &TerminalView) {
        let metal = &view.ivars().metal;
        if metal.has_renderer() {
            let geometry = ide_ui_terminal_render::thread::Geometry {
                frame: view.bounds(),
                scale: view.window().map_or(2.0, |window| window.backingScaleFactor()),
            };
            metal.with_renderer(|renderer| renderer.set_geometry(geometry));
            let _ = view.ivars().appearance.fonts(view);
        }
    }

    /// Draws what arrived while the window was hidden behind others, once some of it shows again.
    pub(crate) fn occlusion_changed(&self, view: &TerminalView) {
        let ivars = view.ivars();
        ivars.metal.update_surface_visibility(view);
        if !on_display(view) {
            return;
        }
        ivars.grid.take_waiting(view);
        if ivars.metal.supported() {
            self.repaint(view);
        } else if self.frames.is_stale() && !view.isHiddenOrHasHiddenAncestor() {
            self.refresh(view, true);
        }
    }

    /// Draws with Core Graphics what arrived while the view was hidden, now that it shows again.
    pub(crate) fn unhidden(&self, view: &TerminalView) {
        if !view.ivars().metal.supported() && self.frames.is_stale() {
            self.refresh(view, true);
        }
    }

    /// Starts or stops the cursor's blinking as the program asks while the view has the focus.
    pub(crate) fn update_blink(&self, view: &TerminalView) {
        let ivars = view.ivars();
        let blinking = blinks(
            self.shown.borrow().as_deref(),
            ivars.presence.focused(),
            ivars.process.exited(),
        );
        self.blink.follow(blinking, || {
            let view = Weak::from(view);
            Box::new(move || {
                if let Some(view) = view.load() {
                    let screen = &view.ivars().screen;
                    screen.blink.turn();
                    screen.invalidate_cursor(&view);
                }
            })
        });
    }

    /// Shows the cursor from the next drawing on, wherever its blinking was.
    pub(crate) fn show_cursor(&self) {
        self.blink.show();
    }

    /// Shows the cursor at once after a key, and keeps it shown for a full blink.
    pub(crate) fn wake_cursor(&self, view: &TerminalView) {
        if self.blink.show() {
            self.invalidate_cursor(view);
        }
        self.blink.hold();
    }

    pub(crate) fn invalidate_cursor(&self, view: &TerminalView) {
        if view.ivars().metal.supported() {
            return self.repaint(view);
        }
        let line = self.shown.borrow().as_ref().map(|screen| screen.cursor.point.line);
        if let Some(line) = line {
            let width = view.bounds().size.width;
            view.setNeedsDisplayInRect(view.metrics().line_rect(line, width));
        }
    }
}

/// Whether something lies over the frame that a changed line may move or take away on lines other than the cursor's.
fn overlay_leaves_its_line(view: &TerminalView) -> bool {
    let ivars = view.ivars();
    ivars.raw.tint().is_some()
        || ivars.raw.ghost().is_some()
        || ivars.process.exited()
        || ivars.view3d.camera().is_some()
}

/// The line written after the program ended and where, once it `exited`, unless the screen is scrolled back.
fn ended_line(screen: &Snapshot, exited: bool) -> Option<(usize, &'static str)> {
    (exited && screen.display_offset == 0).then(|| (final_line(screen), t("[Prozess beendet]")))
}

/// What lies over the frame as the render thread keeps it, with the window's `camera` where it overrides the program's.
fn overlay_state_of(
    overlay: &Overlay,
    camera: Option<ide_terminal::ratty::Camera>,
) -> ide_ui_terminal_render::thread::OverlayState {
    ide_ui_terminal_render::thread::OverlayState {
        focused: overlay.focused,
        cursor_on: overlay.cursor_on,
        hide_cursor: overlay.hide_cursor,
        marked: overlay.marked.to_string(),
        ghost: overlay.ghost.map(|(point, text)| (point, text.to_string())),
        tint: overlay.tint.cloned(),
        final_line: overlay.final_line.map(|(line, text)| (line, text.to_string())),
        flash: overlay.flash,
        view: camera.map(ide_terminal::snapshot::Viewpoint),
    }
}

impl TerminalView {
    /// Takes a new snapshot and draws it, after the app scrolled the session.
    pub fn refresh_now(&self) {
        self.ivars().screen.refresh(self, true);
    }

    /// The app brought the view's window or tab to the front in a way AppKit tells no observer of, as selecting one of
    /// its own native tabs does: the view draws again if it is in front now.
    pub fn shown(&self) {
        self.ivars().screen.occlusion_changed(self);
    }
}

#[cfg(test)]
mod tests;
