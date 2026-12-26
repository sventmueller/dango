//! The pictures the agent's tools returned or the user attached, as a strip of tiles: each is fetched once its row shows
//! and opens large on a tap.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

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
use super::picture_view;
use crate::appearance::ns;
use crate::remote;
use crate::screen::action;
use crate::thread_model::pictures::{Held, Key, Pictures, Tap, save};
use crate::view_kit::{activate, later, stack};

/// The side of a tile.
const SIDE: CGFloat = 76.0;
type Thumb = Retained<UIImage>;

/// The pictures of a thread and the tiles they last showed in.
#[derive(Default)]
pub(super) struct Strips {
    pictures: RefCell<Pictures<Thumb>>,
    tiles: RefCell<HashMap<Key, Weak<UIButton>>>,
}

impl Strips {
    /// The tiles of the pictures `all` of `thread`, side by side, at the trailing edge when the user `sent` them; those not here yet
    /// are fetched.
    pub(super) fn strip(&self, thread: &ThreadController, all: &[Key], sent: bool) -> Retained<UIView> {
        let mtm = thread.mtm();
        let tiles: Vec<Retained<UIButton>> = (all.iter().enumerate())
            .map(|(at, key)| self.tile(thread, *key, at))
            .collect();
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
        let mirrored = thread.view().is_some_and(|view| {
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
            self.pictures.borrow_mut().ask(*key);
        }
        self.fetch(thread);
        Retained::into_super(scroll)
    }

    /// The tile of picture `key`, the one at `at` in its row.
    fn tile(&self, thread: &ThreadController, key: Key, at: usize) -> Retained<UIButton> {
        let mtm = thread.mtm();
        let weak = Weak::from(thread);
        let tapped = action(mtm, "", None, move || {
            if let Some(thread) = weak.load() {
                thread.ivars().strips.tapped(&thread, key);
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
        dress(&tile, self.pictures.borrow().get(key));
        self.tiles.borrow_mut().insert(key, Weak::from_retained(&tile));
        tile
    }

    /// The user tapped picture `key` of `thread`: it opens, or is fetched again where it did not come.
    pub(super) fn tapped(&self, thread: &ThreadController, key: Key) {
        let tile = self.tile_of(key);
        let tap = self.pictures.borrow_mut().tap(key);
        match tap {
            Tap::Nothing => {}
            Tap::Open(file) => picture_view::open(thread, &file, tile.as_deref().map(|tile| -> &UIView { tile })),
            Tap::Again => {
                if let Some(tile) = tile {
                    dress(&tile, Some(&Held::Coming));
                }
                self.fetch(thread);
            }
        }
    }

    fn tile_of(&self, key: Key) -> Option<Retained<UIButton>> {
        self.tiles.borrow().get(&key).and_then(Weak::load)
    }

    fn fetch(&self, thread: &ThreadController) {
        loop {
            let next = self.pictures.borrow_mut().next();
            let Some(key) = next else { return };
            let want = Want::Picture {
                session: thread.session(),
                entry: key.0,
                index: key.1,
            };
            let weak = Weak::from(thread);
            let demo = thread.ivars().demo;
            remote::fetch_while(thread.mtm(), want, demo, remote::watch(thread), move |_, found| {
                if let Some(thread) = weak.load() {
                    thread.ivars().strips.came(&thread, key, found.ok());
                }
            });
        }
    }

    fn came(&self, thread: &ThreadController, key: Key, found: Option<Detail>) {
        let Some(Detail::Picture(picture)) = found else {
            return self.keep(thread, key, None);
        };
        let done = later(thread, move |thread: &ThreadController, made| {
            thread.ivars().strips.keep(thread, key, made);
        });
        crate::worker::run("companion-picture", move || done(received(&picture)));
    }

    /// Shows picture `key` as `made`, or that it did not come, and fetches the next.
    fn keep(&self, thread: &ThreadController, key: Key, made: Option<(PathBuf, Shared)>) {
        let made = made.map(|(file, thumb)| (file, thumb.0));
        self.pictures.borrow_mut().came(key, made);
        if let Some(tile) = self.tile_of(key) {
            dress(&tile, self.pictures.borrow().get(key));
        }
        self.fetch(thread);
    }
}

/// Shows on `tile` how far its picture got.
fn dress(tile: &UIButton, held: Option<&Held<Thumb>>) {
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
    let name = format!("picture-{}", NSUUID::UUID().UUIDString());
    let saved = save(picture, &std::env::temp_dir(), &name);
    let file = saved
        .inspect_err(|why| crate::diag::failed("keeping an agent's picture", why))
        .ok()?;
    crate::protected::protect(&file);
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
