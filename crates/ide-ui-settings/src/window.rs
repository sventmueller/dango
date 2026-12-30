//! The settings window as macOS's own: the areas in a sidebar, the chosen one's page beside it, scrolling when it is
//! taller than the window; the window's title names the page for the Window menu and VoiceOver but does not show.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::rc::{Retained, Weak};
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

use crate::form::{self, MARGIN, WIDTH};
use crate::general::{self, SettingsController};
use crate::predict::{self, PredictionShown};
use crate::state::{Changed, Shown, State};
use crate::writer;
use ide_ui_common::ground::{self, Part};
use ide_ui_common::panel::{PanelRow, tint_symbols};
use ide_ui_common::source::{TableRows, TableSource};
use ide_ui_common::theme;
use ide_ui_common::ui_size::{self, Aspect};
use ide_ui_common::util::{Observation, activate, fixed_size, label, ns, pin_edges};

/// The settings window with its controller, its sidebar and the tab of edit prediction.
pub(crate) struct SettingsWindow {
    window: Retained<NSWindow>,
    pub(crate) controller: Retained<SettingsController>,
    pub(crate) sidebar: Retained<Sidebar>,
    pub(crate) prediction: Rc<PredictionShown>,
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

    fn show_connectors(&self, server: Option<&str>) {
        self.select(crate::state::CONNECTORS_TAB);
        self.controller.ivars().connectors.show_server(server);
    }

    fn show_models(&self, server: Option<&str>) {
        self.select(crate::state::CONNECTORS_TAB);
        self.controller.ivars().connectors.show_models(server);
    }

    fn reload(&self, state: &State, changed: Changed) {
        let controller = &self.controller;
        match changed {
            Changed::Everything => {
                self.reload_pages(state);
                writer::reload(&controller.ivars().agent.ivars().commit_message);
                writer::reload(&controller.ivars().agents.ivars().rewriting);
                predict::reload(&self.prediction);
            }
            Changed::General => {
                controller.reload();
                controller.ivars().look.reload();
                controller.ivars().editor.reload();
                controller.ivars().terminal.reload();
                controller.ivars().shortcuts.reload();
                controller.ivars().agents.show_offers();
                controller.ivars().agents.show_app_tools(state);
            }
            Changed::Agents => controller.ivars().agents.reload(state),
            Changed::AppTools => controller.ivars().agents.show_app_tools(state),
            Changed::Ci => controller.ivars().ci.reload(),
            Changed::Tools => controller.ivars().servers.languages().changed(),
            Changed::Prediction => predict::reload(&self.prediction),
        }
    }

    fn tools_found(&self, rows: Vec<ide_lsp::Row>) {
        self.controller.ivars().servers.languages().found(rows);
    }

    fn license_key_told(&self, answer: Result<bool, ide_core::explain::Explained>) {
        self.controller.ivars().servers.languages().license_key_told(answer);
    }

    #[cfg(feature = "selftest")]
    fn built(&self) -> &SettingsWindow {
        self.sidebar.build_all();
        self
    }
}

/// The settings window; each page is built when it is first shown.
pub(crate) fn build(state: &Rc<State>, mtm: MainThreadMarker) -> SettingsWindow {
    let prediction = Rc::new(PredictionShown::default());
    let controller = SettingsController::new(state, mtm);
    let pages = pages(state, &controller, &prediction, mtm);
    let titles: Rc<[&'static str]> = pages.iter().map(|page| page.title).collect();
    let tabs = NSTabViewController::new(mtm);
    tabs.setTabStyle(NSTabViewControllerTabStyle::Unspecified);
    tabs.setTransitionOptions(NSViewControllerTransitionOptions::None);
    for page in &pages {
        add_page(&tabs, page);
    }
    let sidebar = Sidebar::new(mtm, pages, &tabs);
    let split = NSSplitViewController::new(mtm);
    let list = NSViewController::new(mtm);
    list.setView(&sidebar.list_view());
    ground::lay(&list.view(), Part::Sidebar);
    let side = NSSplitViewItem::sidebarWithViewController(&list);
    side.setCanCollapse(false);
    let widths = Rc::clone(&titles);
    ui_size::keep(&*side, Aspect::Length, move |side| {
        let width = sidebar_width(&widths);
        side.setMinimumThickness(width);
        side.setMaximumThickness(width);
    });
    split.addSplitViewItem(&side);
    let shown = NSViewController::new(mtm);
    shown.addChildViewController(&tabs);
    let holder = NSView::new(mtm);
    holder.addSubview(&tabs.view());
    pin_edges(&tabs.view(), &holder);
    ground::lay(&holder, Part::Window);
    shown.setView(&holder);
    let content = NSSplitViewItem::splitViewItemWithViewController(&shown);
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
    ground::prepare(&window);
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
    }
}

/// The pages in the order of the sidebar.
fn pages(
    state: &Rc<State>,
    controller: &Retained<SettingsController>,
    prediction: &Rc<PredictionShown>,
    mtm: MainThreadMarker,
) -> Vec<Page> {
    let of = |build: fn(&SettingsController) -> Retained<NSView>, title, image| {
        let controller = controller.clone();
        Page::of(mtm, move || Some(build(&controller)), title, image)
    };
    let (agents, agents_state) = (controller.clone(), Rc::downgrade(state));
    let (shown, state) = (Rc::clone(prediction), Rc::downgrade(state));
    vec![
        of(|c| general::view(c.mtm(), c), t("Allgemein"), "gearshape"),
        // „Darstellung“ alone is the View menu's name in every other language.
        of(
            |c| c.ivars().look.view(),
            form::plain(t("Darstellung:")),
            "paintpalette",
        ),
        of(
            |c| form::page(c.mtm(), &c.ivars().extensions.view(WIDTH)),
            t("Erweiterungen"),
            "puzzlepiece.extension",
        ),
        of(|c| c.ivars().connectors.view(), t("Konnektoren"), "powerplug.portrait"),
        of(|c| c.ivars().server.view(), t("Server"), "server.rack"),
        of(|c| c.ivars().central.view(), t("Zentrale"), "tray"),
        of(
            |c| c.ivars().mac_sources.view(),
            t("Mac-Quellen"),
            "calendar.badge.clock",
        ),
        of(|c| c.ivars().mac_control.view(), t("Mac-Bedienung"), "cursorarrow.rays"),
        of(
            |c| c.ivars().editor.view(),
            t("Editor"),
            "chevron.left.forwardslash.chevron.right",
        ),
        of(|c| c.ivars().terminal.view(), t("Terminal"), "terminal"),
        of(|c| c.ivars().shortcuts.view(), t("Tastenkürzel"), "command"),
        of(
            |c| {
                let view = c.ivars().ci.view();
                c.ivars().ci.reload();
                view
            },
            t("CI"),
            "checkmark.seal",
        ),
        Page::of(
            mtm,
            move || Some(agents.ivars().agents.view(&*agents_state.upgrade()?)),
            t("Agenten"),
            "person.2",
        ),
        of(
            |c| c.ivars().orders.view(),
            t("Software Factory"),
            ide_ui_common::util::FACTORY_SYMBOL,
        ),
        of(|c| c.ivars().agent.view(), t("Eigener Agent"), "sparkles"),
        of(
            |c| {
                let view = c.ivars().servers.view();
                c.ivars().servers.reload();
                view
            },
            t("Sprachen"),
            "curlybraces",
        ),
        #[cfg(feature = "dictation")]
        of(|c| c.ivars().dictation.view(), t("Diktat"), "mic"),
        Page::of(
            mtm,
            move || Some(predict::view(&state.upgrade()?, &shown, mtm)),
            t("Vorhersage"),
            "text.cursor",
        ),
    ]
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

type Build = Box<dyn FnOnce() -> Option<Retained<NSView>>>;

pub(crate) struct Page {
    title: &'static str,
    image: &'static str,
    /// What the page scrolls, empty until it is built.
    document: Retained<NSView>,
    build: RefCell<Option<Build>>,
    /// Keeps what the page builds later at the interface size.
    watch: RefCell<Option<Observation>>,
}

impl Page {
    fn of(
        mtm: MainThreadMarker,
        build: impl FnOnce() -> Option<Retained<NSView>> + 'static,
        title: &'static str,
        image: &'static str,
    ) -> Page {
        Page {
            title,
            image,
            document: ide_ui_common::util::flipped(mtm),
            build: RefCell::new(Some(Box::new(build))),
            watch: RefCell::new(None),
        }
    }

    /// Builds what the page shows, unless it is there.
    fn build(&self) {
        let build = self.build.borrow_mut().take();
        let Some(view) = build.and_then(|build| build()) else {
            return;
        };
        let document = &self.document;
        document.addSubview(&view);
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        activate([
            view.topAnchor().constraintEqualToAnchor(&document.topAnchor()),
            view.bottomAnchor().constraintEqualToAnchor(&document.bottomAnchor()),
            view.centerXAnchor().constraintEqualToAnchor(&document.centerXAnchor()),
            view.leadingAnchor()
                .constraintGreaterThanOrEqualToAnchor(&document.leadingAnchor()),
        ]);
        ide_ui_common::scale::follow(&view);
        *self.watch.borrow_mut() = Some(ide_ui_common::scale::watch(&view));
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
    let document = &page.document;
    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDrawsBackground(false);
    scroll.setDocumentView(Some(document));
    document.setTranslatesAutoresizingMaskIntoConstraints(false);
    let clip = scroll.contentView();
    activate([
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
    pages: Vec<Page>,
    tabs: Retained<NSTabViewController>,
    table: std::cell::OnceCell<Retained<NSTableView>>,
    scroll: std::cell::OnceCell<Retained<NSScrollView>>,
    /// Keeps the symbols in the theme's colours.
    watch: std::cell::OnceCell<Observation>,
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
    fn new(mtm: MainThreadMarker, pages: Vec<Page>, tabs: &NSTabViewController) -> Retained<Sidebar> {
        let this = Self::alloc(mtm).set_ivars(SidebarIvars {
            pages,
            tabs: tabs.retain(),
            table: std::cell::OnceCell::new(),
            scroll: std::cell::OnceCell::new(),
            watch: std::cell::OnceCell::new(),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// The sidebar's list of its pages in its scroll view.
    fn list_view(&self) -> Retained<NSView> {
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
            |me: &Self, _| me.ivars().pages.len(),
            |me, _, _, row| {
                let page = me.ivars().pages.get(row)?;
                Some(sidebar_cell(me.mtm(), page.title, page.image))
            },
        )
        .row_views(|_, table, _| Some(PanelRow::kept(table)))
        .on_row_added(|me, _, _| me.tint())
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
        let sidebar = Weak::from(self);
        let watch = theme::on_change(mtm, move || {
            if let Some(sidebar) = sidebar.load() {
                sidebar.tint();
            }
        });
        let _ = self.ivars().watch.set(watch);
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

    /// Gives the symbols the colours of those in the main window's bar; without a theme a source list has its own.
    fn tint(&self) {
        if let Some(table) = self.ivars().table.get() {
            tint_symbols(table);
        }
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
        self.tint();
        let row = table.selectedRow();
        let Some(page) = usize::try_from(row).ok().and_then(|n| self.ivars().pages.get(n)) else {
            return;
        };
        page.build();
        let tabs = &self.ivars().tabs;
        if tabs.selectedTabViewItemIndex() != row {
            tabs.setSelectedTabViewItemIndex(row);
            self.follow_pages();
        }
        if let Some(window) = table.window() {
            window.setTitle(&ns(page.title));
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
