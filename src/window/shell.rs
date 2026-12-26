//! The windows as the app context holds them, with what they share, and the ways to the context: by the app delegate for
//! code that has none at hand, by [`Back`] for work that carries it.

use std::cell::OnceCell;
use std::path::Path;
use std::rc::Rc;

use ide_ui_common::registry::{Registry, Serial};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::NSApplication;
use objc2_foundation::NSObjectProtocol;

use super::beyond::Beyond;
use super::{AgentChoicesCache, HierarchyPanels, NewTabMenu, SearchPanels, WindowController, workspaces};

pub(crate) type AppContext = crate::context::AppContext<Shell>;

pub(crate) type Back = crate::context::Back<Shell>;

/// The open windows, with what they share.
#[derive(Default)]
pub(crate) struct Shell {
    windows: Registry<Retained<WindowController>>,
    /// Numbers the windows in the order they took the keyboard.
    uses: Serial,
    workspaces: workspaces::Groups,
    new_tab_menu: NewTabMenu,
    agent_choices: AgentChoicesCache,
    search_panels: SearchPanels,
    hierarchy_panels: HierarchyPanels,
    beyond: OnceCell<Beyond>,
}

impl AppContext {
    /// The context of the running app, for code that reaches the main thread without one at hand, such as an answer
    /// from a worker thread, which carries only ids.
    #[expect(
        clippy::expect_used,
        reason = "the app delegate exists from launch on, before anything asks for the app context"
    )]
    pub(crate) fn get(mtm: MainThreadMarker) -> Rc<AppContext> {
        Self::of_delegate(mtm).expect("the app delegate exists before anything asks for the app context")
    }

    fn of_delegate(mtm: MainThreadMarker) -> Option<Rc<AppContext>> {
        let delegate = NSApplication::sharedApplication(mtm).delegate()?;
        let object: &AnyObject = delegate.as_ref();
        object.downcast_ref::<ContextHolder>()?.context()
    }

    pub(crate) fn windows(&self) -> &Registry<Retained<WindowController>> {
        &self.shell().windows
    }

    /// The number of a window that takes the keyboard now, higher than that of any before.
    pub(super) fn next_use(&self) -> u64 {
        self.shell().uses.next()
    }

    pub(crate) fn workspaces(&self) -> &workspaces::Groups {
        &self.shell().workspaces
    }

    pub(crate) fn new_tab_menu(&self) -> &NewTabMenu {
        &self.shell().new_tab_menu
    }

    pub(crate) fn agent_choices(&self) -> &AgentChoicesCache {
        &self.shell().agent_choices
    }

    pub(crate) fn search_panels(&self) -> &SearchPanels {
        &self.shell().search_panels
    }

    /// Lets the windows ask `beyond` from now on, once, as the app starts.
    pub(crate) fn install_beyond(&self, beyond: Beyond) {
        let _ = self.shell().beyond.set(beyond);
    }

    /// What the windows ask of the parts of the app above them.
    #[expect(clippy::expect_used, reason = "the launch installs it before the first window opens")]
    pub(crate) fn beyond(&self) -> Beyond {
        *self
            .shell()
            .beyond
            .get()
            .expect("the launch installed what the windows ask")
    }

    pub(crate) fn hierarchy_panels(&self) -> &HierarchyPanels {
        &self.shell().hierarchy_panels
    }
}

impl crate::trust::HearsTrust for Shell {
    fn trust_changed(cx: &Rc<AppContext>, folder: &Path) {
        super::trust_changed(cx, folder);
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `ContextHolder` does not implement Drop.
    /// What of the app delegate the lookup of the context knows: that it holds one.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEContextHolder"]
    #[ivars = OnceCell<Rc<AppContext>>]
    pub(crate) struct ContextHolder;

    unsafe impl NSObjectProtocol for ContextHolder {}

    impl ContextHolder {
        #[unsafe(method_id(init))]
        fn init(this: Allocated<Self>) -> Retained<Self> {
            let this = this.set_ivars(OnceCell::new());
            // SAFETY: NSObject's initializer, called once on the newly allocated object.
            unsafe { msg_send![super(this), init] }
        }
    }
);

impl ContextHolder {
    /// Holds `context` from now on, unless it holds one already.
    pub(crate) fn hold(&self, context: Rc<AppContext>) {
        let _ = self.ivars().set(context);
    }

    pub(crate) fn context(&self) -> Option<Rc<AppContext>> {
        self.ivars().get().cloned()
    }
}

/// `AppContext::get` from code that runs on the main thread but holds no marker for it.
#[expect(
    clippy::expect_used,
    reason = "callers run on the main thread, where the app context lives"
)]
pub(crate) fn app() -> Rc<AppContext> {
    AppContext::get(MainThreadMarker::new().expect("the app context lives on the main thread"))
}

/// The app context unless the app has none (yet), for code such as `Drop` that must not fail.
pub(crate) fn try_app() -> Option<Rc<AppContext>> {
    AppContext::of_delegate(MainThreadMarker::new()?)
}
