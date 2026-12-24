//! The settings window as macOS's own: the areas in a sidebar, the chosen one's page beside it, scrolling when it is
//! taller than the window; the window's title names the page for the Window menu and VoiceOver but does not show.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSFont, NSFontAttributeName, NSImageScaling, NSImageView, NSScrollView, NSSplitViewController,
    NSSplitViewItem, NSStringDrawing, NSTabViewController, NSTabViewControllerTabStyle, NSTabViewItem, NSTableCellView,
    NSTableColumn, NSTableView, NSTableViewStyle, NSView, NSViewController, NSViewControllerTransitionOptions,
    NSWindow, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{NSDictionary, NSEdgeInsets, NSIndexSet, NSObjectProtocol, NSPoint, NSSize, NSString};
use splat_i18n::t;

use crate::commit_message;
use crate::form::{MARGIN, WIDTH};
use crate::general::{self, SettingsController};
use crate::predict::{self, PredictionShown};
use crate::state::{Changed, Shown, State};
use ide_ui_common::source::{TableRows, TableSource};
use ide_ui_common::ui_size::{self, Aspect};
use ide_ui_common::util::{Observation, activate, fixed_size, label, ns};

/// The settings window with its controller, its sidebar and the tab of edit prediction.
pub(crate) struct SettingsWindow {
    window: Retained<NSWindow>,
    pub(crate) controller: Retained<SettingsController>,
    pub(crate) sidebar: Retained<Sidebar>,
    pub(crate) prediction: PredictionShown,
    /// The watches that keep what the pages build later at the interface size.
    _watches: Vec<Observation>,
}

impl SettingsWindow {
    /// Shows on every page but the one of edit prediction what the settings hold now.
    fn reload_pages(&self, state: &State) {
        let controller = &self.controller;
        controller.reload();
        controller.ivars().server.reload();
        controller.ivars().editor.reload();
        controller.ivars().terminal.reload();
        controller.ivars().shortcuts.reload();
        controller.ivars().ci.reload();
        controller.ivars().agents.reload(state);
        controller.ivars().orders.reload();
        controller.ivars().agent.reload();
        controller.ivars().servers.reload();
        #[cfg(feature = "dictation")]
        controller.ivars().dictation.reload();
    }
}

impl Shown for SettingsWindow {
    fn window(&self) -> &NSWindow {
        &self.window
    }

    fn show(&self, state: &State) {
        self.reload_pages(state);
        self.window.makeKeyAndOrderFront(None);
        self.sidebar.follow_pages();
        self.sidebar.align();
    }

    fn select(&self, index: isize) {
        self.sidebar.select(index);
    }

    fn reload(&self, state: &State, changed: Changed) {
        let controller = &self.controller;
        match changed {
            Changed::Everything => {
                self.reload_pages(state);
                commit_message::reload(&controller.ivars().agent.ivars().commit_message);
                predict::reload(&self.prediction);
            }
            Changed::General => {
                controller.reload();
                controller.ivars().editor.reload();
                controller.ivars().terminal.reload();
                controller.ivars().shortcuts.reload();
                controller.ivars().agents.show_offers();
            }
            Changed::Agents => controller.ivars().agents.reload(state),
            Changed::Ci => controller.ivars().ci.reload(),
            Changed::Prediction => predict::reload(&self.prediction),
        }
    }

    fn servers_found(&self, lines: Vec<(String, String)>) {
        self.controller.ivars().servers.found(lines);
    }

    #[cfg(feature = "selftest")]
    fn built(&self) -> &SettingsWindow {
        self
    }
}

/// The settings window built with every page.
pub(crate) fn build(state: &Rc<State>, mtm: MainThreadMarker) -> SettingsWindow {
    let prediction = PredictionShown::default();
    let controller = SettingsController::new(state, mtm);
    let ivars = controller.ivars();
    let mut pages = vec![
        Page::of(general::view(mtm, &controller), t("Allgemein"), "gearshape"),
        Page::of(ivars.server.view(), t("Server"), "server.rack"),
        Page::of(
            ivars.editor.view(),
            t("Editor"),
            "chevron.left.forwardslash.chevron.right",
        ),
        Page::of(ivars.terminal.view(), t("Terminal"), "terminal"),
        Page::of(ivars.shortcuts.view(), t("Tastenkürzel"), "command"),
        Page::of(ivars.ci.view(), t("CI"), "checkmark.seal"),
        Page::of(ivars.agents.view(state), t("Agenten"), "person.2"),
        Page::of(
            ivars.orders.view(),
            t("Software Factory"),
            ide_ui_common::util::FACTORY_SYMBOL,
        ),
        Page::of(ivars.agent.view(), t("Eigener Agent"), "sparkles"),
        Page::of(ivars.servers.view(), t("Sprachserver"), "curlybraces"),
    ];
    #[cfg(feature = "dictation")]
    pages.push(Page::of(ivars.dictation.view(), t("Diktat"), "mic"));
    pages.push(Page::of(
        predict::view(state, &prediction, mtm),
        t("Vorhersage"),
        "text.cursor",
    ));
    for page in &pages {
        ide_ui_common::scale::follow(&page.view);
    }
    let watches = pages
        .iter()
        .map(|page| ide_ui_common::scale::watch(&page.view))
        .collect();
    let tabs = NSTabViewController::new(mtm);
    tabs.setTabStyle(NSTabViewControllerTabStyle::Unspecified);
    tabs.setTransitionOptions(NSViewControllerTransitionOptions::None);
    for page in &pages {
        add_page(&tabs, page);
    }
    let sidebar = Sidebar::new(mtm, &pages, &tabs);
    let split = NSSplitViewController::new(mtm);
    let list = NSViewController::new(mtm);
    list.setView(&sidebar.list_view(&pages));
    let titles: Rc<[&'static str]> = pages.iter().map(|page| page.title).collect();
    let side = NSSplitViewItem::sidebarWithViewController(&list);
    side.setCanCollapse(false);
    let widths = Rc::clone(&titles);
    ui_size::keep(&*side, Aspect::Length, move |side| {
        let width = sidebar_width(&widths);
        side.setMinimumThickness(width);
        side.setMaximumThickness(width);
    });
    split.addSplitViewItem(&side);
    let content = NSSplitViewItem::splitViewItemWithViewController(&tabs);
    ui_size::keep(&*content, Aspect::Length, |content| {
        content.setMinimumThickness(ui_size::scaled(PAGE_WIDTH))
    });
    split.addSplitViewItem(&content);
    let window = NSWindow::windowWithContentViewController(&split);
    window.setStyleMask(
        NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Resizable
            | NSWindowStyleMask::FullSizeContentView,
    );
    window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    window.setTitlebarAppearsTransparent(true);
    window.setContentSize(NSSize::new(natural_width(&titles), HEIGHT));
    follow_width(&window, titles);
    // SAFETY: Switching it off keeps AppKit from releasing the window behind Rust's back; the state owns it.
    unsafe { window.setReleasedWhenClosed(false) };
    sidebar.select(0);
    ui_size::keep(&*sidebar, Aspect::Layout, |sidebar| sidebar.align());
    window.center();
    SettingsWindow {
        window,
        controller,
        sidebar,
        prediction,
        _watches: watches,
    }
}

/// The window's width with the sidebar showing `titles` whole and a page beside it, at the interface size.
fn natural_width(titles: &[&str]) -> f64 {
    sidebar_width(titles) + ui_size::scaled(PAGE_WIDTH)
}

/// Keeps `window` no narrower than its sidebar and a page at the interface size, and as wide as they are while the user
/// did not widen it.
fn follow_width(window: &NSWindow, titles: Rc<[&'static str]>) {
    let shown = std::cell::Cell::new(natural_width(&titles));
    ui_size::keep(window, Aspect::Layout, move |window| {
        let width = natural_width(&titles);
        window.setContentMinSize(NSSize::new(width, MIN_HEIGHT));
        let size = window.contentRectForFrameRect(window.frame()).size;
        if size.width < width || (size.width - shown.get()).abs() < 1.0 {
            window.setContentSize(NSSize::new(width, size.height));
        }
        shown.set(width);
    });
}

/// The width of a page with its margins and the room of a scroller beside it.
const PAGE_WIDTH: f64 = WIDTH + 2.0 * MARGIN + 16.0;
const HEIGHT: f64 = 640.0;
const MIN_HEIGHT: f64 = 360.0;
/// The width of the sidebar's column of symbols and the room around it and its title.
const ICON: f64 = 20.0;
const ICON_GAP: f64 = 6.0;
const ROW_PADDING: f64 = 8.0;
/// The room a sidebar keeps around its rows, which macOS's own settings windows show.
const SIDEBAR_MARGIN: f64 = 28.0;
const SIDEBAR_MIN: f64 = 190.0;
/// The height of a sidebar row, as in macOS's own settings windows.
const SIDEBAR_ROW: f64 = 28.0;

/// A page of the settings window before it is added.
pub(crate) struct Page {
    view: Retained<NSView>,
    title: &'static str,
    image: &'static str,
}

impl Page {
    fn of(view: Retained<NSView>, title: &'static str, image: &'static str) -> Page {
        Page { view, title, image }
    }
}

/// The sidebar's width at which every page's title shows whole, at the interface size.
fn sidebar_width(titles: &[&str]) -> f64 {
    let font = ui_size::system(NSFont::systemFontSize());
    let attributes = NSDictionary::<NSString, AnyObject>::from_retained_objects(
        &[ide_ui_common::constant!(NSFontAttributeName)],
        &[font.into()],
    );
    let widest = titles
        .iter()
        // SAFETY: The attributes hold a font, as the method expects.
        .map(|title| unsafe { ns(title).sizeWithAttributes(Some(&attributes)) }.width)
        .fold(0.0, f64::max);
    (widest + ui_size::scaled(ICON + ICON_GAP + 2.0 * ROW_PADDING + SIDEBAR_MARGIN))
        .ceil()
        .max(ui_size::scaled(SIDEBAR_MIN))
}

/// Adds `page` as a tab, in a scroll view that shows it from its top.
fn add_page(tabs: &NSTabViewController, page: &Page) {
    let mtm = tabs.mtm();
    let document = ide_ui_common::util::flipped(mtm);
    let view = &page.view;
    document.addSubview(view);
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDrawsBackground(false);
    scroll.setDocumentView(Some(&document));
    document.setTranslatesAutoresizingMaskIntoConstraints(false);
    let clip = scroll.contentView();
    activate([
        view.topAnchor().constraintEqualToAnchor(&document.topAnchor()),
        view.bottomAnchor().constraintEqualToAnchor(&document.bottomAnchor()),
        view.centerXAnchor().constraintEqualToAnchor(&document.centerXAnchor()),
        view.leadingAnchor()
            .constraintGreaterThanOrEqualToAnchor(&document.leadingAnchor()),
        document.leadingAnchor().constraintEqualToAnchor(&clip.leadingAnchor()),
        document
            .trailingAnchor()
            .constraintEqualToAnchor(&clip.trailingAnchor()),
        document.topAnchor().constraintEqualToAnchor(&clip.topAnchor()),
    ]);
    let controller = NSViewController::new(mtm);
    controller.setView(&scroll);
    controller.setTitle(Some(&ns(page.title)));
    let item = NSTabViewItem::tabViewItemWithViewController(&controller);
    item.setLabel(&ns(page.title));
    tabs.addTabViewItem(&item);
}

pub(crate) struct SidebarIvars {
    titles: Vec<&'static str>,
    images: Vec<&'static str>,
    tabs: Retained<NSTabViewController>,
    table: std::cell::OnceCell<Retained<NSTableView>>,
    scroll: std::cell::OnceCell<Retained<NSScrollView>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Sidebar` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDESettingsSidebar"]
    #[ivars = SidebarIvars]
    pub(crate) struct Sidebar;

    unsafe impl NSObjectProtocol for Sidebar {}
);

impl Sidebar {
    fn new(mtm: MainThreadMarker, pages: &[Page], tabs: &NSTabViewController) -> Retained<Sidebar> {
        let this = Self::alloc(mtm).set_ivars(SidebarIvars {
            titles: pages.iter().map(|page| page.title).collect(),
            images: pages.iter().map(|page| page.image).collect(),
            tabs: tabs.retain(),
            table: std::cell::OnceCell::new(),
            scroll: std::cell::OnceCell::new(),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// The sidebar's list of `pages` in its scroll view.
    fn list_view(&self, pages: &[Page]) -> Retained<NSView> {
        let mtm = self.mtm();
        let table = NSTableView::new(mtm);
        table.setStyle(NSTableViewStyle::SourceList);
        ui_size::follow_rows(&table, SIDEBAR_ROW);
        table.setHeaderView(None);
        table.addTableColumn(&NSTableColumn::initWithIdentifier(
            NSTableColumn::alloc(mtm),
            &ns("page"),
        ));
        table.setAllowsEmptySelection(false);
        table.setAccessibilityLabel(Some(&ns(t("Einstellungen"))));
        let rows = TableRows::new(
            |me: &Self, _| me.ivars().titles.len(),
            |me, _, _, row| {
                let ivars = me.ivars();
                Some(sidebar_cell(me.mtm(), ivars.titles.get(row)?, ivars.images.get(row)?))
            },
        )
        .on_selection(Self::follow);
        TableSource::attach(&table, self, rows);
        let _ = self.ivars().table.set(table.clone());
        let scroll = NSScrollView::new(mtm);
        scroll.setDocumentView(Some(&table));
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setDrawsBackground(false);
        scroll.setAutomaticallyAdjustsContentInsets(false);
        let _ = self.ivars().scroll.set(scroll.clone());
        table.reloadData();
        debug_assert_eq!(table.numberOfRows(), isize::try_from(pages.len()).unwrap_or(0));
        let view = NSView::new(mtm);
        view.addSubview(&scroll);
        scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
        activate([
            scroll.topAnchor().constraintEqualToAnchor(&view.topAnchor()),
            scroll.bottomAnchor().constraintEqualToAnchor(&view.bottomAnchor()),
            scroll.leadingAnchor().constraintEqualToAnchor(&view.leadingAnchor()),
            scroll.trailingAnchor().constraintEqualToAnchor(&view.trailingAnchor()),
        ]);
        view
    }

    /// Shows the page at `index` and marks it in the sidebar.
    pub(crate) fn select(&self, index: isize) {
        if let Some(table) = self.ivars().table.get() {
            let rows = NSIndexSet::indexSetWithIndex(usize::try_from(index).unwrap_or(0));
            table.selectRowIndexes_byExtendingSelection(&rows, false);
        }
        self.follow();
    }

    /// Moves the list so that the top of the first row's selection meets the top of the letters of the page's first
    /// heading; a source list's own room above its rows differs between an active window and an inactive one.
    pub(crate) fn align(&self) {
        let ivars = self.ivars();
        let (Some(table), Some(scroll)) = (ivars.table.get(), ivars.scroll.get()) else {
            return;
        };
        let Some(window) = table.window() else { return };
        if let Some(content) = window.contentView() {
            content.layoutSubtreeIfNeeded();
        }
        let Some(page) = ivars
            .tabs
            .tabViewItems()
            .iter()
            .next()
            .and_then(|item| item.viewController(self.mtm()))
            .and_then(|page| page.view().downcast::<NSScrollView>().ok())
        else {
            return;
        };
        let top = |view: &NSView| {
            let rect = view.convertRect_toView(view.bounds(), None);
            rect.origin.y + rect.size.height
        };
        let clip = page.contentView();
        let room_above_page = clip.contentInsets().top + ui_size::scaled(crate::form::TOP);
        let font = NSFont::boldSystemFontOfSize(ui_size::scaled(NSFont::systemFontSize()));
        let first_row = table.rectOfRow(0).origin.y;
        let inset = room_above_page + font.ascender() - font.capHeight() - first_row + top(scroll) - top(&page);
        scroll.setContentInsets(NSEdgeInsets {
            top: inset,
            left: 0.0,
            bottom: 0.0,
            right: 0.0,
        });
        let list = scroll.contentView();
        list.scrollToPoint(NSPoint::new(0.0, -inset));
        scroll.reflectScrolledClipView(&list);
    }

    /// Keeps at the interface size what the pages built since they were last followed.
    pub(crate) fn follow_pages(&self) {
        let mtm = self.mtm();
        for item in self.ivars().tabs.tabViewItems().iter() {
            if let Some(page) = item.viewController(mtm) {
                ide_ui_common::scale::follow(&page.view());
            }
        }
    }

    /// Shows the page the sidebar marks, and its name as the window's title.
    fn follow(&self) {
        let Some(table) = self.ivars().table.get() else { return };
        let row = table.selectedRow();
        let Some(title) = usize::try_from(row).ok().and_then(|n| self.ivars().titles.get(n)) else {
            return;
        };
        let tabs = &self.ivars().tabs;
        if tabs.selectedTabViewItemIndex() != row {
            tabs.setSelectedTabViewItemIndex(row);
            self.follow_pages();
        }
        if let Some(window) = table.window() {
            window.setTitle(&ns(title));
        }
    }
}

/// A sidebar row: the page's symbol and its title.
fn sidebar_cell(mtm: MainThreadMarker, title: &str, image: &str) -> Retained<NSView> {
    let cell = NSTableCellView::new(mtm);
    let icon = NSImageView::new(mtm);
    icon.setImage(sidebar_image(image, title).as_deref());
    icon.setImageScaling(NSImageScaling::ScaleNone);
    let text = label(mtm, title);
    cell.addSubview(&icon);
    cell.addSubview(&text);
    // SAFETY: Both are subviews of the cell, which keeps them.
    unsafe {
        cell.setImageView(Some(&icon));
        cell.setTextField(Some(&text));
    }
    icon.setTranslatesAutoresizingMaskIntoConstraints(false);
    text.setTranslatesAutoresizingMaskIntoConstraints(false);
    fixed_size(&icon, ICON, ICON);
    activate([
        icon.leadingAnchor().constraintEqualToAnchor(&cell.leadingAnchor()),
        icon.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
        text.leadingAnchor()
            .constraintEqualToAnchor_constant(&icon.trailingAnchor(), ICON_GAP),
        text.trailingAnchor()
            .constraintLessThanOrEqualToAnchor(&cell.trailingAnchor()),
        text.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
    ]);
    let cell = cell.into_super();
    ide_ui_common::scale::follow(&cell);
    cell
}

/// The point size of every sidebar symbol, the app's own among them, so none is scaled to the column.
const SYMBOL: f64 = 15.0;

/// The image `name` of a sidebar row at the size of the others, at the interface size; the rows are built anew at a
/// change.
fn sidebar_image(name: &str, description: &str) -> Option<Retained<objc2_app_kit::NSImage>> {
    ide_ui_common::util::symbol_at(name, description, ui_size::scaled(SYMBOL))
}

#[cfg(feature = "selftest")]
mod selftest_probe;
