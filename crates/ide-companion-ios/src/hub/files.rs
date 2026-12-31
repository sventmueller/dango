//! The files of a draft or a message: picking them among the iPhone's files or photos or with its camera, and looking at
//! one the server has.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use block2::RcBlock;
use ide_central::wire::{Call, SAID_BYTES};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSError, NSObjectProtocol, NSURL};
use objc2_photos_ui::{PHPickerConfiguration, PHPickerFilter, PHPickerResult, PHPickerViewControllerDelegate};
use objc2_ui_kit::{
    UIDocumentPickerDelegate, UIDocumentPickerViewController, UIImage, UIImagePickerController,
    UIImagePickerControllerDelegate, UIImagePickerControllerInfoKey, UIImagePickerControllerOriginalImage,
    UIImagePickerControllerSourceType, UINavigationControllerDelegate, UIViewController,
};
use splat_i18n::t;

use super::page::At;
use crate::appearance::{guarded, ns};
use crate::hub_model::drafts::MOST_BYTES;
use crate::hub_model::uploads::{Unattached, Upload};
use crate::preview::{Origin, PreviewController};
use crate::thread::attach::{IMAGE_TYPE, LONGEST, PickerController, Shared, TILE, jpeg, square};
use crate::view_kit::later;
use crate::{diag, worker};

/// Every file with content, rather than a folder.
const FILE_TYPE: &str = "public.data";

/// A file of a draft on the server.
#[derive(Clone)]
pub(super) struct Attachment {
    pub(super) draft: String,
    pub(super) attachment: String,
}

/// Shows the file `name` as Quick Look does.
pub(super) fn preview(mtm: MainThreadMarker, at: &At, name: &str, what: Attachment) -> Retained<UIViewController> {
    let call = Call::ReadAttachment {
        draft: what.draft,
        attachment: what.attachment,
    };
    PreviewController::new(mtm, name, Origin::Hub(at.prefix.clone(), Box::new(call))).into_super()
}

/// A file the user picked.
pub(super) type Chosen = Upload<Shared>;

fn chosen(name: String, content: &[u8], thumb: Option<Shared>) -> Chosen {
    Upload {
        name,
        bytes: content.len() as u64,
        content: BASE64.encode(content),
        thumb,
    }
}

/// Where the user picks files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum From {
    Camera,
    Photos,
    Files,
}

impl From {
    /// The places this iPhone has, each with its name and its symbol.
    pub(super) fn offered(mtm: MainThreadMarker) -> Vec<(From, &'static str, &'static str)> {
        let camera = UIImagePickerController::isSourceTypeAvailable(UIImagePickerControllerSourceType::Camera, mtm);
        let camera = camera.then(|| (From::Camera, t("Foto aufnehmen"), "camera"));
        let others = [
            (From::Photos, t("Fotos"), "photo.on.rectangle"),
            (From::Files, t("Dateien"), "folder"),
        ];
        camera.into_iter().chain(others).collect()
    }
}

pub(super) struct Ivars {
    /// Gets each file, or why there is none.
    chosen: Box<dyn Fn(Result<Chosen, Unattached>)>,
    /// How many files are being read.
    reads: Cell<usize>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Chooser` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionFileChooser"]
    #[ivars = Ivars]
    pub(super) struct Chooser;

    unsafe impl NSObjectProtocol for Chooser {}

    unsafe impl UIDocumentPickerDelegate for Chooser {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn picked_files(&self, _picker: &UIDocumentPickerViewController, urls: &NSArray<NSURL>) {
            guarded((), || {
                for path in urls.iter().filter_map(|url| url.path()) {
                    let path = PathBuf::from(path.to_string());
                    let came = self.coming();
                    worker::run("companion-attach", move || came(read(&path)));
                }
            });
        }
    }

    unsafe impl PHPickerViewControllerDelegate for Chooser {
        #[unsafe(method(picker:didFinishPicking:))]
        fn picked_photo(&self, picker: &PickerController, results: &NSArray<PHPickerResult>) {
            guarded((), || {
                picker.dismissViewControllerAnimated_completion(true, None);
                for result in results.iter() {
                    self.load(&result);
                }
            });
        }
    }

    unsafe impl UINavigationControllerDelegate for Chooser {}

    unsafe impl UIImagePickerControllerDelegate for Chooser {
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
                let (came, image) = (self.coming(), image.map(Shared));
                worker::run("companion-attach", move || {
                    came(photo(image.as_ref().map(|image| &*image.0), t("Foto")));
                });
            });
        }

        #[unsafe(method(imagePickerControllerDidCancel:))]
        fn cancelled(&self, picker: &UIImagePickerController) {
            guarded((), || picker.dismissViewControllerAnimated_completion(true, None));
        }
    }
);

impl Chooser {
    pub(super) fn new(
        mtm: MainThreadMarker,
        chosen: impl Fn(Result<Chosen, Unattached>) + 'static,
    ) -> Retained<Chooser> {
        let this = Chooser::alloc(mtm).set_ivars(Ivars {
            chosen: Box::new(chosen),
            reads: Cell::new(0),
        });
        // SAFETY: `init` is NSObject's designated initializer and the ivars are set.
        unsafe { msg_send![super(this), init] }
    }

    /// Shows `place` over `from`, where the user picks at most `room` files.
    pub(super) fn present(&self, from: &UIViewController, place: From, room: usize) {
        if self.ivars().reads.get() > 0 || room == 0 {
            return;
        }
        match place {
            From::Camera => self.camera(from),
            From::Photos => self.photos(from, room),
            From::Files => self.files(from, room),
        }
    }

    fn camera(&self, from: &UIViewController) {
        let picker = UIImagePickerController::new(self.mtm());
        picker.setSourceType(UIImagePickerControllerSourceType::Camera);
        // SAFETY: the page keeps this object, a navigation and image picker delegate, longer than the picker shows.
        unsafe { picker.setDelegate(Some(self)) };
        from.presentViewController_animated_completion(&picker, true, None);
    }

    fn photos(&self, from: &UIViewController, room: usize) {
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
        // SAFETY: the page keeps this object, which answers the delegate's method, longer than the picker shows.
        let () = unsafe { msg_send![&*picker, setDelegate: self] };
        from.presentViewController_animated_completion(&picker, true, None);
    }

    fn files(&self, from: &UIViewController, room: usize) {
        let Some(kind) = file_type() else { return };
        // SAFETY: the initializer takes an array of UTType and copies what the user picks into the app's folder.
        let picker: Retained<UIDocumentPickerViewController> = unsafe {
            msg_send![
                UIDocumentPickerViewController::alloc(self.mtm()),
                initForOpeningContentTypes: &*NSArray::from_retained_slice(&[kind]),
                asCopy: true
            ]
        };
        picker.setAllowsMultipleSelection(room > 1);
        picker.setDelegate(Some(ProtocolObject::from_ref(self)));
        from.presentViewController_animated_completion(&picker, true, None);
    }

    /// Waits for one more file, which the answer takes from any thread.
    fn coming(&self) -> impl FnOnce(Result<Chosen, Unattached>) + Send + 'static {
        self.ivars().reads.set(self.ivars().reads.get() + 1);
        later(self, Self::came)
    }

    fn came(&self, file: Result<Chosen, Unattached>) {
        self.ivars().reads.set(self.ivars().reads.get().saturating_sub(1));
        (self.ivars().chosen)(file);
    }

    fn load(&self, result: &PHPickerResult) {
        // SAFETY: the result is the picker's answer and only read here.
        let provider = unsafe { result.itemProvider() };
        let name = provider
            .suggestedName()
            .map_or_else(|| t("Foto").to_owned(), |name| name.to_string());
        let came = Mutex::new(Some(self.coming()));
        let block = RcBlock::new(move |data: *mut NSData, error: *mut NSError| {
            // SAFETY: the provider passes nil or an error that stays valid for the call.
            if let Some(why) = unsafe { error.as_ref() } {
                diag::failed("reading a picked photo", &why.localizedDescription());
            }
            // SAFETY: the provider passes nil or data that stays valid for the call.
            let data = unsafe { data.as_ref() };
            let image = data.and_then(UIImage::imageWithData);
            if let Some(came) = came.lock().unwrap_or_else(PoisonError::into_inner).take() {
                came(photo(image.as_deref(), &name));
            }
        });
        // SAFETY: the type identifier is valid; the provider copies the block and calls it once.
        let _ = unsafe { provider.loadDataRepresentationForTypeIdentifier_completionHandler(&ns(IMAGE_TYPE), &block) };
    }
}

/// `image` as a JPEG of a size that goes along, off the main thread.
fn photo(image: Option<&UIImage>, name: &str) -> Result<Chosen, Unattached> {
    let photo = image.and_then(|image| jpeg(image, LONGEST));
    let photo = photo.ok_or(Unattached::NoPhoto)?;
    Ok(chosen(format!("{name}.jpg"), &photo, thumb(&photo)))
}

/// The picture `content` holds, small, where it holds one.
fn thumb(content: &[u8]) -> Option<Shared> {
    let image = UIImage::imageWithData(&NSData::with_bytes(content))?;
    square(&image, TILE).map(Shared)
}

/// `UTType` of [`FILE_TYPE`], whose framework objc2 binds in a crate of its own.
fn file_type() -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"UTType")?;
    // SAFETY: `typeWithIdentifier:` takes a string and returns an autoreleased type or nil.
    unsafe { msg_send![class, typeWithIdentifier: &*ns(FILE_TYPE)] }
}

/// The copy the picker made at `path`, which is gone after it.
fn read(path: &Path) -> Result<Chosen, Unattached> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let content = content(path);
    let _ = std::fs::remove_file(path);
    let content = content?;
    let thumb = thumb(&content);
    Ok(chosen(name, &content, thumb))
}

fn content(path: &Path) -> Result<Vec<u8>, Unattached> {
    let unread = |why: std::io::Error| {
        diag::failed("reading a picked file", &why);
        Unattached::Unread
    };
    let size = std::fs::metadata(path).map_err(unread)?.len();
    if size > SAID_BYTES.max(MOST_BYTES) {
        return Err(Unattached::TooLarge);
    }
    std::fs::read(path).map_err(unread)
}
