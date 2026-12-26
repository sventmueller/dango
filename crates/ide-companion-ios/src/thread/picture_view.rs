//! A picture of the thread large on the whole screen: it grows out of its tile, zooms with two fingers or a double tap,
//! and closes with its button or a swipe down.

use std::cell::{OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{ClassType, DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_core_foundation::CGFloat;
use objc2_foundation::{NSArray, NSObjectProtocol, NSURL};
use objc2_ui_kit::{
    NSObjectUIAccessibility as _, UIActivityTypeSaveToCameraRoll, UIActivityViewController, UIBarButtonItem,
    UIBarButtonSystemItem, UIColor, UIImageView, UIModalPresentationStyle, UINavigationController, UIResponder,
    UIScrollView, UIScrollViewDelegate, UITapGestureRecognizer, UIView, UIViewContentMode, UIViewController,
    UIViewControllerTransition, UIZoomTransitionSourceViewProviderContext,
};
use splat_i18n::t;

use super::ThreadController;
use super::attach::{Shared, thumbnail};
use crate::appearance::{guarded, ns};
use crate::view_kit::{activate, later};

/// How far two fingers enlarge a picture.
const MOST: CGFloat = 8.0;
/// How far a double tap enlarges it.
const NEAR: CGFloat = 3.0;
/// The shorter side of a large picture in points; a larger one is scaled down, which bounds its memory.
const SIDE: CGFloat = 1024.0;

pub(super) struct Ivars {
    file: PathBuf,
    scroll: OnceCell<Retained<UIScrollView>>,
    image: OnceCell<Retained<UIImageView>>,
    share: RefCell<Option<Retained<UIBarButtonItem>>>,
}

define_class!(
    // SAFETY: UIViewController has no subclassing requirements and `PictureController` does not implement Drop.
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionPicture"]
    #[ivars = Ivars]
    pub(super) struct PictureController;

    unsafe impl NSObjectProtocol for PictureController {}

    impl PictureController {
        #[unsafe(method(viewDidLoad))]
        fn did_load(&self) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewDidLoad] };
            guarded((), || self.build());
        }

        #[unsafe(method(ideClose:))]
        fn close(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.dismissViewControllerAnimated_completion(true, None));
        }

        #[unsafe(method(ideShare:))]
        fn share_tapped(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.share());
        }

        #[unsafe(method(ideZoom:))]
        fn zoom(&self, tap: &UITapGestureRecognizer) {
            guarded((), || self.zoom_at(tap));
        }
    }

    unsafe impl UIScrollViewDelegate for PictureController {
        #[unsafe(method_id(viewForZoomingInScrollView:))]
        fn zooming(&self, _scroll: &UIScrollView) -> Option<Retained<UIView>> {
            guarded(None, || self.ivars().image.get().cloned()).map(Retained::into_super)
        }
    }
);

/// Shows the picture in `file` large over `thread`, growing out of `tile`.
pub(super) fn open(thread: &ThreadController, file: &Path, tile: Option<&UIView>) {
    let mtm = thread.mtm();
    let this = PictureController::alloc(mtm).set_ivars(Ivars {
        file: file.to_owned(),
        scroll: OnceCell::new(),
        image: OnceCell::new(),
        share: RefCell::new(None),
    });
    // SAFETY: `init` calls UIViewController's designated initializer and the ivars are set.
    let this: Retained<PictureController> = unsafe { msg_send![super(this), init] };
    this.setTitle(Some(&ns(t("Bild"))));
    let navigation = UINavigationController::initWithRootViewController(UINavigationController::alloc(mtm), &this);
    navigation.setModalPresentationStyle(UIModalPresentationStyle::FullScreen);
    let from = tile.map_or_else(Weak::default, Weak::from);
    let source = RcBlock::new(
        move |_: NonNull<UIZoomTransitionSourceViewProviderContext>| -> *mut UIView {
            guarded(None, || from.load().filter(|tile| tile.window().is_some()))
                .map_or(std::ptr::null_mut(), Retained::autorelease_ptr)
        },
    );
    // SAFETY: the block returns a view kept alive by the autorelease pool, or null.
    let zoom = unsafe { UIViewControllerTransition::zoomWithOptions_sourceViewProvider(None, &source) };
    navigation.setPreferredTransition(Some(&zoom));
    thread.presentViewController_animated_completion(&navigation, true, None);
}

impl PictureController {
    fn build(&self) {
        let mtm = self.mtm();
        let Some(view) = self.view() else { return };
        view.setBackgroundColor(Some(&UIColor::systemBackgroundColor()));
        let target: &AnyObject = self.as_ref();
        let item = |kind, action| {
            // SAFETY: the controller owns the item and has the method the action names.
            unsafe {
                UIBarButtonItem::initWithBarButtonSystemItem_target_action(
                    UIBarButtonItem::alloc(mtm),
                    kind,
                    Some(target),
                    Some(action),
                )
            }
        };
        let share = item(UIBarButtonSystemItem::Action, sel!(ideShare:));
        self.navigationItem()
            .setLeftBarButtonItem(Some(&item(UIBarButtonSystemItem::Close, sel!(ideClose:))));
        self.navigationItem().setRightBarButtonItem(Some(&share));
        *self.ivars().share.borrow_mut() = Some(share);

        let scroll = UIScrollView::new(mtm);
        scroll.setMaximumZoomScale(MOST);
        scroll.setShowsVerticalScrollIndicator(false);
        scroll.setShowsHorizontalScrollIndicator(false);
        // SAFETY: the controller owns the scroll view, which holds its delegate weakly.
        unsafe { scroll.setDelegate(Some(ProtocolObject::from_ref(self))) };
        scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
        let image = UIImageView::new(mtm);
        image.setContentMode(UIViewContentMode::ScaleAspectFit);
        image.setTranslatesAutoresizingMaskIntoConstraints(false);
        image.setIsAccessibilityElement(true, mtm);
        image.setAccessibilityLabel(Some(&ns(t("Bild"))), mtm);
        scroll.addSubview(&image);
        view.addSubview(&scroll);
        let (safe, content, frame) = (
            view.safeAreaLayoutGuide(),
            scroll.contentLayoutGuide(),
            scroll.frameLayoutGuide(),
        );
        activate(&[
            scroll.topAnchor().constraintEqualToAnchor(&safe.topAnchor()),
            scroll.bottomAnchor().constraintEqualToAnchor(&safe.bottomAnchor()),
            scroll.leadingAnchor().constraintEqualToAnchor(&view.leadingAnchor()),
            scroll.trailingAnchor().constraintEqualToAnchor(&view.trailingAnchor()),
            image.topAnchor().constraintEqualToAnchor(&content.topAnchor()),
            image.bottomAnchor().constraintEqualToAnchor(&content.bottomAnchor()),
            image.leadingAnchor().constraintEqualToAnchor(&content.leadingAnchor()),
            image
                .trailingAnchor()
                .constraintEqualToAnchor(&content.trailingAnchor()),
            image.widthAnchor().constraintEqualToAnchor(&frame.widthAnchor()),
            image.heightAnchor().constraintEqualToAnchor(&frame.heightAnchor()),
        ]);
        // SAFETY: the view keeps the recognizer, whose target is the controller that owns the view.
        let twice = unsafe {
            UITapGestureRecognizer::initWithTarget_action(
                UITapGestureRecognizer::alloc(mtm),
                Some(target),
                Some(sel!(ideZoom:)),
            )
        };
        twice.setNumberOfTapsRequired(2);
        scroll.addGestureRecognizer(&twice);
        let _ = self.ivars().scroll.set(scroll);
        let _ = self.ivars().image.set(image);

        let file = self.ivars().file.clone();
        let shown = later(self, |this: &PictureController, picture: Option<Shared>| {
            let (Some(view), Some(picture)) = (this.ivars().image.get(), picture) else {
                let what = t("Das Bild lässt sich nicht anzeigen.");
                return crate::screen::empty(this, "photo", what, None);
            };
            view.setImage(Some(&picture.0));
        });
        crate::worker::run("companion-picture", move || shown(thumbnail(&file, SIDE).map(Shared)));
    }

    /// Enlarges the picture where `tap` hit it, or shows it whole again.
    fn zoom_at(&self, tap: &UITapGestureRecognizer) {
        let (Some(scroll), Some(image)) = (self.ivars().scroll.get(), self.ivars().image.get()) else {
            return;
        };
        if scroll.zoomScale() > scroll.minimumZoomScale() {
            return scroll.setZoomScale_animated(scroll.minimumZoomScale(), true);
        }
        let at = tap.locationInView(Some(image));
        let mut area = scroll.bounds();
        area.size.width /= NEAR;
        area.size.height /= NEAR;
        area.origin.x = at.x - area.size.width / 2.0;
        area.origin.y = at.y - area.size.height / 2.0;
        scroll.zoomToRect_animated(area, true);
    }

    fn share(&self) {
        let mtm = self.mtm();
        let url = NSURL::fileURLWithPath(&ns(&self.ivars().file.to_string_lossy()));
        let item: &AnyObject = &url;
        let items = NSArray::from_slice(&[item]);
        // SAFETY: the items are a file URL, which the share sheet takes.
        let sheet = unsafe {
            UIActivityViewController::initWithActivityItems_applicationActivities(
                UIActivityViewController::alloc(mtm),
                &items,
                None,
            )
        };
        // Saving to Photos ends an app whose Info.plist names no reason for it.
        // SAFETY: the constant is an immutable string UIKit exports.
        let unsaved = unsafe { UIActivityTypeSaveToCameraRoll };
        sheet.setExcludedActivityTypes(Some(&NSArray::from_slice(&[unsaved])));
        if let Some(popover) = sheet.popoverPresentationController() {
            let share = self.ivars().share.borrow();
            popover.setSourceItem(share.as_deref().map(ProtocolObject::from_ref));
        }
        self.as_super()
            .presentViewController_animated_completion(&sheet, true, None);
    }
}
