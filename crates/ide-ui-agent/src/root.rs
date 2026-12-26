//! The view the window shows as an agent tab: its background, clicks that no control took, and the end of the tab as
//! its view leaves the window.

use std::cell::Cell;
use std::rc::{Rc, Weak};

use ide_ui_common::ground;
use ide_ui_common::util::{FlagGuard, guarded, main_soon};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSBitmapImageRep, NSEvent, NSView};
use objc2_foundation::{NSObjectProtocol, NSRect};

use crate::AgentKey;

pub(crate) struct RootIvars {
    key: AgentKey,
    agents: Weak<crate::State>,
    /// A picture of the view is being taken, which draws it instead of showing its layer's colour.
    picturing: Cell<bool>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `AgentRoot` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAgentRoot"]
    #[ivars = RootIvars]
    pub(crate) struct AgentRoot;

    unsafe impl NSObjectProtocol for AgentRoot {}

    impl AgentRoot {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            guarded((), || {
                ground::document().setFill();
                objc2_app_kit::NSBezierPath::fillRect(self.bounds());
            });
        }

        /// A colour of the layer costs nothing; a drawn one costs a backing store of the whole tab, kept while hidden.
        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool {
            !self.ivars().picturing.get()
        }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            guarded((), || {
                if let Some(layer) = self.layer() {
                    layer.setBackgroundColor(Some(&ground::document().CGColor()));
                }
            });
        }

        #[unsafe(method(cacheDisplayInRect:toBitmapImageRep:))]
        fn cache_display(&self, rect: NSRect, bitmap: &NSBitmapImageRep) {
            let _picturing = guarded(None, || Some(FlagGuard::raise(&self.ivars().picturing)));
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let () = unsafe { msg_send![super(self), cacheDisplayInRect: rect, toBitmapImageRep: bitmap] };
        }

        /// A click on the composer's card that no control in it took, such as on its margin, goes into its text.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let taken = guarded(false, || {
                let tab = self.ivars().agents.upgrade().and_then(|agents| agents.tab(self.ivars().key));
                let Some(tab) = tab else {
                    return false;
                };
                if !tab.views.composer().is_hit(event) {
                    return false;
                }
                tab.focus_composer();
                true
            });
            if !taken {
                // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
                let () = unsafe { msg_send![super(self), mouseDown: event] };
            }
        }

        /// A tab that leaves its window for good was closed: its session ends with it. One whose window went as its
        /// workspace stayed off screen is still open and keeps its session.
        #[unsafe(method(viewDidMoveToWindow))]
        fn did_move_to_window(&self) {
            guarded((), || {
                if self.window().is_some() {
                    return;
                }
                let key = self.ivars().key;
                let Some(agents) = self.ivars().agents.upgrade() else {
                    return;
                };
                let back = agents.back(self.mtm());
                main_soon(move || {
                    back.with(|agents| {
                        if agents
                            .tab(key)
                            .is_some_and(|tab| tab.views.window().is_none() && !tab.place.is_held())
                        {
                            crate::closing::remove(agents, key);
                        }
                    });
                });
            });
        }
    }
);

impl AgentRoot {
    /// The view of the tab with `key`, which `agents` holds.
    pub(crate) fn new(mtm: MainThreadMarker, key: AgentKey, agents: &Rc<crate::State>) -> Retained<AgentRoot> {
        let this = AgentRoot::alloc(mtm).set_ivars(RootIvars {
            key,
            agents: Rc::downgrade(agents),
            picturing: Cell::new(false),
        });
        // SAFETY: NSView's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }
}
