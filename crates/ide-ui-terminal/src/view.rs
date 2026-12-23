//! The terminal view as its parts know it: the class with everything they keep in its ivars. What AppKit asks of it is
//! answered by its subclass in `wired`, which is what every view is.

use std::ffi::c_void;
use std::path::PathBuf;

use ide_terminal::Session;
use ide_ui_common::util::guarded;
use ide_ui_common::workspace_host::WindowId;
use objc2::rc::{Allocated, Retained};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::NSView;
use objc2_foundation::{NSObjectProtocol, NSRect};

use crate::held::appearance::Appearance;
use crate::held::bell::Bell;
use crate::held::blocks::Blocks;
use crate::held::completer::Completer;
use crate::held::copy::CopyState;
use crate::held::field::FieldPart;
use crate::held::grid::Grid;
use crate::held::input::KeyState;
use crate::held::input::latency::Latency;
use crate::held::menu::CompletionMenu;
use crate::held::metal::Metal;
use crate::held::mouse::MouseState;
use crate::held::notice::Notice;
use crate::held::pane::Pane;
use crate::held::presence::Presence;
use crate::held::process::Process;
use crate::held::raw::RawPrompt;
use crate::held::screen::Screen;
use crate::held::scroller::Scroller;
use crate::held::search::Search;
use crate::held::view3d::View3d;
use crate::held::voice::Voice;

/// What a terminal view keeps: the parts it is made of, each of which owns its state.
pub struct Ivars {
    id: u64,
    /// The id of the window the view's tab is in.
    window: WindowId,
    pub(crate) process: Process,
    pub(crate) presence: Presence,
    pub(crate) appearance: Appearance,
    pub(crate) screen: Screen,
    pub(crate) voice: Voice,
    pub(crate) bell: Bell,
    pub(crate) metal: Metal,
    pub(crate) grid: Grid,
    pub(crate) keys: KeyState,
    pub(crate) latency: Latency,
    pub(crate) mouse: MouseState,
    pub(crate) pane: Pane,
    pub(crate) notice: Notice,
    pub(crate) search: Search,
    pub(crate) field: FieldPart,
    pub(crate) completer: Completer,
    pub(crate) menu: CompletionMenu,
    pub(crate) raw: RawPrompt,
    pub(crate) copy: CopyState,
    pub(crate) blocks: Blocks,
    pub(crate) scroller: Scroller,
    pub(crate) view3d: View3d,
}

impl Ivars {
    /// What view `id` in window `window` keeps before its program starts in `cwd`: text of `size` points, and the input
    /// field on or off as `field` says.
    fn new(id: u64, window: WindowId, cwd: PathBuf, size: f64, field: bool) -> Ivars {
        Ivars {
            id,
            window,
            process: Process::new(cwd),
            presence: Presence::default(),
            appearance: Appearance::new(size),
            screen: Screen::default(),
            voice: Voice::default(),
            bell: Bell::default(),
            metal: Metal::new(),
            grid: Grid::default(),
            keys: KeyState::default(),
            latency: Latency::default(),
            mouse: MouseState::default(),
            pane: Pane::default(),
            notice: Notice::default(),
            search: Search::default(),
            field: FieldPart::new(field),
            completer: Completer::default(),
            menu: CompletionMenu::default(),
            raw: RawPrompt::default(),
            copy: CopyState::default(),
            blocks: Blocks::default(),
            scroller: Scroller::default(),
            view3d: View3d::default(),
        }
    }

    /// The ivars as the argument of the view's initializer, which takes them over.
    pub(crate) fn into_argument(id: u64, window: WindowId, cwd: PathBuf, size: f64, field: bool) -> *mut c_void {
        Box::into_raw(Box::new(Ivars::new(id, window, cwd, size, field))).cast()
    }
}

impl Drop for Ivars {
    fn drop(&mut self) {
        self.screen.stop();
        self.presence.stop();
        self.mouse.stop();
    }
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `TerminalView` does not implement Drop; its ivars do, and
    // objc2 drops them when the view is deallocated.
    /// A session's view, which draws its screen and hands the session keys, mouse, pastes and drops.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TermSessionViewBase"]
    #[ivars = Ivars]
    pub struct TerminalView;

    unsafe impl NSObjectProtocol for TerminalView {}

    impl TerminalView {
        #[unsafe(method_id(initTermWithIvars:))]
        fn init_with(this: Allocated<Self>, ivars: *mut c_void) -> Option<Retained<Self>> {
            guarded(None, || Some(Self::init(this, ivars)))
        }
    }
);

impl TerminalView {
    /// The view with `ivars`, those of [`Ivars::into_argument`], which it takes over.
    fn init(this: Allocated<Self>, ivars: *mut c_void) -> Retained<Self> {
        // SAFETY: The pointer is boxed `Ivars` that `Ivars::into_argument` gave away, for this call alone.
        let ivars = unsafe { Box::from_raw(ivars.cast::<Ivars>()) };
        let this = this.set_ivars(*ivars);
        // SAFETY: NSView's designated initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }

    /// The number the app's registry of terminal views keeps the view under.
    pub fn id(&self) -> u64 {
        self.ivars().id
    }

    /// The id of the window the view's tab is in.
    pub fn window_id(&self) -> WindowId {
        self.ivars().window
    }

    /// The working directory the shell last reported, else the one it started in.
    pub fn cwd(&self) -> PathBuf {
        self.ivars().process.cwd()
    }

    /// The size the text is drawn at, in points.
    pub fn font_size(&self) -> f64 {
        self.ivars().appearance.size()
    }

    /// Runs `f` with the session once it has started.
    pub fn with_session<R>(&self, f: impl FnOnce(&Session) -> R) -> Option<R> {
        self.ivars().process.with(f)
    }
}
