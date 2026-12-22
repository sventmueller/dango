//! The strip of a pane's tabs: they share the bar's room evenly while it suffices, else keep their smallest width and
//! scroll, so many tabs never make the pane or the window wider.

use std::cell::{Cell, RefCell};

use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSLayoutConstraint, NSScrollElasticity, NSScrollView, NSStackView, NSStackViewDistribution,
    NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSObjectProtocol, NSSize};

use crate::util::{activate, guarded};
use ide_ui_common::ui_size;

pub(super) struct Ivars {
    tabs: Retained<NSStackView>,
    /// A number set from the room, as a constraint to the scroll view would pass the tabs' width on to the pane.
    width: RefCell<Option<Retained<NSLayoutConstraint>>>,
    least: Cell<f64>,
    /// How many tabs it was last fitted to.
    shown: Cell<usize>,
    front: RefCell<Weak<NSView>>,
    /// The room or the tabs changed, so the next layout brings the tab in front into view.
    reveal: Cell<bool>,
}

define_class!(
    // SAFETY: NSScrollView has no subclassing requirements beyond calling its methods, and `Strip` does not implement
    // Drop.
    #[unsafe(super(NSScrollView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEPaneTabStrip"]
    #[ivars = Ivars]
    pub(super) struct Strip;

    unsafe impl NSObjectProtocol for Strip {}

    impl Strip {
        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: The overridden method with arguments of its types.
            let () = unsafe { msg_send![super(self), setFrameSize: size] };
            guarded((), || self.fit());
        }

        #[unsafe(method(layout))]
        fn layout(&self) {
            // SAFETY: The overridden method, which takes nothing.
            let () = unsafe { msg_send![super(self), layout] };
            guarded((), || {
                let front = self.ivars().front.borrow().load();
                if self.ivars().reveal.replace(false)
                    && let Some(front) = front
                {
                    // AppKit lays out from the outside in, so the tabs still have their frames from before here.
                    self.contentView().layoutSubtreeIfNeeded();
                    front.scrollRectToVisible(front.bounds());
                }
            });
        }
    }
);

impl Strip {
    /// A strip for tabs at least `least` wide at the standard interface size.
    pub(super) fn new(mtm: MainThreadMarker, least: f64) -> Retained<Strip> {
        let tabs = NSStackView::new(mtm);
        tabs.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        tabs.setDistribution(NSStackViewDistribution::FillEqually);
        tabs.setTranslatesAutoresizingMaskIntoConstraints(false);
        ui_size::follow_spacing(&tabs, ide_ui_common::style::space::XXS);
        let this = Self::alloc(mtm).set_ivars(Ivars {
            tabs: tabs.clone(),
            width: RefCell::new(None),
            least: Cell::new(least),
            shown: Cell::new(0),
            front: RefCell::new(Weak::default()),
            reveal: Cell::new(false),
        });
        // SAFETY: NSView's initializer, called once on the newly allocated object.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.setDrawsBackground(false);
        this.setAutomaticallyAdjustsContentInsets(false);
        this.setVerticalScrollElasticity(NSScrollElasticity::None);
        this.setDocumentView(Some(&tabs));
        // The bar is the tab group, and VoiceOver takes only its direct children for its tabs.
        this.setAccessibilityElement(false);
        let clip = this.contentView();
        let width = tabs.widthAnchor().constraintEqualToConstant(0.0);
        activate([
            tabs.leadingAnchor().constraintEqualToAnchor(&clip.leadingAnchor()),
            tabs.topAnchor().constraintEqualToAnchor(&clip.topAnchor()),
            this.heightAnchor().constraintEqualToAnchor(&tabs.heightAnchor()),
            width.clone(),
        ]);
        *this.ivars().width.borrow_mut() = Some(width);
        ui_size::keep(&*this, ui_size::Aspect::Layout, |strip| strip.fit());
        this
    }

    pub(super) fn tabs(&self) -> &NSStackView {
        &self.ivars().tabs
    }

    /// Keeps `front` in view from now on, also as the room or the tabs change.
    pub(super) fn show(&self, front: Option<&NSView>) {
        let ivars = self.ivars();
        let before = ivars.front.replace(front.map(Weak::from).unwrap_or_default()).load();
        let same = before.as_deref().map(std::ptr::from_ref) == front.map(std::ptr::from_ref);
        let count = ivars.tabs.arrangedSubviews().len();
        if !same || ivars.shown.replace(count) != count {
            self.fit();
        }
    }

    fn fit(&self) {
        let ivars = self.ivars();
        let count = u32::try_from(ivars.tabs.arrangedSubviews().len()).unwrap_or(0);
        let gaps = f64::from(count.saturating_sub(1)) * ivars.tabs.spacing();
        let least = f64::from(count) * ui_size::scaled(ivars.least.get()) + gaps;
        let room = self.bounds().size.width;
        if let Some(width) = ivars.width.borrow().as_ref() {
            width.setConstant(room.max(least));
        }
        ivars.reveal.set(true);
        self.setNeedsLayout(true);
    }
}
