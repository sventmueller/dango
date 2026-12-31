//! Images for a prompt: the "+" button and its menu, the camera and the photo library, and the JPEG files the images
//! travel in, at most 2048 px on their long side.

use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use block2::RcBlock;
use dispatch2::{DispatchQoS, DispatchQueue, GlobalQueueIdentifier};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, Bool, NSObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, extern_class, msg_send};
use objc2_core_foundation::{CGFloat, CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSError, NSObjectProtocol};
use objc2_photos_ui::{PHPickerConfiguration, PHPickerFilter, PHPickerResult, PHPickerViewControllerDelegate};
use objc2_ui_kit::{
    NSDirectionalEdgeInsets, NSObjectUIAccessibility, UIAction, UIButton, UIButtonConfiguration,
    UIButtonConfigurationCornerStyle, UIColor, UIControl, UIGraphicsImageRenderer, UIGraphicsImageRendererContext,
    UIGraphicsImageRendererFormat, UIImage, UIImagePickerController, UIImagePickerControllerDelegate,
    UIImagePickerControllerInfoKey, UIImagePickerControllerOriginalImage, UIImagePickerControllerSourceType,
    UIImageSymbolConfiguration, UIImageSymbolWeight, UIImageView, UIMenu, UIMenuElement,
    UINavigationControllerDelegate, UIResponder, UIView, UIViewContentMode, UIViewController,
};
use splat_i18n::t;

use super::ThreadController;
use crate::appearance::{guarded, ns};
use crate::diag;
use crate::sent_images;
use crate::thread_model::draft::Picked;
use crate::view_kit::{activate, later, round};

/// The long side of a kept photo, in pixels.
const KEPT_LONGEST: f64 = 512.0;

/// The side of the "+" button as drawn, the same as the microphone's.
const SIDE: CGFloat = 36.0;
/// How far touches reach beyond the drawn button, so a finger gets the 44 pt it needs.
const REACH: CGFloat = 4.0;
/// The side of an image's thumbnail.
pub(crate) const TILE: CGFloat = 56.0;
pub(crate) const LONGEST: CGFloat = 2048.0;
const QUALITY: CGFloat = 0.8;
/// The type every image of the photo library conforms to.
pub(crate) const IMAGE_TYPE: &str = "public.image";

extern_class!(
    /// PhotosUI's picker, which objc2-photos-ui binds on macOS only.
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "PHPickerViewController"]
    pub(crate) struct PickerController;
);

define_class!(
    // SAFETY: UIButton has no subclassing requirements and `PlusButton` does not implement Drop.
    #[unsafe(super(UIButton, UIControl, UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionPlusButton"]
    struct PlusButton;

    impl PlusButton {
        #[unsafe(method(pointInside:withEvent:))]
        fn point_inside(&self, point: CGPoint, _event: Option<&AnyObject>) -> Bool {
            let bounds = self.bounds();
            Bool::new(
                point.x >= -REACH
                    && point.y >= -REACH
                    && point.x <= bounds.size.width + REACH
                    && point.y <= bounds.size.height + REACH,
            )
        }
    }
);

pub(crate) struct Ivars {
    owner: Weak<ThreadController>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Attacher` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionAttacher"]
    #[ivars = Ivars]
    pub(crate) struct Attacher;

    unsafe impl NSObjectProtocol for Attacher {}

    unsafe impl UINavigationControllerDelegate for Attacher {}

    unsafe impl UIImagePickerControllerDelegate for Attacher {
        #[unsafe(method(imagePickerController:didFinishPickingMediaWithInfo:))]
        fn took(
            &self,
            picker: &UIImagePickerController,
            info: &NSDictionary<UIImagePickerControllerInfoKey, AnyObject>,
        ) {
            guarded((), || {
                picker.dismissViewControllerAnimated_completion(true, None);
                // SAFETY: the key is an immutable string UIKit exports.
                let key = unsafe { UIImagePickerControllerOriginalImage };
                let image = info.objectForKey(key).and_then(|o| o.downcast::<UIImage>().ok());
                let Some(owner) = self.ivars().owner.load() else { return };
                let done = later(&*owner, |owner: &ThreadController, made| attach(owner, made, None));
                let Some(image) = image.map(Shared) else {
                    return done(None);
                };
                DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(DispatchQoS::UserInitiated))
                    .exec_async(move || done(prepare(&image.0)));
            });
        }

        #[unsafe(method(imagePickerControllerDidCancel:))]
        fn cancelled(&self, picker: &UIImagePickerController) {
            guarded((), || picker.dismissViewControllerAnimated_completion(true, None));
        }
    }

    unsafe impl PHPickerViewControllerDelegate for Attacher {
        #[unsafe(method(picker:didFinishPicking:))]
        fn picked(&self, picker: &PickerController, results: &NSArray<PHPickerResult>) {
            guarded((), || {
                picker.dismissViewControllerAnimated_completion(true, None);
                if let Some(owner) = self.ivars().owner.load() {
                    for result in results.iter() {
                        load(&owner, &result);
                    }
                }
            });
        }
    }
);

impl Attacher {
    /// The pickers' delegate for `owner`, which keeps it, since pickers hold their delegate weakly.
    pub(super) fn new(mtm: MainThreadMarker, owner: &ThreadController) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            owner: Weak::from(owner),
        });
        // SAFETY: `init` is NSObject's designated initializer and the ivars are set.
        unsafe { msg_send![super(this), init] }
    }

    /// The "+" button, whose menu offers the camera, where there is one, and the photo library.
    pub(super) fn button(&self) -> Retained<UIButton> {
        let mtm = self.mtm();
        let mut items = Vec::new();
        if UIImagePickerController::isSourceTypeAvailable(UIImagePickerControllerSourceType::Camera, mtm) {
            items.push(self.item(t("Foto aufnehmen"), "camera", Self::camera));
        }
        items.push(self.item(t("Fotos"), "photo.on.rectangle", Self::library));
        plus_button(mtm, &items)
    }

    fn item(&self, title: &str, symbol: &str, run: fn(&Self)) -> Retained<UIMenuElement> {
        let weak = Weak::from(self);
        let block = RcBlock::new(move |_: NonNull<UIAction>| {
            if let Some(this) = weak.load() {
                guarded((), || run(&this));
            }
        });
        // SAFETY: the action copies the block, which holds the attacher weakly.
        let action = unsafe {
            UIAction::actionWithTitle_image_identifier_handler(
                &ns(title),
                UIImage::systemImageNamed(&ns(symbol)).as_deref(),
                None,
                RcBlock::as_ptr(&block),
                self.mtm(),
            )
        };
        action.into_super()
    }

    fn camera(&self) {
        let Some(owner) = self.ivars().owner.load().filter(|o| o.ivars().composer.room() > 0) else {
            return;
        };
        let picker = UIImagePickerController::new(self.mtm());
        picker.setSourceType(UIImagePickerControllerSourceType::Camera);
        // SAFETY: the attacher is a navigation and image picker delegate, kept alive by the controller.
        unsafe { picker.setDelegate(Some(self)) };
        owner.presentViewController_animated_completion(&picker, true, None);
    }

    fn library(&self) {
        let Some(owner) = self.ivars().owner.load() else {
            return;
        };
        let room = owner.ivars().composer.room();
        if room == 0 {
            return;
        }
        // SAFETY: a fresh configuration that only this function touches; the filter is PhotosUI's own.
        let configuration = unsafe {
            let configuration = PHPickerConfiguration::new();
            configuration.setFilter(Some(&PHPickerFilter::imagesFilter()));
            configuration.setSelectionLimit(isize::try_from(room).unwrap_or(1));
            configuration
        };
        // SAFETY: `initWithConfiguration:` is the picker's designated initializer and takes a configuration.
        let picker: Retained<PickerController> =
            unsafe { msg_send![PickerController::alloc(self.mtm()), initWithConfiguration: &*configuration] };
        // SAFETY: the attacher answers `picker:didFinishPicking:` and the controller keeps it alive.
        let () = unsafe { msg_send![&picker, setDelegate: self] };
        owner.presentViewController_animated_completion(&picker, true, None);
    }
}

/// The "+" button with a menu of `items`.
pub(crate) fn plus_button(mtm: MainThreadMarker, items: &[Retained<UIMenuElement>]) -> Retained<UIButton> {
    // SAFETY: `initWithFrame:` is UIView's designated initializer and the class adds no ivars.
    let button: Retained<PlusButton> = unsafe { msg_send![PlusButton::alloc(mtm), initWithFrame: CGRect::ZERO] };
    let button = button.into_super();
    let configuration = UIButtonConfiguration::grayButtonConfiguration(mtm);
    configuration.setBaseForegroundColor(Some(&UIColor::labelColor()));
    configuration.setImage(UIImage::systemImageNamed(&ns("plus")).as_deref());
    configuration.setPreferredSymbolConfigurationForImage(Some(
        &UIImageSymbolConfiguration::configurationWithPointSize_weight(16.0, UIImageSymbolWeight::Medium),
    ));
    configuration.setContentInsets(NSDirectionalEdgeInsets {
        top: 0.0,
        leading: 0.0,
        bottom: 0.0,
        trailing: 0.0,
    });
    configuration.setCornerStyle(UIButtonConfigurationCornerStyle::Capsule);
    button.setConfiguration(Some(&configuration));
    button.setAccessibilityLabel(Some(&ns(t("Datei anhängen"))), mtm);
    button.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate(&[
        button.widthAnchor().constraintEqualToConstant(SIDE),
        button.heightAnchor().constraintEqualToConstant(SIDE),
    ]);
    button.setMenu(Some(&UIMenu::menuWithTitle_children(
        &ns(""),
        &NSArray::from_retained_slice(items),
        mtm,
    )));
    button.setShowsMenuAsPrimaryAction(true);
    button
}

/// Attaches the JPEG file `made`, named `name`, to the next prompt of `owner`, or says that there is none.
fn attach(owner: &ThreadController, made: Option<(PathBuf, Shared)>, name: Option<String>) {
    let picked = made.map(|(path, Shared(thumb))| Picked { path, name, thumb });
    owner.ivars().composer.attach(owner, picked);
}

/// Loads the image of `result` off the main thread and attaches it to `owner`'s prompt once it is a JPEG file.
fn load(owner: &ThreadController, result: &PHPickerResult) {
    // SAFETY: the result is the picker's answer and only read here.
    let provider = unsafe { result.itemProvider() };
    let kind = ns(IMAGE_TYPE);
    if !provider.hasItemConformingToTypeIdentifier(&kind) {
        return attach(owner, None, None);
    }
    let name = provider.suggestedName().map(|n| format!("{n}.jpg"));
    let done = Mutex::new(Some(later(owner, move |owner: &ThreadController, made| {
        attach(owner, made, name);
    })));
    let block = RcBlock::new(move |data: *mut NSData, error: *mut NSError| {
        // SAFETY: the provider passes nil or an error that stays valid for the call.
        if let Some(why) = unsafe { error.as_ref() } {
            diag::failed("reading a picked image", &why.localizedDescription());
        }
        // SAFETY: the provider passes nil or data that stays valid for the call.
        let data = unsafe { data.as_ref() };
        let path = data.and_then(UIImage::imageWithData).and_then(|i| prepare(&i));
        if let Some(done) = done.lock().unwrap_or_else(PoisonError::into_inner).take() {
            done(path);
        }
    });
    // SAFETY: the type identifier is valid; the provider copies the block and calls it once.
    let _ = unsafe { provider.loadDataRepresentationForTypeIdentifier_completionHandler(&kind, &block) };
}

/// An image made off the main thread.
pub(crate) struct Shared(pub(crate) Retained<UIImage>);

// SAFETY: a UIImage is immutable once made, and Apple documents it as safe to create and use from any thread.
unsafe impl Send for Shared {}

/// The JPEG file of `image` and its thumbnail, made off the main thread.
fn prepare(image: &UIImage) -> Option<(PathBuf, Shared)> {
    let path = encode(image)?;
    match picture(&path) {
        Some(thumb) => Some((path, Shared(thumb))),
        None => {
            let _ = std::fs::remove_file(path);
            None
        }
    }
}

/// `image` drawn at most 2048 px on its long side and saved as a JPEG of quality 0.8 with the app's data.
fn encode(image: &UIImage) -> Option<PathBuf> {
    let data = jpeg(image, LONGEST)?;
    let path = kept_file()?;
    if let Err(why) = std::fs::write(&path, data) {
        diag::failed("keeping a picked image", &why);
        return None;
    }
    crate::protected::protect(&path);
    Some(path)
}

/// The JPEG file at `from` drawn at most `longest` px on its long side into `to`; whether it was written.
pub(crate) fn shrink(from: &Path, to: &Path, longest: CGFloat) -> bool {
    let Some(image) = UIImage::imageWithContentsOfFile(&ns(&from.to_string_lossy())) else {
        return false;
    };
    let Some(data) = jpeg(&image, longest) else {
        return false;
    };
    let written = std::fs::write(to, data).inspect_err(|why| diag::failed("keeping a small copy of an image", why));
    written.is_ok()
}

/// `image` drawn at most `longest` px on its long side, as a JPEG of quality 0.8.
pub(crate) fn jpeg(image: &UIImage, longest: CGFloat) -> Option<Vec<u8>> {
    // SAFETY: reading the size of a valid image.
    let size = unsafe { image.size() };
    if size.width <= 0.0 || size.height <= 0.0 {
        return None;
    }
    let scale = (longest / size.width.max(size.height)).min(1.0);
    let target = CGSize {
        width: (size.width * scale).round().max(1.0),
        height: (size.height * scale).round().max(1.0),
    };
    // Decoding straight to the target size spares holding the full photo, about 190 MB at 48 MP.
    let image = if scale < 1.0 {
        image.imageByPreparingThumbnailOfSize(target)
    } else {
        None
    }
    .unwrap_or_else(|| image.retain());
    let format = UIGraphicsImageRendererFormat::preferredFormat();
    format.setScale(1.0);
    format.setOpaque(true);
    let renderer = UIGraphicsImageRenderer::initWithSize_format(UIGraphicsImageRenderer::alloc(), target, &format);
    let draw = RcBlock::new(move |_: NonNull<UIGraphicsImageRendererContext>| {
        image.drawInRect(CGRect {
            origin: CGPoint::ZERO,
            size: target,
        });
    });
    // SAFETY: the block is valid for the call, which runs it before returning.
    let data = unsafe { renderer.JPEGDataWithCompressionQuality_actions(QUALITY, RcBlock::as_ptr(&draw)) };
    Some(data.to_vec())
}

/// A new file for a picked image, with the app's data rather than the temporary folder, so the outbox can send it
/// again after a relaunch.
fn kept_file() -> Option<PathBuf> {
    static FILES: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    crate::prompts::image_file(&format!(
        "prompt-{nanos:x}-{}.jpg",
        FILES.fetch_add(1, Ordering::Relaxed)
    ))
}

/// The image of the JPEG file at `path`, scaled down for a thumbnail.
pub(super) fn picture(path: &Path) -> Option<Retained<UIImage>> {
    thumbnail(path, TILE)
}

/// The image of the file at `path`, scaled down for a square of `side` points.
pub(super) fn thumbnail(path: &Path, side: CGFloat) -> Option<Retained<UIImage>> {
    let image = UIImage::imageWithContentsOfFile(&ns(&path.to_string_lossy()))?;
    square(&image, side)
}

/// `image` scaled down for a square of `side` points.
pub(crate) fn square(image: &UIImage, side: CGFloat) -> Option<Retained<UIImage>> {
    // SAFETY: reading the size of a valid image.
    let size = unsafe { image.size() };
    let short = size.width.min(size.height);
    if short <= 0.0 {
        return None;
    }
    let scale = (side * 3.0 / short).min(1.0);
    image
        .imageByPreparingThumbnailOfSize(CGSize {
            width: (size.width * scale).round(),
            height: (size.height * scale).round(),
        })
        .or_else(|| Some(image.retain()))
}

/// A rounded square thumbnail of `image`.
pub(crate) fn tile(mtm: MainThreadMarker, image: &UIImage) -> Retained<UIView> {
    let view = UIImageView::initWithImage(UIImageView::alloc(mtm), Some(image));
    view.setContentMode(UIViewContentMode::ScaleAspectFill);
    round(&view, 10.0);
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate(&[
        view.widthAnchor().constraintEqualToConstant(TILE),
        view.heightAnchor().constraintEqualToConstant(TILE),
    ]);
    view.into_super()
}

/// Keeps a small copy of each photo of `arrived`, by command id, and removes the files sent; off the main thread.
pub(super) fn keep_photos(arrived: Vec<(String, Vec<PathBuf>)>) {
    if arrived.is_empty() {
        return;
    }
    crate::worker::run("companion-photos", move || {
        let folder = sent_images::folder().filter(|folder| {
            let made = std::fs::create_dir_all(folder);
            made.inspect_err(|why| diag::failed("making the folder of the kept photos", why))
                .is_ok()
        });
        for (command, images) in arrived {
            for (at, image) in images.into_iter().enumerate() {
                if let Some(folder) = &folder {
                    let to = sent_images::file(folder, &command, at);
                    if shrink(&image, &to, KEPT_LONGEST) {
                        crate::protected::protect(&to);
                    }
                }
                let _ = std::fs::remove_file(image);
            }
        }
        sent_images::sweep();
    });
}
