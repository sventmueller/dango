//! The pictures the agent's tools returned or the user attached, as a strip of tiles: each is fetched once its row shows
//! and opens large on a tap.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use ide_companion::{Detail, Picture, Want};
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadOnly};
use objc2_core_foundation::{CGAffineTransform, CGFloat};
use objc2_foundation::NSUUID;
use objc2_ui_kit::{
    NSObjectUIAccessibility as _, UIButton, UIButtonConfiguration, UIButtonConfigurationCornerStyle, UIColor, UIImage,
    UILayoutConstraintAxis, UIScrollView, UIStackViewAlignment, UIUserInterfaceLayoutDirection, UIView,
    UIViewContentMode,
};
use splat_i18n::t;

use super::ThreadController;
use super::attach::{Shared, thumbnail};
use crate::appearance::ns;
use crate::remote;
use crate::screen::action;
use crate::view_kit::{activate, later, stack};

/// A picture by its call's entry and its place there.
type Key = (u64, usize);

/// The side of a tile.
const SIDE: CGFloat = 76.0;
/// How many pictures are fetched at a time.
const AT_ONCE: usize = 3;

/// How far a picture got.
enum Held {
    Coming,
    Here { file: PathBuf, thumb: Retained<UIImage> },
    Failed,
}

/// The pictures of a thread that showed so far; their files go with it.
#[derive(Default)]
pub(super) struct Pictures {
    held: RefCell<HashMap<Key, Held>>,
    /// Those to fetch, the last one first, as it showed last.
    asked: RefCell<Vec<Key>>,
    fetching: Cell<usize>,
    tiles: RefCell<HashMap<Key, Weak<UIButton>>>,
}

impl Drop for Pictures {
    fn drop(&mut self) {
        for held in self.held.get_mut().values() {
            if let Held::Here { file, .. } = held {
                let _ = std::fs::remove_file(file);
            }
        }
    }
}

impl ThreadController {
    /// The tiles of the pictures `all`, side by side, at the trailing edge when the user `sent` them; those not here yet
    /// are fetched.
    pub(super) fn picture_strip(&self, all: &[Key], sent: bool) -> Retained<UIView> {
        let mtm = self.mtm();
        let tiles: Vec<Retained<UIButton>> = (all.iter().enumerate()).map(|(at, key)| self.tile(*key, at)).collect();
        let room = UIView::new(mtm);
        let mut views: Vec<&UIView> = tiles.iter().map(|tile| -> &UIView { tile }).collect();
        if sent {
            views.insert(0, &room);
        }
        let across = UILayoutConstraintAxis::Horizontal;
        let row = stack(mtm, &views, across, 8.0, UIStackViewAlignment::Fill);
        row.setTranslatesAutoresizingMaskIntoConstraints(false);
        let scroll = UIScrollView::new(mtm);
        scroll.setShowsHorizontalScrollIndicator(false);
        scroll.setClipsToBounds(false);
        scroll.addSubview(&row);
        let content = scroll.contentLayoutGuide();
        activate(&[
            row.topAnchor().constraintEqualToAnchor(&content.topAnchor()),
            row.bottomAnchor().constraintEqualToAnchor(&content.bottomAnchor()),
            row.leadingAnchor().constraintEqualToAnchor(&content.leadingAnchor()),
            row.trailingAnchor().constraintEqualToAnchor(&content.trailingAnchor()),
            scroll.heightAnchor().constraintEqualToConstant(SIDE),
        ]);
        if sent {
            let shown = scroll.frameLayoutGuide();
            activate(&[row
                .widthAnchor()
                .constraintGreaterThanOrEqualToAnchor(&shown.widthAnchor())]);
        }
        let mirrored = self.view().is_some_and(|view| {
            view.effectiveUserInterfaceLayoutDirection() == UIUserInterfaceLayoutDirection::RightToLeft
        });
        if mirrored {
            // A scroll view starts at its left end in every language; mirrored, that is the row's first tile.
            row.setSemanticContentAttribute(objc2_ui_kit::UISemanticContentAttribute::ForceLeftToRight);
            let mirror = CGAffineTransform {
                a: -1.0,
                b: 0.0,
                c: 0.0,
                d: 1.0,
                tx: 0.0,
                ty: 0.0,
            };
            scroll.setTransform(mirror);
            for view in views {
                view.setTransform(mirror);
            }
        }
        for key in all {
            self.ask_picture(*key);
        }
        Retained::into_super(scroll)
    }

    /// The tile of picture `key`, the one at `at` in its row.
    fn tile(&self, key: Key, at: usize) -> Retained<UIButton> {
        let mtm = self.mtm();
        let weak = Weak::from(self);
        let tapped = action(mtm, "", None, move || {
            if let Some(this) = weak.load() {
                this.picture_tapped(key);
            }
        });
        let look = UIButtonConfiguration::plainButtonConfiguration(mtm);
        let tile = UIButton::buttonWithConfiguration_primaryAction(&look, Some(&tapped));
        tile.setAccessibilityLabel(Some(&ns(&format!("{} {}", t("Bild"), at + 1))), mtm);
        tile.setTranslatesAutoresizingMaskIntoConstraints(false);
        activate(&[
            tile.widthAnchor().constraintEqualToConstant(SIDE),
            tile.heightAnchor().constraintEqualToConstant(SIDE),
        ]);
        let pictures = &self.ivars().pictures;
        dress(&tile, pictures.held.borrow().get(&key));
        pictures.tiles.borrow_mut().insert(key, Weak::from_retained(&tile));
        tile
    }

    pub(super) fn picture_tapped(&self, key: Key) {
        let pictures = &self.ivars().pictures;
        let file = match pictures.held.borrow().get(&key) {
            Some(Held::Here { file, .. }) => Some(file.clone()),
            Some(Held::Failed) => None,
            Some(Held::Coming) | None => return,
        };
        let tile = pictures.tiles.borrow().get(&key).and_then(Weak::load);
        let Some(file) = file else {
            pictures.held.borrow_mut().remove(&key);
            self.ask_picture(key);
            if let Some(tile) = tile {
                dress(&tile, Some(&Held::Coming));
            }
            return;
        };
        super::picture_view::open(self, &file, tile.as_deref().map(|tile| -> &UIView { tile }));
    }

    /// Has picture `key` fetched unless it is here or on its way.
    fn ask_picture(&self, key: Key) {
        let pictures = &self.ivars().pictures;
        if pictures.held.borrow().contains_key(&key) {
            return;
        }
        pictures.held.borrow_mut().insert(key, Held::Coming);
        pictures.asked.borrow_mut().push(key);
        self.fetch_pictures();
    }

    fn fetch_pictures(&self) {
        let pictures = &self.ivars().pictures;
        while pictures.fetching.get() < AT_ONCE {
            let next = pictures.asked.borrow_mut().pop();
            let Some(key) = next else { return };
            pictures.fetching.set(pictures.fetching.get() + 1);
            let want = Want::Picture {
                session: self.session(),
                entry: key.0,
                index: key.1,
            };
            let weak = Weak::from(self);
            let demo = self.ivars().demo;
            remote::fetch_while(self.mtm(), want, demo, remote::watch(self), move |_, found| {
                if let Some(this) = weak.load() {
                    this.picture_came(key, found.ok());
                }
            });
        }
    }

    fn picture_came(&self, key: Key, found: Option<Detail>) {
        let Some(Detail::Picture(picture)) = found else {
            return self.keep_picture(key, None);
        };
        let done = later(self, move |this: &ThreadController, made| this.keep_picture(key, made));
        crate::worker::run("companion-picture", move || done(received(&picture)));
    }

    /// Shows picture `key` as `made`, or that it did not come, and fetches the next.
    fn keep_picture(&self, key: Key, made: Option<(PathBuf, Shared)>) {
        let pictures = &self.ivars().pictures;
        pictures.fetching.set(pictures.fetching.get().saturating_sub(1));
        let held = made.map_or(Held::Failed, |(file, thumb)| Held::Here { file, thumb: thumb.0 });
        if let Some(tile) = pictures.tiles.borrow().get(&key).and_then(Weak::load) {
            dress(&tile, Some(&held));
        }
        pictures.held.borrow_mut().insert(key, held);
        self.fetch_pictures();
    }
}

/// Shows on `tile` how far its picture got.
fn dress(tile: &UIButton, held: Option<&Held>) {
    let look = UIButtonConfiguration::plainButtonConfiguration(tile.mtm());
    look.setCornerStyle(UIButtonConfigurationCornerStyle::Fixed);
    let back = look.background();
    back.setCornerRadius(10.0);
    back.setBackgroundColor(Some(&UIColor::secondarySystemBackgroundColor()));
    back.setStrokeColor(Some(&UIColor::separatorColor()));
    back.setStrokeWidth(1.0);
    let hint = match held {
        Some(Held::Here { thumb, .. }) => {
            back.setImage(Some(thumb));
            back.setImageContentMode(UIViewContentMode::ScaleAspectFill);
            None
        }
        Some(Held::Failed) => {
            look.setImage(UIImage::systemImageNamed(&ns("arrow.clockwise")).as_deref());
            look.setBaseForegroundColor(Some(&UIColor::secondaryLabelColor()));
            Some(t("Erneut versuchen"))
        }
        Some(Held::Coming) | None => {
            look.setShowsActivityIndicator(true);
            Some(t("Lädt …"))
        }
    };
    tile.setAccessibilityValue(hint.map(ns).as_deref(), tile.mtm());
    tile.setConfiguration(Some(&look));
}

/// `picture` in a file of its own with its thumbnail.
fn received(picture: &Picture) -> Option<(PathBuf, Shared)> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(&picture.data).ok()?;
    let ending = match picture.media_type.as_str() {
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        _ => "png",
    };
    let file = std::env::temp_dir().join(format!("picture-{}.{ending}", NSUUID::UUID().UUIDString()));
    std::fs::write(&file, bytes).ok()?;
    remote::protect(&file);
    shown(&file).map(|thumb| (file, thumb))
}

/// The thumbnail of the picture in `file`, which goes where it is none.
fn shown(file: &Path) -> Option<Shared> {
    let thumb = thumbnail(file, SIDE);
    if thumb.is_none() {
        let _ = std::fs::remove_file(file);
    }
    thumb.map(Shared)
}
