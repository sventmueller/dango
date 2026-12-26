//! What a session and its reader thread share, and where a renderer takes the frames built from it.

use std::fs::File;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use ide_core::LockIgnoringPoison;
use polling::Poller;

use crate::event::Event;
use crate::frames::Publisher;
use crate::input::InputModes;
use crate::options::{Options, Size};
use crate::screen::Own;
use crate::screen_lock::FairMutex;
use crate::shown::Scroll;
use crate::snapshot::{Palette, Snapshot};
use crate::sys;

type Listener = Box<dyn Fn(Event) + Send + Sync>;

pub(crate) type ClipboardReply = Arc<dyn Fn(&str) -> String + Send + Sync>;

#[derive(Default)]
pub(crate) struct ViewUpdate {
    pub(crate) resize: Option<Size>,
    pub(crate) frame: bool,
    /// Lines to scroll the view through the history, towards older output where positive.
    pub(crate) scroll: i32,
}

/// Bytes for the program; `typed` by the user, which brings the view back to the live screen.
pub(crate) struct Input {
    pub(crate) bytes: Vec<u8>,
    pub(crate) typed: bool,
}

/// What the session and its reader thread share.
///
/// Lock order: `own` (its lease before its data) before `size`; every other mutex here, `publisher`'s included, is
/// taken while no other of them is held.
pub(crate) struct Shared {
    /// The screen, behind the lock the reader thread and the owner share.
    pub(crate) own: FairMutex<Own>,
    pub(crate) palette: Mutex<Palette>,
    pub(crate) size: Mutex<Size>,
    pub(crate) view_update: Mutex<ViewUpdate>,
    pub(crate) clipboard_reply: Mutex<Option<ClipboardReply>>,
    pub(crate) redraw_pending: AtomicBool,
    /// The input modes as of the last change to the screen, which keys and the mouse read without its lock.
    modes: AtomicU32,
    pub(crate) running: AtomicBool,
    pub(crate) closed: AtomicBool,
    /// The emulator answers the program's queries; off while an attached client's emulator answers them instead.
    pub(crate) answers: AtomicBool,
    pub(crate) tap: Option<crate::tap::Tap>,
    listener: Listener,
    pub(crate) publisher: Publisher,
}

impl Shared {
    pub(crate) fn new(terminal: ide_vt::Terminal, options: &Options, listener: Listener) -> Shared {
        Shared {
            own: FairMutex::new(Own::new(terminal)),
            palette: Mutex::new(options.palette.clone()),
            size: Mutex::new(options.size),
            view_update: Mutex::default(),
            clipboard_reply: Mutex::new(None),
            redraw_pending: AtomicBool::new(false),
            modes: AtomicU32::new(0),
            running: AtomicBool::new(true),
            closed: AtomicBool::new(false),
            answers: AtomicBool::new(true),
            tap: options.tap.clone(),
            listener,
            publisher: Publisher::default(),
        }
    }

    pub(crate) fn resize(&self, size: Size, master: &File) {
        let mut own = self.own.lock();
        own.resize(size.grid());
        own.terminal
            .set_cell_pixels(u32::from(size.cell_width), u32::from(size.cell_height));
        *self.size.lock_ignoring_poison() = size;
        drop(own);
        if let Err(error) = sys::set_window_size(master, &size.winsize()) {
            ide_core::diag::report("telling a terminal's program its size", error);
        }
    }

    /// Makes the input modes of `own`, the locked screen, those keys and the mouse read.
    pub(crate) fn publish_modes(&self, own: &Own) {
        self.modes.store(own.input_modes().to_bits(), Ordering::Release);
    }

    pub(crate) fn input_modes(&self) -> InputModes {
        InputModes::from_bits(self.modes.load(Ordering::Acquire))
    }

    /// Notes whether the terminal is on screen; whether it just came there, so that the reader has to look at the
    /// animations that stood still.
    pub(crate) fn set_on_screen(&self, visible: bool) -> bool {
        let mut own = self.own.lock();
        own.terminal.set_images_visible(visible);
        !std::mem::replace(&mut own.on_screen, visible) && visible
    }

    /// Scrolls through the history; whether the view moved.
    pub(crate) fn scroll(&self, scroll: Scroll) -> bool {
        let mut own = self.own.lock();
        let before = own.terminal.grid().display_offset();
        own.scroll(scroll);
        before != own.terminal.grid().display_offset()
    }

    /// Brings the view of the locked screen `own` back to the live screen; whether it was scrolled back.
    pub(crate) fn show_live_screen(&self, own: &mut Own) -> bool {
        let grid = own.terminal.grid_mut();
        let scrolled = grid.display_offset() != 0;
        grid.set_display_offset(0);
        scrolled
    }

    /// A frame of the screen as it is now, with its place in the order of the screen's states: the main thread and
    /// the reader thread both build frames, and the later state must win however their stores interleave.
    pub(crate) fn build_snapshot(&self) -> (Snapshot, u64) {
        let palette = self.palette.lock_ignoring_poison().clone();
        let mut own = self.own.lock();
        (own.snapshot(&palette), self.publisher.next_order())
    }

    /// Hands `event` to the owner unless the session was closed.
    pub(crate) fn emit(&self, event: Event) {
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.listener)(event)));
    }

    /// Output or a change of the screen's state: a new frame for the renderer, and a redraw for the owner unless one
    /// is already pending.
    pub(crate) fn wake(&self) {
        if self.publisher.changed() {
            self.publish();
        }
        self.redraw();
    }

    /// Builds a frame from the screen as it is now and tells the sink.
    pub(crate) fn publish(&self) {
        let Some(generation) = self.publisher.begin() else {
            return;
        };
        let (snapshot, order) = self.build_snapshot();
        if let Some(sink) = self.publisher.store(snapshot, order, generation) {
            sink.frame_ready();
        }
    }

    /// A redraw for the owner unless one is already pending, so its copy of the screen follows the newest frame.
    pub(crate) fn redraw(&self) {
        if !self.redraw_pending.swap(true, Ordering::AcqRel) {
            self.emit(Event::Redraw);
        }
    }
}

/// Where a renderer takes a session's frames from, on any thread.
#[derive(Clone)]
pub struct FrameSource {
    pub(crate) shared: Arc<Shared>,
    pub(crate) poller: Arc<Poller>,
    pub(crate) generation: u64,
}

impl FrameSource {
    /// The frame not taken yet, if any; asks the reader thread for the next one when output came after it.
    pub fn take(&self) -> Option<Arc<Snapshot>> {
        let (frame, waits) = self.shared.publisher.take(self.generation);
        if waits {
            let _ = self.poller.notify();
        }
        frame
    }

    /// The latest frame, taken or not, for drawing again what did not change.
    pub fn latest(&self) -> Option<Arc<Snapshot>> {
        self.shared.publisher.latest_for(self.generation)
    }
}

impl std::fmt::Debug for FrameSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrameSource").finish_non_exhaustive()
    }
}
