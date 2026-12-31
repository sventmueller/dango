//! The grouped list the project screens are made of (Git, CI, files, an agent's changes): a [`Screen`] fetches what
//! it shows and hands the list its sections, whose rows open something, swipe or carry a context menu.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use ide_companion::deliver::Failure;
use ide_companion::{Detail, FileChange, Want};
use objc2::rc::{Retained, Weak};
use objc2::runtime::NSObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_core_foundation::CGPoint;
use objc2_foundation::{NSArray, NSIndexPath, NSInteger, NSObjectProtocol, NSString};
use objc2_ui_kit::{
    NSIndexPathUIKitAdditions, UIAction, UIBarButtonItem, UIContextMenuConfiguration, UIContextualAction,
    UIListContentConfiguration, UINavigationItemLargeTitleDisplayMode, UIResponder, UIScrollViewDelegate,
    UIScrollViewKeyboardDismissMode, UISwipeActionsConfiguration, UITableView, UITableViewCell,
    UITableViewCellAccessoryType, UITableViewController, UITableViewDataSource, UITableViewDelegate,
    UITableViewSelfSizingInvalidation, UITableViewStyle, UIView, UIViewController,
};

use crate::appearance::{cell, guarded, ns, symbol};
use crate::fetched::{Readings, unusable};
use crate::screen::{self, change_symbol, counts, split_path};
use crate::view_kit::activate;

/// What a list shows: it fetches its content and hands it to [`ListController::show`].
pub(crate) trait Screen {
    /// Fetches the content, and shows it in `list` once it is there.
    fn load(&self, list: &ListController);
    /// The Macs' snapshots changed, which a list showing what they carry follows.
    fn snapshots_changed(&self, list: &ListController, snapshots: &ide_companion::Snapshots) {
        let _ = (list, snapshots);
    }
    /// The list shows, or it left, such as for a screen that opened from it.
    fn shows(&self, list: &ListController, there: bool) {
        let _ = (list, there);
    }
}

pub(crate) type Tap = Rc<dyn Fn(&ListController)>;

pub(crate) struct Row {
    pub(crate) content: Retained<UIListContentConfiguration>,
    /// Stands within the row's margins in place of `content`, such as a field.
    pub(crate) view: Option<Retained<UIView>>,
    /// Stands at the end of the row, such as a switch.
    pub(crate) accessory: Option<Retained<UIView>>,
    /// Runs on a tap; the row shows a disclosure arrow when it opens a screen.
    pub(crate) tap: Option<Tap>,
    pub(crate) opens: bool,
    /// Shows a checkmark, as the chosen one of several rows.
    pub(crate) checked: bool,
    pub(crate) swipes: Vec<Retained<UIContextualAction>>,
    pub(crate) menu: Vec<Retained<UIAction>>,
}

impl Row {
    /// A row that only shows `content`.
    pub(crate) fn plain(content: Retained<UIListContentConfiguration>) -> Row {
        Row {
            content,
            view: None,
            accessory: None,
            tap: None,
            opens: false,
            checked: false,
            swipes: Vec::new(),
            menu: Vec::new(),
        }
    }

    /// A row that holds `view`.
    pub(crate) fn holding(mtm: MainThreadMarker, view: Retained<UIView>) -> Row {
        Row {
            view: Some(view),
            ..Row::plain(UIListContentConfiguration::cellConfiguration(mtm))
        }
    }

    /// A row showing `content` that does `tap`.
    pub(crate) fn tapped(
        content: Retained<UIListContentConfiguration>,
        tap: impl Fn(&ListController) + 'static,
    ) -> Row {
        Row {
            tap: Some(Rc::new(tap)),
            ..Row::plain(content)
        }
    }

    /// A row showing `content` that pushes what `open` makes on a tap.
    pub(crate) fn opening(
        content: Retained<UIListContentConfiguration>,
        open: impl Fn(&ListController) -> Option<Retained<UIViewController>> + 'static,
    ) -> Row {
        Row {
            tap: Some(Rc::new(move |list: &ListController| {
                if let Some(next) = open(list) {
                    list.push(&next, true);
                }
            })),
            opens: true,
            ..Row::plain(content)
        }
    }
}

impl Row {
    /// A changed file's row: its name, its added and removed lines and its folder, opening what `open` makes.
    pub(crate) fn file(
        mtm: MainThreadMarker,
        file: &FileChange,
        open: impl Fn(&ListController) -> Option<Retained<UIViewController>> + 'static,
    ) -> Row {
        let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
        let (name, folder) = split_path(&file.path);
        content.setText(Some(&ns(name)));
        content.setSecondaryAttributedText(Some(&counts(file.added, file.removed, folder)));
        let (name, tint) = change_symbol(file.change);
        symbol(&content, name, &tint);
        Row::opening(content, open)
    }
}

/// A group of rows with its header and footer.
#[derive(Default)]
pub(crate) struct Section {
    pub(crate) header: Option<String>,
    pub(crate) footer: Option<String>,
    pub(crate) rows: Vec<Row>,
}

pub(crate) struct Ivars {
    screen: OnceCell<Box<dyn Screen>>,
    sections: RefCell<Vec<Section>>,
    tools: RefCell<Vec<Retained<UIBarButtonItem>>>,
    /// What to open once the content is there, as `-open` asks.
    then: RefCell<Option<String>>,
    loaded: Cell<bool>,
    readings: RefCell<Readings>,
}

define_class!(
    // SAFETY: UITableViewController has no subclassing requirements and `ListController` does not implement Drop.
    #[unsafe(super(UITableViewController, UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionList"]
    #[ivars = Ivars]
    pub(crate) struct ListController;

    unsafe impl NSObjectProtocol for ListController {}

    impl ListController {
        #[unsafe(method(viewWillAppear:))]
        fn will_appear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewWillAppear: animated] };
            guarded((), || {
                self.show_tools(animated);
                self.shows(true);
            });
        }

        #[unsafe(method(viewDidDisappear:))]
        fn did_disappear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewDidDisappear: animated] };
            guarded((), || self.shows(false));
        }

        #[unsafe(method(viewWillDisappear:))]
        fn will_disappear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewWillDisappear: animated] };
            guarded((), || {
                if let Some(navigation) = self.navigationController() {
                    navigation.setToolbarHidden_animated(true, animated);
                }
            });
        }
    }

    unsafe impl UIScrollViewDelegate for ListController {}

    unsafe impl UITableViewDataSource for ListController {
        #[unsafe(method(numberOfSectionsInTableView:))]
        fn section_count(&self, _table: &UITableView) -> NSInteger {
            guarded(0, || count(self.ivars().sections.borrow().len()))
        }

        #[unsafe(method(tableView:numberOfRowsInSection:))]
        fn row_count(&self, _table: &UITableView, section: NSInteger) -> NSInteger {
            guarded(0, || count(self.with_section(section, |s| s.rows.len()).unwrap_or(0)))
        }

        #[unsafe(method_id(tableView:titleForHeaderInSection:))]
        fn header(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || self.with_section(section, |s| s.header.as_deref().map(ns)).flatten())
        }

        #[unsafe(method_id(tableView:titleForFooterInSection:))]
        fn footer(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || self.with_section(section, |s| s.footer.as_deref().map(ns)).flatten())
        }

        #[unsafe(method_id(tableView:cellForRowAtIndexPath:))]
        fn cell_at(&self, table: &UITableView, path: &NSIndexPath) -> Retained<UITableViewCell> {
            let mtm = self.mtm();
            guarded(UITableViewCell::new(mtm), || {
                self.with_row(path, |row| {
                    if let Some(view) = &row.view {
                        return holding(mtm, view);
                    }
                    let cell = cell(table, &row.content, row.opens, mtm);
                    cell.setAccessoryView(row.accessory.as_deref());
                    if row.checked {
                        cell.setAccessoryType(UITableViewCellAccessoryType::Checkmark);
                    }
                    cell
                })
                .unwrap_or_else(|| UITableViewCell::new(mtm))
            })
        }
    }

    unsafe impl UITableViewDelegate for ListController {
        #[unsafe(method(tableView:shouldHighlightRowAtIndexPath:))]
        fn highlights(&self, _table: &UITableView, path: &NSIndexPath) -> bool {
            guarded(false, || self.with_row(path, |row| row.tap.is_some()).unwrap_or(false))
        }

        #[unsafe(method(tableView:didSelectRowAtIndexPath:))]
        fn select(&self, table: &UITableView, path: &NSIndexPath) {
            guarded((), || {
                table.deselectRowAtIndexPath_animated(path, true);
                self.tap(path);
            });
        }

        #[unsafe(method_id(tableView:trailingSwipeActionsConfigurationForRowAtIndexPath:))]
        fn swipes(&self, _table: &UITableView, path: &NSIndexPath) -> Option<Retained<UISwipeActionsConfiguration>> {
            guarded(None, || {
                self.with_row(path, |row| screen::swipes(self.mtm(), &row.swipes))
                    .flatten()
            })
        }

        #[unsafe(method_id(tableView:contextMenuConfigurationForRowAtIndexPath:point:))]
        fn menu(
            &self,
            _table: &UITableView,
            path: &NSIndexPath,
            _point: CGPoint,
        ) -> Option<Retained<UIContextMenuConfiguration>> {
            guarded(None, || {
                self.with_row(path, |row| screen::menu(self.mtm(), row.menu.clone()))
                    .flatten()
            })
        }
    }
);

/// A cell with `view` within its margins.
fn holding(mtm: MainThreadMarker, view: &UIView) -> Retained<UITableViewCell> {
    let cell = UITableViewCell::new(mtm);
    let content = cell.contentView();
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    content.addSubview(view);
    let guide = content.layoutMarginsGuide();
    activate(&[
        view.topAnchor().constraintEqualToAnchor(&guide.topAnchor()),
        view.bottomAnchor().constraintEqualToAnchor(&guide.bottomAnchor()),
        view.leadingAnchor().constraintEqualToAnchor(&guide.leadingAnchor()),
        view.trailingAnchor().constraintEqualToAnchor(&guide.trailingAnchor()),
    ]);
    cell
}

/// What of `view` takes the keyboard's input now.
fn writer(view: &UIView) -> Option<Retained<UIView>> {
    if view.isFirstResponder() {
        return Some(view.retain());
    }
    view.subviews().iter().find_map(|view| writer(&view))
}

fn count(n: usize) -> NSInteger {
    NSInteger::try_from(n).unwrap_or(NSInteger::MAX)
}

impl ListController {
    /// A list titled `title` showing what `screen` fetches; it starts fetching at once.
    pub(crate) fn new(mtm: MainThreadMarker, title: &str, screen: impl Screen + 'static) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            screen: OnceCell::new(),
            sections: RefCell::new(Vec::new()),
            tools: RefCell::new(Vec::new()),
            then: RefCell::new(None),
            loaded: Cell::new(false),
            readings: RefCell::default(),
        });
        // SAFETY: `initWithStyle:` is UITableViewController's designated initializer and the ivars are set.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithStyle: UITableViewStyle::InsetGrouped] };
        this.setHidesBottomBarWhenPushed(true);
        this.setTitle(Some(&ns(title)));
        this.navigationItem()
            .setLargeTitleDisplayMode(UINavigationItemLargeTitleDisplayMode::Always);
        let _ = this.ivars().screen.set(Box::new(screen));
        if let Some(table) = this.tableView() {
            table.setSelfSizingInvalidation(UITableViewSelfSizingInvalidation::EnabledIncludingConstraints);
            table.setKeyboardDismissMode(UIScrollViewKeyboardDismissMode::Interactive);
            let weak = Weak::from(&*this);
            screen::refresher(&table, move || {
                if let Some(this) = weak.load() {
                    this.reload(false);
                }
            });
        }
        this.reload(true);
        this
    }

    fn shows(&self, there: bool) {
        if let Some(screen) = self.ivars().screen.get() {
            screen.shows(self, there);
        }
    }

    /// Hands the Macs' new `snapshots` to the screen.
    pub(crate) fn snapshots_changed(&self, snapshots: &ide_companion::Snapshots) {
        if let Some(screen) = self.ivars().screen.get() {
            screen.snapshots_changed(self, snapshots);
        }
    }

    /// Fetches the content again; `cover` shows the waiting state, which the pull's own spinner makes unneeded.
    pub(crate) fn reload(&self, cover: bool) {
        if cover && !self.ivars().loaded.get() {
            screen::loading(self);
        }
        if let Some(screen) = self.ivars().screen.get() {
            screen.load(self);
        }
    }

    /// Reads `want`, or asks the demo, and hands the answer to `show` unless a newer reading started meanwhile.
    pub(crate) fn fetch(&self, want: Want, demo: bool, show: impl FnOnce(&Self, Result<Detail, Failure>) + 'static) {
        let reading = self.ivars().readings.borrow_mut().start();
        screen::load(self, self.mtm(), want, demo, move |this: &Self, found| {
            if this.ivars().readings.borrow().newest(reading) {
                show(this, found);
            }
        });
    }

    pub(crate) fn show(&self, sections: Vec<Section>) {
        self.ivars().loaded.set(true);
        let before = self.ivars().sections.replace(sections);
        let writer = (before.iter().flat_map(|section| &section.rows)).find_map(|row| writer(row.view.as_deref()?));
        screen::clear(self);
        self.redraw();
        if let (Some(writer), Some(table)) = (writer, self.tableView()) {
            // A field keeps the keyboard although its row was drawn anew.
            table.layoutIfNeeded();
            writer.becomeFirstResponder();
        }
    }

    /// Shows why `found` brought nothing to list, with a button to fetch again.
    pub(crate) fn fail(&self, found: Result<Detail, Failure>) {
        self.fail_because(&unusable(found));
    }

    /// Shows `why` there is nothing to list, with a button to fetch again.
    pub(crate) fn fail_because(&self, why: &str) {
        self.ivars().loaded.set(false);
        self.ivars().sections.borrow_mut().clear();
        self.redraw();
        let weak = Weak::from(self);
        screen::failed(self, why, move || {
            if let Some(this) = weak.load() {
                this.reload(true);
            }
        });
    }

    /// Shows SF Symbol `symbol` and `text` instead of rows.
    pub(crate) fn nothing(&self, symbol: &str, text: &str, secondary: Option<&str>) {
        self.ivars().loaded.set(true);
        self.ivars().sections.borrow_mut().clear();
        self.redraw();
        screen::empty(self, symbol, text, secondary);
    }

    /// Whether rows show, rather than a waiting, failed or empty state.
    pub(crate) fn has_rows(&self) -> bool {
        !self.ivars().sections.borrow().is_empty()
    }

    fn redraw(&self) {
        if let Some(table) = self.tableView() {
            screen::refreshed(&table);
            table.reloadData();
        }
    }

    /// Puts `items` into the toolbar, which shows while there are any.
    pub(crate) fn set_tools(&self, items: Vec<Retained<UIBarButtonItem>>) {
        *self.ivars().tools.borrow_mut() = items;
        if self.viewIfLoaded().is_some_and(|v| v.window().is_some()) {
            self.show_tools(true);
        }
    }

    fn show_tools(&self, animated: bool) {
        let tools = self.ivars().tools.borrow();
        self.setToolbarItems_animated(Some(&NSArray::from_retained_slice(&tools)), animated);
        if let Some(navigation) = self.navigationController() {
            navigation.setToolbarHidden_animated(tools.is_empty(), animated);
        }
    }

    /// Opens `path` once the content is there, as `-open` asks.
    pub(crate) fn then(&self, path: &str) {
        *self.ivars().then.borrow_mut() = Some(path.to_owned());
    }

    /// What `-open` asked to open, once.
    pub(crate) fn take_then(&self) -> Option<String> {
        self.ivars().then.borrow_mut().take()
    }

    pub(crate) fn push(&self, next: &UIViewController, animated: bool) {
        if let Some(navigation) = self.navigationController() {
            navigation.pushViewController_animated(next, animated);
        }
    }

    /// A callback for UIKit that runs `f` with the list while it exists.
    pub(crate) fn hold(&self, f: impl Fn(&ListController) + 'static) -> impl Fn() + 'static {
        let weak = Weak::from(self);
        move || {
            if let Some(this) = weak.load() {
                f(&this);
            }
        }
    }

    fn tap(&self, path: &NSIndexPath) {
        // Cloned out, as the tap may show new sections.
        let tap = self.with_row(path, |row| row.tap.clone()).flatten();
        if let Some(tap) = tap {
            tap(self);
        }
    }

    fn with_section<T>(&self, section: NSInteger, f: impl FnOnce(&Section) -> T) -> Option<T> {
        let sections = self.ivars().sections.borrow();
        sections.get(usize::try_from(section).ok()?).map(f)
    }

    fn with_row<T>(&self, path: &NSIndexPath, f: impl FnOnce(&Row) -> T) -> Option<T> {
        self.with_section(path.section(), |s| s.rows.get(usize::try_from(path.row()).ok()?).map(f))
            .flatten()
    }
}
