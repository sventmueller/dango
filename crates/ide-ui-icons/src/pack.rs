//! File icons from a set the user installed (E543): SVG pictures of unknown origin, which splat's sandboxed service
//! turns into pixels before a view shows them, each once and only when it is first shown.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_core::lane::Lane;
use ide_core::small_file::{self, Links};
use ide_ui_common::util::{Observation, main_soon, observe, post};
use objc2::MainThreadMarker;
use objc2::rc::{Retained, Weak};
use objc2_app_kit::{NSImage, NSImageView};
use objc2_foundation::{NSSize, NSString};
use splat_decoder::{Decoded, Fit};

use crate::logo::SIDE;

/// Which picture a file or folder gets by its name, as the installed set says.
pub trait Pack {
    /// The picture of the file `name`; none where the set has nothing for it, which keeps the app's own.
    fn file(&self, name: &str) -> Option<PathBuf>;
    /// The picture of the folder `name`, open or closed.
    fn folder(&self, name: &str, open: bool) -> Option<PathBuf>;
}

/// The notification that another set is in use, or that a picture arrived for a place that takes an image.
const CHANGED: &str = "IDEFileIconsChanged";

/// The most pictures kept; sets have some 1,500, of which a project shows a few dozen.
const MOST: usize = 1_000;
/// The largest picture that is read; icons have a few kilobytes.
const LARGEST: u64 = 256 * 1024;
/// The pixels of an icon at the largest interface size on a Retina display.
const PIXELS: u32 = 96;

/// Reads and hands over pictures one after another, as the service decodes them.
static PICTURES: Lane = Lane::new("file-icons", 1, 4_096);

enum Picture {
    Ready(Retained<NSImage>),
    /// On its way, and whether a place without an image view waits for it.
    Awaited(bool),
    Unusable,
}

/// An image view that shows the icon of a path, to be filled again when the set changes or its picture arrives.
struct Shown {
    view: Weak<NSImageView>,
    path: PathBuf,
    folder: Option<bool>,
    scale: f64,
    /// Shows the app's own icon where the set has none; nothing shows for a folder.
    own: Own,
}

/// Shows the app's own icon of a file in a view, at a scale.
type Own = fn(&NSImageView, &Path, bool, f64);

#[derive(Default)]
struct Kept {
    pack: Option<Rc<dyn Pack>>,
    pictures: HashMap<PathBuf, Picture>,
    /// By the address of its view.
    shown: HashMap<usize, Shown>,
    /// How many views may be kept before those gone are cleared away.
    sweep_at: usize,
}

thread_local! {
    static KEPT: RefCell<Kept> = RefCell::default();
}

/// Has every list show the icons of `pack`, or the app's own.
pub fn set_pack(pack: Option<Rc<dyn Pack>>) {
    KEPT.with_borrow_mut(|kept| {
        kept.pack = pack;
        kept.pictures.clear();
    });
    show_again(|_| true);
    changed();
}

/// Calls `then` after another set came into use or a picture that [`crate::image`] lacked arrived.
pub fn on_change(mtm: MainThreadMarker, then: impl Fn() + 'static) -> Observation {
    observe(mtm, &NSString::from_str(CHANGED), None, move |_| then())
}

fn changed() {
    post(CHANGED);
}

/// Shows the set's picture of the folder `path`, open or closed, in `view`; false, with nothing shown, without a set or
/// where it has none.
pub fn show_folder(view: &NSImageView, path: &Path, open: bool, scale: f64) -> bool {
    show_state(view, path, Some(open), scale, |view, _, _, _| view.setImage(None))
}

/// Shows the set's picture for the file or closed folder at `path`; false where the app's own is to be shown.
pub(crate) fn show(view: &NSImageView, path: &Path, folder: bool, scale: f64, own: Own) -> bool {
    show_state(view, path, folder.then_some(false), scale, own)
}

fn show_state(view: &NSImageView, path: &Path, folder: Option<bool>, scale: f64, own: Own) -> bool {
    remember(view, path, folder, scale, own);
    let Some(file) = picture_file(path, folder) else {
        return false;
    };
    let image = match picture(&file, false) {
        Found::Image(image) => Some(sized(&image, scale)),
        Found::Awaited => None,
        Found::Unusable => return false,
    };
    view.setContentTintColor(None);
    view.setImage(image.as_deref());
    true
}

/// The set's picture for the file at `path`, once it has arrived; until then the app's own stands there.
pub(crate) fn image(path: &Path, scale: f64) -> Option<Retained<NSImage>> {
    match picture(&picture_file(path, None)?, true) {
        Found::Image(image) => Some(sized(&image, scale)),
        Found::Awaited | Found::Unusable => None,
    }
}

fn remember(view: &NSImageView, path: &Path, folder: Option<bool>, scale: f64, own: Own) {
    KEPT.with_borrow_mut(|kept| {
        if kept.shown.len() >= kept.sweep_at {
            kept.shown.retain(|_, shown| shown.view.load().is_some());
            kept.sweep_at = (kept.shown.len() * 2).max(256);
        }
        let shown = Shown {
            view: Weak::from(view),
            path: path.to_path_buf(),
            folder,
            scale,
            own,
        };
        kept.shown.insert(address(view), shown);
    });
}

fn address(view: &NSImageView) -> usize {
    std::ptr::from_ref(view).addr()
}

/// Empties `view`, for a place that shows something else from then on.
pub fn clear(view: &NSImageView) {
    KEPT.with_borrow_mut(|kept| kept.shown.remove(&address(view)));
    view.setImage(None);
}

/// Whether the set's picture for the file at `path` is there to be shown.
pub fn has_picture(path: &Path) -> bool {
    image(path, 1.0).is_some()
}

/// Whether the user chose a set of icons.
pub fn has_pack() -> bool {
    KEPT.with_borrow(|kept| kept.pack.is_some())
}

fn picture_file(path: &Path, folder: Option<bool>) -> Option<PathBuf> {
    let pack = KEPT.with_borrow(|kept| kept.pack.clone())?;
    let name = path.file_name()?.to_string_lossy();
    match folder {
        Some(open) => pack.folder(&name, open),
        None => pack.file(&name),
    }
}

enum Found {
    Image(Retained<NSImage>),
    Awaited,
    Unusable,
}

/// The picture in `file`, asked of the service at its first use; `tell` has [`on_change`] say when it is there.
fn picture(file: &Path, tell: bool) -> Found {
    let found = KEPT.with_borrow_mut(|kept| match kept.pictures.get_mut(file) {
        Some(Picture::Ready(image)) => Some(Found::Image(image.clone())),
        Some(Picture::Awaited(told)) => {
            *told |= tell;
            Some(Found::Awaited)
        }
        Some(Picture::Unusable) => Some(Found::Unusable),
        None => {
            if kept.pictures.len() >= MOST {
                kept.pictures
                    .retain(|_, picture| matches!(picture, Picture::Awaited(_)));
            }
            kept.pictures.insert(file.to_path_buf(), Picture::Awaited(tell));
            None
        }
    });
    found.unwrap_or_else(|| {
        let file = file.to_path_buf();
        let asked = file.clone();
        let queued = PICTURES.try_run(move || {
            let decoded = decode(&asked);
            main_soon(move || arrived(&asked, decoded));
        });
        if queued.is_err() {
            KEPT.with_borrow_mut(|kept| kept.pictures.remove(&file));
        }
        Found::Awaited
    })
}

/// The picture in `file` as the service drew it.
fn decode(file: &Path) -> Option<Decoded> {
    let svg = small_file::read(file, LARGEST, Links::Refuse).ok()?;
    splat_decoder::decode_to(&svg, Fit::within(PIXELS))
}

fn arrived(file: &Path, decoded: Option<Decoded>) {
    let image = decoded.and_then(splat_decoder::image);
    let told = KEPT.with_borrow_mut(|kept| {
        // A set chosen meanwhile has no use for it.
        let slot = kept.pictures.get_mut(file)?;
        let told = matches!(slot, Picture::Awaited(true));
        *slot = image.map_or(Picture::Unusable, Picture::Ready);
        Some(told)
    });
    let Some(told) = told else { return };
    show_again(|shown| picture_file(&shown.path, shown.folder).as_deref() == Some(file));
    if told {
        changed();
    }
}

/// Fills the views again for which `wanted` holds.
fn show_again(wanted: impl Fn(&Shown) -> bool) {
    let shown = KEPT.with_borrow_mut(|kept| std::mem::take(&mut kept.shown));
    let (again, kept): (Vec<_>, HashMap<_, _>) = {
        let mut again = Vec::new();
        let mut rest = HashMap::new();
        for (at, shown) in shown {
            match shown.view.load() {
                Some(view) if wanted(&shown) => again.push((view, shown)),
                Some(_) => drop(rest.insert(at, shown)),
                None => {}
            }
        }
        (again, rest)
    };
    KEPT.with_borrow_mut(|now| now.shown.extend(kept));
    for (view, shown) in again {
        if !show_state(&view, &shown.path, shown.folder, shown.scale, shown.own) {
            (shown.own)(&view, &shown.path, shown.folder.is_some(), shown.scale);
        }
    }
}

/// `image` within the square of the app's own icons at `scale`; a copy, since the kept one is shared.
fn sized(image: &NSImage, scale: f64) -> Retained<NSImage> {
    use objc2_foundation::NSCopying;
    let image = image.copy();
    let own = image.size();
    let shrink = SIDE * scale / own.width.max(own.height).max(1.0);
    image.setSize(NSSize::new(own.width * shrink, own.height * shrink));
    image
}
