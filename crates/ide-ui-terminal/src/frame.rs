//! How a terminal view brings its screen up: a snapshot per frame of output, drawn with Core Graphics or on the GPU,
//! the blinking cursor, and the word to VoiceOver that the text changed.

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::sync::Arc;
use std::time::Instant;

use block2::RcBlock;
use ide_terminal::{Damage, Session, Snapshot};
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSAccessibilityValueChangedNotification, NSGraphicsContext, NSWindowOcclusionState};
use objc2_core_graphics::CGContext;
use objc2_foundation::{NSDate, NSObject, NSObjectProtocol, NSRect, NSRunLoop, NSTimer};
use objc2_quartz_core::CADisplayLink;
use splat_i18n::t;

use super::view::TerminalView;
use ide_ui_common::util::guarded;

/// How long after a redraw event the session may send the next: a frame at 120 Hz.
const REARM_AFTER: std::time::Duration = std::time::Duration::from_millis(8);
use crate::model::{self, Frame};
use ide_ui_terminal_render::constant;
use ide_ui_terminal_render::palette::Theme;
use ide_ui_terminal_render::render::{self, Overlay};

/// How long the cursor shows and hides while it blinks, in seconds.
const BLINK: f64 = 0.53;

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
    /// The session's redraw event is re-armed a display frame after the last one, not at once.
    rearm_pending: Cell<bool>,
    /// Takes the snapshots of output that came within a frame of the last, paused while none waits.
    link: RefCell<Option<Retained<CADisplayLink>>>,
    blink: RefCell<Option<Retained<NSTimer>>>,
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

    pub(crate) fn forget(&self) {
        self.shown.borrow_mut().take();
    }

    pub(crate) fn stop(&self) {
        self.stop_blinking();
        // The run loop keeps a link, and with it its target, until it is invalidated.
        if let Some(link) = self.link.borrow_mut().take() {
            link.invalidate();
        }
    }

    pub(crate) fn stop_blinking(&self) {
        if let Some(timer) = self.blink.borrow_mut().take() {
            timer.invalidate();
        }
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
            ivars.state.stale.set(true);
            return;
        }
        ivars.raw.suggest(view);
        let state = &ivars.state;
        let hidden = view.isHiddenOrHasHiddenAncestor() || !on_display(view);
        match state.frame(Instant::now(), hidden) {
            Frame::Stale | Frame::Pending => {}
            Frame::Now => self.refresh(view, state.stale.get()),
            Frame::After(_) => self.run_frames(view),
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

    pub(crate) fn pause_frames(&self) {
        if let Some(link) = self.link.borrow().as_ref() {
            link.setPaused(true);
        }
    }

    /// A frame of the display: takes the snapshot that waits, or pauses the link once none does.
    fn display_frame(&self, view: &TerminalView) {
        let state = &view.ivars().state;
        if !state.frame_pending.replace(false) {
            return self.pause_frames();
        }
        if view.isHiddenOrHasHiddenAncestor() {
            state.stale.set(true);
            return self.pause_frames();
        }
        self.refresh(view, state.stale.get());
    }

    /// Takes the snapshot that output out of sight left waiting, before the view draws a picture of itself.
    pub(crate) fn catch_up(&self, view: &TerminalView) {
        let ivars = view.ivars();
        if ivars.metal.supported() && !ivars.metal.has_renderer() {
            let snapshot = view.with_session(Session::snapshot).map(Arc::new);
            *self.shown.borrow_mut() = snapshot;
            return;
        }
        if ivars.state.stale.get() || ivars.state.frame_pending.get() {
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
        if self.take_latest_frame(view) && ivars.state.exited.get() {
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
        ivars.keys.end_typed();
        self.follow_frame(view);
    }

    fn rearm(&self, view: &TerminalView) {
        self.rearm_pending.set(false);
        view.with_session(Session::rearm);
        if self.take_latest_frame(view) {
            let ivars = view.ivars();
            ivars.raw.suggest_if_moved(view);
            if ivars.state.exited.get() {
                self.repaint(view);
            }
            self.follow_frame(view);
        }
    }

    fn follow_frame(&self, view: &TerminalView) {
        let ivars = view.ivars();
        self.update_blink(view);
        self.announce(view);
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
        view.ivars().state.stale.set(false);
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
            ivars.state.stale.set(true);
            return;
        }
        ivars.field.follow_screen(view);
        ivars.raw.suggest(view);
        let Some(screen) = view.with_session(Session::snapshot) else {
            view.setNeedsDisplay(true);
            return;
        };
        ivars.state.framed(Instant::now());
        ivars.keys.typed_taken();
        let m = view.metrics();
        let width = view.bounds().size.width;
        let previous = self.shown.borrow_mut().replace(Arc::new(screen));
        {
            let screen = self.shown.borrow();
            let Some(now) = screen.as_ref() else { return };
            let changed = match &now.damage {
                Damage::Lines(lines) if !all => Some(lines.iter().map(|line| line.line).collect()),
                _ => None,
            };
            match redrawn_lines(previous.as_deref(), now, changed) {
                Some(lines) => {
                    for line in lines {
                        view.setNeedsDisplayInRect(m.line_rect(line, width));
                    }
                }
                None => view.setNeedsDisplay(true),
            }
        }
        self.update_blink(view);
        self.announce(view);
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
        let bounds = view.bounds();
        CGContext::clip_to_rect(Some(&ctx), bounds);
        let dirty = render::intersect(dirty, bounds);
        let fonts = view.ivars().appearance.fonts(view);
        self.with_frame(view, |theme, screen, overlay| match screen {
            Some(screen) => render::draw(&ctx, &fonts, theme, screen, overlay, dirty),
            None => render::fill(&ctx, theme.palette.background, dirty),
        });
        view.ivars().keys.typed_drawn();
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
        let state = &ivars.state;
        let marked = ivars.keys.marked();
        let ghost = ivars.raw.ghost();
        let tint = ivars.raw.tint();
        let final_line = screen.and_then(|screen| ended_line(screen, state.exited.get()));
        let overlay = Overlay {
            focused: state.focused.get(),
            cursor_on: !state.cursor_off.get(),
            hide_cursor: view.in_copy_mode(),
            marked: &marked,
            ghost: ghost.as_ref().map(|ghost| (ghost.point, ghost.shown.as_str())),
            tint: tint.as_ref(),
            final_line,
            flash: state.flashing(Instant::now()),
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
        let state = &ivars.state;
        if !on_display(view) {
            return;
        }
        if state.size_waits.get() {
            ivars.grid.layout(view);
        }
        if ivars.metal.supported() {
            self.repaint(view);
        } else if state.stale.get() && !view.isHiddenOrHasHiddenAncestor() {
            self.refresh(view, true);
        } else if state.unpresented.get() {
            view.setNeedsDisplay(true);
        }
    }

    /// Starts or stops the cursor's blinking as the program asks while the view has the focus.
    pub(crate) fn update_blink(&self, view: &TerminalView) {
        let state = &view.ivars().state;
        let cursor_blinks = self
            .shown
            .borrow()
            .as_ref()
            .is_some_and(|screen| screen.cursor.blinking && screen.cursor.visible);
        let blinking = state.blinking(cursor_blinks);
        let mut timer = self.blink.borrow_mut();
        match (blinking, timer.is_some()) {
            (true, false) => {
                let view = Weak::from(view);
                let block = RcBlock::new(move |_: NonNull<NSTimer>| {
                    guarded((), || {
                        if let Some(view) = view.load() {
                            let off = &view.ivars().state.cursor_off;
                            off.set(!off.get());
                            view.ivars().screen.invalidate_cursor(&view);
                        }
                    });
                });
                // SAFETY: The block holds the view weakly; the main run loop fires the timer on the main thread.
                *timer = Some(unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(BLINK, true, &block) });
            }
            (false, true) => {
                if let Some(timer) = timer.take() {
                    timer.invalidate();
                }
                state.cursor_off.set(false);
            }
            _ => {}
        }
    }

    /// Shows the cursor at once after a key, and keeps it shown for a full blink.
    pub(crate) fn wake_cursor(&self, view: &TerminalView) {
        if view.ivars().state.cursor_off.replace(false) {
            self.invalidate_cursor(view);
        }
        if let Some(timer) = self.blink.borrow().as_ref() {
            timer.setFireDate(&NSDate::dateWithTimeIntervalSinceNow(BLINK));
        }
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

    /// Lets VoiceOver know the text changed, at most every half second.
    fn announce(&self, view: &TerminalView) {
        if !view.ivars().state.announce(Instant::now()) {
            return;
        }
        let element: &AnyObject = view;
        let changed = constant!(NSAccessibilityValueChangedNotification);
        // SAFETY: The element is this view and the name AppKit's value-changed notification.
        unsafe { objc2_app_kit::NSAccessibilityPostNotification(element, changed) };
    }
}

/// The lines to draw again as `previous` gives way to `now`, whose `changed` lines differ: those, the lines of both
/// cursors and those the selection changed on; none where the whole view draws again, as without changed lines or once
/// the screen changed its shape.
fn redrawn_lines(previous: Option<&Snapshot>, now: &Snapshot, changed: Option<Vec<usize>>) -> Option<Vec<usize>> {
    let changed = changed?;
    let before = previous.filter(|before| before.lines == now.lines && before.columns == now.columns)?;
    let selected = model::selection_lines(before.selection, now.selection);
    Some(
        changed
            .into_iter()
            .chain([before.cursor.point.line, now.cursor.point.line])
            .chain(selected)
            .collect(),
    )
}

/// The line written after the program ended and where, once it `exited`, unless the screen is scrolled back.
fn ended_line(screen: &Snapshot, exited: bool) -> Option<(usize, &'static str)> {
    (exited && screen.display_offset == 0).then(|| (model::final_line(screen), t("[Prozess beendet]")))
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
