//! The editor's layout fragments: TextKit 2 lays out and draws each paragraph as one, and these draw the insets (text
//! that is not in the file, E81) that fall in their paragraph right after its text. Drawn with the text, the insets
//! scroll and render with it; a view of their own over the text fell behind TextKit's scrolling and showed the gaps
//! without them.

use objc2::rc::{Retained, Weak};
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSTextElement, NSTextLayoutFragment, NSTextLayoutManager, NSTextLayoutManagerDelegate, NSTextLocation,
};
use objc2_core_graphics::CGContext;
use objc2_foundation::{NSObjectProtocol, NSRect};

use crate::util::guarded;
use crate::view::EditorTextView;

pub(crate) struct FragmentIvars {
    editor: Weak<EditorTextView>,
}

define_class!(
    // SAFETY: NSTextLayoutFragment may be subclassed to draw more than its text; `InsetFragment` does not implement
    // Drop.
    #[unsafe(super(NSTextLayoutFragment, NSObject))]
    #[name = "IDEInsetFragment"]
    #[ivars = FragmentIvars]
    pub(crate) struct InsetFragment;

    unsafe impl NSObjectProtocol for InsetFragment {}

    impl InsetFragment {
        #[unsafe(method(drawAtPoint:inContext:))]
        fn draw_at(&self, point: objc2_foundation::NSPoint, context: &CGContext) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), drawAtPoint: point, inContext: context] };
            guarded((), || {
                if MainThreadMarker::new().is_some()
                    && let Some(editor) = self.ivars().editor.load()
                {
                    crate::insets::draw_fragment(&editor, self, point, context);
                    crate::lenses::draw_fragment(&editor, self, point, context);
                }
            });
        }

        #[unsafe(method(renderingSurfaceBounds))]
        fn rendering_surface_bounds(&self) -> NSRect {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let bounds: NSRect = unsafe { msg_send![super(self), renderingSurfaceBounds] };
            guarded(bounds, || {
                if MainThreadMarker::new().is_none() {
                    return bounds;
                }
                let editor = self.ivars().editor.load();
                let extra = editor
                    .as_ref()
                    .map_or(0.0, |editor| crate::insets::width_after_text(editor, self));
                let wide = NSRect::new(
                    bounds.origin,
                    objc2_foundation::NSSize::new(bounds.size.width + extra, bounds.size.height),
                );
                match editor.and_then(|editor| crate::lenses::reach(&editor, self)) {
                    Some((top, right)) => with_lenses(wide, top, right),
                    None => wide,
                }
            })
        }
    }
);

/// `bounds` grown to hold a row of lenses from height `top` down to the text, reaching `right`.
fn with_lenses(bounds: NSRect, top: f64, right: f64) -> NSRect {
    let y = bounds.origin.y.min(top);
    let bottom = bounds.origin.y + bounds.size.height;
    let width = bounds.size.width.max(right - bounds.origin.x);
    NSRect::new(
        objc2_foundation::NSPoint::new(bounds.origin.x, y),
        objc2_foundation::NSSize::new(width, bottom - y),
    )
}

pub(crate) struct LayoutIvars {
    editor: Weak<EditorTextView>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `InsetLayout` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEInsetLayout"]
    #[ivars = LayoutIvars]
    pub(crate) struct InsetLayout;

    unsafe impl NSObjectProtocol for InsetLayout {}

    unsafe impl NSTextLayoutManagerDelegate for InsetLayout {
        #[unsafe(method_id(textLayoutManager:textLayoutFragmentForLocation:inTextElement:))]
        fn fragment_for(
            &self,
            _manager: &NSTextLayoutManager,
            _location: &ProtocolObject<dyn NSTextLocation>,
            element: &NSTextElement,
        ) -> Retained<NSTextLayoutFragment> {
            let this = InsetFragment::alloc().set_ivars(FragmentIvars {
                editor: self.ivars().editor.clone(),
            });
            // SAFETY: NSTextLayoutFragment's initializer for the whole element, called once on the newly allocated
            // object.
            let fragment: Retained<InsetFragment> =
                unsafe { msg_send![super(this), initWithTextElement: element, range: None::<&NSObject>] };
            Retained::into_super(fragment)
        }
    }
);

/// Has the text layout of `editor` make its fragments as `InsetFragment`s.
pub(crate) fn attach(editor: &EditorTextView) {
    let Some(layout) = editor.textLayoutManager() else {
        return;
    };
    let delegate = InsetLayout::alloc(editor.mtm()).set_ivars(LayoutIvars {
        editor: Weak::from(editor),
    });
    // SAFETY: NSObject's initializer, called once on the newly allocated object.
    let delegate: Retained<InsetLayout> = unsafe { msg_send![super(delegate), init] };
    layout.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    editor.ivars().added.insets.borrow_mut().layout = Some(Retained::into_super(delegate));
    // Fragments laid out before the delegate came are plain ones.
    layout.invalidateLayoutForRange(&objc2_app_kit::NSTextSelectionDataSource::documentRange(&*layout));
}
