//! The settings window: a tab per area in its toolbar, wide enough that no item moves into the overflow menu.

use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSFontAttributeName, NSImage, NSStringDrawing, NSTabViewController, NSTabViewControllerTabStyle, NSTabViewItem,
    NSView, NSViewController, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};
use splat_i18n::t;

use crate::general::{self, SettingsController};
use crate::{State, predict};
use ide_ui_common::util::{activate, guarded, ns, symbol};

/// The settings window and its controller, built with every tab.
pub(crate) fn build(state: &Rc<State>, mtm: MainThreadMarker) -> (Retained<NSWindow>, Retained<SettingsController>) {
    let controller = SettingsController::new(state, mtm);
    let tabs = NSTabViewController::new(mtm);
    tabs.setTabStyle(NSTabViewControllerTabStyle::Toolbar);
    let mut pages = vec![
        Page::of(general::view(state, mtm, &controller), t("Allgemein"), "gearshape"),
        Page::of(controller.ivars().terminal.view(), t("Terminal"), "terminal"),
        Page::of(controller.ivars().ci.view(), t("CI"), "checkmark.seal"),
        Page::of(controller.ivars().agents.view(state), t("Agenten"), "person.2"),
        Page::of(
            controller.ivars().orders.view(),
            t("Software Factory"),
            ide_ui_common::util::FACTORY_SYMBOL,
        ),
        Page {
            sized: true,
            ..Page::of(controller.ivars().agent.view(state), t("Eigener Agent"), "sparkles")
        },
        Page::of(controller.ivars().servers.view(), t("Sprachserver"), "curlybraces"),
    ];
    #[cfg(feature = "dictation")]
    pages.push(Page::of(controller.ivars().dictation.view(), t("Diktat"), "mic"));
    pages.push(Page::of(predict::view(state, mtm), t("Vorhersage"), "text.cursor"));
    let width = toolbar_width(&pages.iter().map(|page| page.title).collect::<Vec<_>>());
    for page in &pages {
        add_tab(&tabs, page, width);
    }
    let window = NSWindow::windowWithContentViewController(&tabs);
    window.setStyleMask(NSWindowStyleMask::Titled | NSWindowStyleMask::Closable);
    // SAFETY: Switching it off keeps AppKit from releasing the window behind Rust's back; the thread-local owns it.
    unsafe { window.setReleasedWhenClosed(false) };
    window.center();
    (window, controller)
}

/// A tab of the settings window before it is added.
struct Page {
    view: Retained<NSView>,
    title: &'static str,
    image: &'static str,
    /// Whether the view has the size of its frame rather than one its constraints give.
    sized: bool,
}

impl Page {
    fn of(view: Retained<NSView>, title: &'static str, image: &'static str) -> Page {
        Page {
            view,
            title,
            image,
            sized: false,
        }
    }
}

/// How much wider than its label a toolbar item of the settings style is, and how narrow it gets at least; read from
/// macOS 26's layout with a point to spare.
const ITEM_PADDING: f64 = 14.0;
const ITEM_MIN: f64 = 56.0;
/// The toolbar's margin at each end, which macOS keeps at about 7 points, with room to spare.
const TOOLBAR_MARGIN: f64 = 12.0;

/// The content width at which the toolbar shows an item for each of `titles` without moving any into its overflow
/// menu.
fn toolbar_width(titles: &[&str]) -> f64 {
    let font = ide_ui_common::style::small_system();
    let attributes = NSDictionary::<NSString, AnyObject>::from_retained_objects(
        &[ide_ui_common::constant!(NSFontAttributeName)],
        &[font.into()],
    );
    let items: f64 = titles
        .iter()
        // SAFETY: The attributes hold a font, as the method expects.
        .map(|title| unsafe { ns(title).sizeWithAttributes(Some(&attributes)) }.width)
        .map(|width| (width + ITEM_PADDING).max(ITEM_MIN))
        .sum();
    items + 2.0 * TOOLBAR_MARGIN
}

/// The edge length of the box the settings toolbar scales an image other than an SF Symbol to.
const TOOLBAR_IMAGE: f64 = 32.0;
/// The size at which the app's own symbol is as large and as bold as the toolbar's SF Symbols.
const OWN_SYMBOL: f64 = 20.0;

/// The image `name` of a toolbar item, the app's own symbol in a box the toolbar does not scale up.
fn toolbar_image(name: &str, description: &str) -> Option<Retained<NSImage>> {
    if !ide_ui_common::util::is_own_symbol(name) {
        return symbol(name, description);
    }
    let own = ide_ui_common::util::symbol_at(name, description, OWN_SYMBOL)?;
    let size = own.size();
    let origin = NSPoint::new((TOOLBAR_IMAGE - size.width) / 2.0, (TOOLBAR_IMAGE - size.height) / 2.0);
    let draw = block2::RcBlock::new(move |_: NSRect| -> Bool {
        guarded(Bool::NO, || {
            own.drawInRect(NSRect::new(origin, size));
            Bool::YES
        })
    });
    let image = NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(TOOLBAR_IMAGE, TOOLBAR_IMAGE), false, &draw);
    image.setTemplate(true);
    image.setAccessibilityDescription(Some(&ns(description)));
    Some(image)
}

/// Adds `page` as a tab whose content is at least `width` wide; a narrower view keeps its size, centred.
fn add_tab(tabs: &NSTabViewController, page: &Page, width: f64) {
    let mtm = tabs.mtm();
    let view = &page.view;
    let size = view.frame().size;
    let content = NSView::new(mtm);
    content.addSubview(view);
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    let mut constraints = vec![
        view.topAnchor().constraintEqualToAnchor(&content.topAnchor()),
        view.bottomAnchor().constraintEqualToAnchor(&content.bottomAnchor()),
        view.centerXAnchor().constraintEqualToAnchor(&content.centerXAnchor()),
        view.leadingAnchor()
            .constraintGreaterThanOrEqualToAnchor(&content.leadingAnchor()),
        content.widthAnchor().constraintGreaterThanOrEqualToConstant(width),
    ];
    if page.sized {
        constraints.push(view.widthAnchor().constraintEqualToConstant(size.width));
        constraints.push(view.heightAnchor().constraintEqualToConstant(size.height));
    }
    activate(constraints);
    let controller = NSViewController::new(mtm);
    controller.setPreferredContentSize(content.fittingSize());
    controller.setView(&content);
    controller.setTitle(Some(&ns(page.title)));
    let item = NSTabViewItem::tabViewItemWithViewController(&controller);
    item.setLabel(&ns(page.title));
    item.setImage(toolbar_image(page.image, page.title).as_deref());
    tabs.addTabViewItem(&item);
}
