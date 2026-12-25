//! The scroll view of an excerpt in a review (E368), which stands on its lines, and what it does once its editor saved.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSEvent, NSScrollView, NSView, NSViewNoIntrinsicMetric};
use objc2_foundation::{NSObjectProtocol, NSSize};

use crate::util::guarded;
use crate::view::EditorTextView;

pub(crate) struct ScrollIvars {
    /// Whether the review let go of the excerpt, so a read that ends later makes no editor for it.
    pub(crate) dropped: Cell<bool>,
    /// How tall its lines are, once the text size changed.
    pub(crate) height: Cell<Option<f64>>,
    /// Whom a save of the excerpt tells.
    saved: RefCell<Option<Rc<dyn Fn()>>>,
}

define_class!(
    // SAFETY: NSScrollView has no subclassing requirements and `ExcerptScroll` does not implement Drop.
    /// The excerpt's scroll view, which hands the wheel to the review around it so the excerpt stays on its lines.
    #[unsafe(super(NSScrollView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEEditorExcerptScroll"]
    #[ivars = ScrollIvars]
    pub(crate) struct ExcerptScroll;

    unsafe impl NSObjectProtocol for ExcerptScroll {}

    impl ExcerptScroll {
        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            guarded((), || {
                // SAFETY: The responder chain AppKit keeps; the next responder lives while this view is in it.
                if let Some(next) = unsafe { self.nextResponder() } {
                    next.scrollWheel(event);
                }
            });
        }

        /// As tall as its lines are at the editor's text size of now, which the review asks for after a change of it.
        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic_content_size(&self) -> NSSize {
            guarded(NSSize::new(no_metric(), no_metric()), || {
                let height = self.ivars().height.get().unwrap_or(no_metric());
                NSSize::new(no_metric(), height)
            })
        }
    }
);

fn no_metric() -> f64 {
    // SAFETY: AppKit's constant is valid for the program's lifetime.
    unsafe { NSViewNoIntrinsicMetric }
}

impl ExcerptScroll {
    pub(crate) fn new(mtm: MainThreadMarker) -> Retained<ExcerptScroll> {
        let this = ExcerptScroll::alloc(mtm).set_ivars(ScrollIvars {
            dropped: Cell::new(false),
            height: Cell::new(None),
            saved: RefCell::new(None),
        });
        // SAFETY: NSScrollView's designated initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), initWithFrame: ide_ui_common::style::START_FRAME] }
    }
}

/// Has `then` run each time the excerpt `view` is saved, as an order's review starts a new state (E368).
pub fn on_excerpt_saved(view: &NSView, then: Box<dyn Fn()>) {
    if let Some(scroll) = view.downcast_ref::<ExcerptScroll>() {
        scroll.ivars().saved.replace(Some(Rc::from(then)));
    }
}

/// The editor `view` was saved: the other copies of its text take it from the file, and an excerpt tells its review. The
/// folder's watcher would not tell them, as it reports only folders the file tree has read.
pub(crate) fn saved(view: &EditorTextView) {
    for copy in crate::bounds::copies(view) {
        crate::on_disk::look(view.cx(), &copy, crate::held::shared::Look::Changed);
    }
    let scroll = view.enclosingScrollView();
    let then = (scroll.as_deref())
        .and_then(|scroll| scroll.downcast_ref::<ExcerptScroll>())
        .and_then(|scroll| scroll.ivars().saved.borrow().clone());
    if let Some(then) = then {
        then();
    }
}
