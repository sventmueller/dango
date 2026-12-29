//! The first screen: what needs the user across every Mac (E256) and what works, then the workspaces open on the user's Macs, one
//! section per Mac.

mod asked;
mod manage;
mod rows;
mod servers;

use std::cell::RefCell;
use std::rc::Rc;

use dispatch2::{DispatchQueue, MainThreadBound};
use ide_base::reading::{Ended, Reading};
use ide_cloud::CloudError;

use ide_companion::{Demo, Notice, Publication, Snapshots, Workspace};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::{
    NSArray, NSIndexPath, NSInteger, NSNotification, NSNotificationCenter, NSObjectProtocol, NSString,
};
use objc2_ui_kit::{
    NSIndexPathUIKitAdditions, NSObjectUIAccessibility, UIApplication, UIApplicationState, UIBarButtonItem,
    UIBarButtonItemStyle, UIControlEvents, UIImage, UINavigationController, UIRefreshControl, UIResponder,
    UIScrollViewDelegate, UITableView, UITableViewCell, UITableViewController, UITableViewDataSource,
    UITableViewDelegate, UITableViewStyle, UIViewController,
};
use splat_i18n::t;

use crate::appearance::{guarded, ns};
use crate::context::with_cloud;
use crate::link;
use crate::order::OrderController;
use crate::records::Published;
use crate::screen;
use crate::sessions::SessionsController;
use crate::signals::CHANGED;
use crate::staleness::footer::{self, Aged, Footer};
use crate::thread::ThreadController;
use crate::workspaces_model::listing::{Listing, Row, no_longer_waiting};
use crate::workspaces_model::opening::{Opening, Openings, Shown};
use crate::workspaces_model::records::Records;

pub(crate) struct Ivars {
    /// The fixed demo workspaces instead of the Macs' snapshots.
    demo: bool,
    /// The machines' snapshots the list shows, and what is known of each.
    shown: RefCell<Rc<Snapshots>>,
    listing: RefCell<Listing>,
    records: RefCell<Records>,
    openings: RefCell<Openings>,
    /// What the last read of iCloud that failed said.
    unreachable: RefCell<Option<String>>,
    /// The query for every Mac's snapshot.
    reading: RefCell<Reading<()>>,
    /// What the widget shows, so the same content does not redraw it.
    widget: RefCell<Option<ide_companion::WidgetState>>,
    /// The agents' four-coloured symbols drawn so far.
    drawn: RefCell<crate::appearance::Drawn>,
    footer: Footer,
}

define_class!(
    // SAFETY: UITableViewController has no subclassing requirements and `WorkspacesController` does not implement Drop.
    #[unsafe(super(UITableViewController, UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionWorkspaces"]
    #[ivars = Ivars]
    pub(crate) struct WorkspacesController;

    unsafe impl NSObjectProtocol for WorkspacesController {}

    impl WorkspacesController {
        #[unsafe(method(refresh:))]
        fn refresh(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                footer::pulled(sender);
                self.load();
            });
        }

        #[unsafe(method(viewDidAppear:))]
        fn did_appear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewDidAppear: animated] };
            guarded((), || footer::keep_current(self));
        }

        #[unsafe(method(refreshMacs:))]
        fn refresh_macs(&self, _sender: Option<&AnyObject>) {
            // Also while another screen is in front, since the widget shows what this reading finds.
            guarded((), || self.load());
        }

        #[unsafe(method(macPushed:))]
        fn mac_pushed(&self, notification: &NSNotification) {
            guarded((), || {
                let record = notification.object();
                match record.as_deref().and_then(|record| record.downcast_ref::<NSString>()) {
                    Some(record) if self.ivars().openings.borrow().read() => self.load_one(&record.to_string()),
                    _ => self.load(),
                }
            });
        }

        #[unsafe(method(reachChanged:))]
        fn reach_changed(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if !self.expire() && let Some(table) = self.tableView() {
                    table.reloadData();
                }
            });
        }

        #[unsafe(method(openSettings:))]
        fn open_settings(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(navigation) = self.navigationController() {
                    navigation.pushViewController_animated(&crate::settings::controller(self.mtm(), Rc::new(self.asked())), true);
                }
            });
        }
    }

    unsafe impl UIScrollViewDelegate for WorkspacesController {}

    unsafe impl UITableViewDataSource for WorkspacesController {
        #[unsafe(method(numberOfSectionsInTableView:))]
        fn section_count(&self, _table: &UITableView) -> NSInteger {
            guarded(0, || count(self.ivars().listing.borrow().sections()))
        }

        #[unsafe(method(tableView:numberOfRowsInSection:))]
        fn row_count(&self, _table: &UITableView, section: NSInteger) -> NSInteger {
            guarded(0, || count(self.ivars().listing.borrow().rows(index(section))))
        }

        #[unsafe(method_id(tableView:titleForHeaderInSection:))]
        fn header(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || self.ivars().listing.borrow().title(index(section)).map(ns))
        }

        #[unsafe(method_id(tableView:titleForFooterInSection:))]
        fn footer(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || self.footer_text(index(section)).map(ns))
        }

        #[unsafe(method_id(tableView:cellForRowAtIndexPath:))]
        fn cell_at(&self, table: &UITableView, path: &NSIndexPath) -> Retained<UITableViewCell> {
            let mtm = self.mtm();
            guarded(UITableViewCell::new(mtm), || self.row(table, path, mtm))
        }
    }

    unsafe impl UITableViewDelegate for WorkspacesController {
        #[unsafe(method(tableView:didSelectRowAtIndexPath:))]
        fn select(&self, table: &UITableView, path: &NSIndexPath) {
            guarded((), || {
                table.deselectRowAtIndexPath_animated(path, true);
                match self.row_at(path) {
                    Some(Row::Lead(item)) => {
                        self.reveal(&item.workspace, item.session.as_ref().map(|s| s.id.as_str()));
                    }
                    Some(Row::Workspace(workspace)) => self.push(&workspace, None, true),
                    Some(Row::Create(target)) => self.create_on(target),
                    None => {}
                }
            });
        }

        #[unsafe(method_id(tableView:contextMenuConfigurationForRowAtIndexPath:point:))]
        fn menu(
            &self,
            _table: &UITableView,
            path: &NSIndexPath,
            _point: objc2_core_foundation::CGPoint,
        ) -> Option<Retained<objc2_ui_kit::UIContextMenuConfiguration>> {
            guarded(None, || self.menu_of(path))
        }
    }
);

/// UIKit's `at` as an index, past every section or row where it is none.
fn index(at: NSInteger) -> usize {
    usize::try_from(at).unwrap_or(usize::MAX)
}

fn count(n: usize) -> NSInteger {
    NSInteger::try_from(n).unwrap_or(NSInteger::MAX)
}

impl WorkspacesController {
    pub(crate) fn new(mtm: MainThreadMarker, demo: bool) -> Retained<Self> {
        let shown = if demo && !crate::context::launched_with("-demo-empty") {
            Demo.snapshots()
        } else {
            Snapshots::default()
        };
        let this = Self::alloc(mtm).set_ivars(Ivars {
            demo,
            listing: RefCell::new(Listing::of(&shown)),
            shown: RefCell::new(Rc::new(shown)),
            records: RefCell::new(Records::new(ide_product::NAME)),
            openings: RefCell::new(if demo { Openings::Read } else { Openings::Awaits(None) }),
            unreachable: RefCell::new(None),
            reading: RefCell::new(Reading::new(())),
            widget: RefCell::default(),
            drawn: RefCell::default(),
            footer: Footer::new(mtm, demo),
        });
        // SAFETY: `initWithStyle:` is UITableViewController's designated initializer and the ivars are set.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithStyle: UITableViewStyle::InsetGrouped] };
        this.setTitle(Some(&ns(t("Arbeitsbereiche"))));
        this.navigationItem()
            .setRightBarButtonItem(Some(&crate::voice::button(mtm)));
        // SAFETY: the controller answers `openSettings:` and owns the item through its navigation item.
        let settings = unsafe {
            UIBarButtonItem::initWithImage_style_target_action(
                UIBarButtonItem::alloc(mtm),
                UIImage::systemImageNamed(&ns("gearshape")).as_deref(),
                UIBarButtonItemStyle::Plain,
                Some(&this),
                Some(sel!(openSettings:)),
            )
        };
        settings.setAccessibilityLabel(Some(&ns(t("Einstellungen"))), mtm);
        this.navigationItem().setLeftBarButtonItem(Some(&settings));
        if !demo {
            let control = UIRefreshControl::new(mtm);
            // SAFETY: the controller answers `refresh:` and outlives its own table's control.
            unsafe {
                control.addTarget_action_forControlEvents(Some(&this), sel!(refresh:), UIControlEvents::ValueChanged);
            }
            this.setRefreshControl(Some(&control));
            // SAFETY: the controller answers `refresh:`; the center holds observers weakly since iOS 9.
            unsafe {
                NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                    &this,
                    sel!(refresh:),
                    Some(&NSString::from_str(CHANGED)),
                    None,
                );
                NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                    &this,
                    sel!(refreshMacs:),
                    Some(&NSString::from_str(crate::signals::REFRESH_MACS)),
                    None,
                );
                NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                    &this,
                    sel!(macPushed:),
                    Some(&NSString::from_str(crate::signals::MAC_PUSHED)),
                    None,
                );
                NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                    &this,
                    sel!(reachChanged:),
                    Some(&NSString::from_str(crate::mac_reach::REACH)),
                    None,
                );
            }
            this.show_kept();
        }
        if demo {
            this.show_empty();
        }
        this
    }

    fn demo(&self) -> bool {
        self.ivars().demo
    }

    /// The agent accounts the Macs offer, each with the name of its section.
    fn offered_accounts(&self) -> Vec<(String, ide_companion::Accounts)> {
        if self.ivars().demo {
            return Demo.accounts();
        }
        self.ivars().shown.borrow().accounts()
    }

    /// Asks CloudKit for every Mac's snapshot and shows them when they arrive.
    fn load(&self) {
        self.expire();
        // Reads of a server that overlap are one, so a paired server never waits for iCloud's answer.
        self.load_direct();
        let Some(ticket) = self.ivars().reading.borrow_mut().begin() else {
            return;
        };
        self.take_grants();
        let mtm = self.mtm();
        let this = MainThreadBound::new(Weak::from(self), mtm);
        let mut asked = Some((ticket, this));
        with_cloud(mtm, |cloud| {
            let Some((ticket, this)) = asked.take() else { return };
            link::publications(cloud, move |found| {
                DispatchQueue::main().exec_async(move || {
                    let Some(mtm) = MainThreadMarker::new() else {
                        return;
                    };
                    if let Some(this) = this.get(mtm).load() {
                        guarded((), || {
                            let ended = this.ivars().reading.borrow_mut().end(&ticket);
                            this.show(found);
                            if ended == (Ended::Current { again: true }) {
                                this.load();
                            }
                        });
                    }
                });
            });
        });
        if asked.is_some() {
            self.ivars().reading.borrow_mut().abandon();
        }
    }

    /// Reads the snapshot of record `record` by name, as a push about it names it, and shows it; a query may not see
    /// the change yet. A read that fails falls back to the query.
    fn load_one(&self, record: &str) {
        // The Mac writes its snapshot often, which spares this iPhone a push for the user's yes there.
        if crate::direct::standing().is_some_and(|own| own.waits) {
            self.take_grants();
        }
        let mtm = self.mtm();
        let this = MainThreadBound::new(Weak::from(self), mtm);
        let name = record.to_owned();
        with_cloud(mtm, |cloud| {
            link::publication(cloud, record, move |found| {
                DispatchQueue::main().exec_async(move || {
                    let Some(mtm) = MainThreadMarker::new() else {
                        return;
                    };
                    if let Some(this) = this.get(mtm).load() {
                        guarded((), || match found {
                            Some(found) => {
                                this.ivars().footer.read();
                                this.take_in(&name, found);
                                footer::keep_current(&*this);
                            }
                            None => this.load(),
                        });
                    }
                });
            });
        });
    }

    /// Puts the snapshot of record `record` read by name into those shown, `None` taking it out.
    fn take_in(&self, record: &str, found: Option<Publication>) {
        let active = self.ivars().records.borrow_mut().take_in(record, found, now());
        self.show_active(active);
    }

    /// Drops expired instances even if the next CloudKit request fails.
    fn expire(&self) -> bool {
        let active = self.ivars().records.borrow_mut().expire(now());
        if let Some(active) = active {
            self.show_active(active);
            return true;
        }
        false
    }

    /// Shows why iCloud could not be read while nothing was read yet: the account, or what iCloud said.
    fn unread(&self, why: &CloudError) {
        footer::keep_current(self);
        self.expire();
        let account = t(
            "Die Arbeitsbereiche kommen über iCloud. Prüfe in den Einstellungen des iPhones, ob du mit deinem Apple Account angemeldet bist.",
        );
        let said = if why.cause() == ide_cloud::Cause::NoAccount {
            account.to_owned()
        } else {
            crate::icloud_error::say(why)
        };
        *self.ivars().unreachable.borrow_mut() = Some(said);
        self.show_unreachable();
        let alone = self.ivars().openings.borrow_mut().unread();
        if let Some(alone) = alone {
            self.show_opened(alone);
        }
    }

    /// Covers the list with why iCloud could not be read, if that is so and nothing was read yet.
    fn show_unreachable(&self) {
        if self.ivars().openings.borrow().read() {
            return;
        }
        if let Some(said) = &*self.ivars().unreachable.borrow() {
            screen::empty(
                self.as_super().as_super(),
                "icloud.slash",
                t("iCloud nicht erreichbar"),
                Some(&self.ivars().records.borrow().unreachable(said)),
            );
        }
    }

    fn show(&self, found: Result<Published, CloudError>) {
        if let Some(control) = self.refreshControl() {
            control.endRefreshing();
        }
        let found = match found {
            Ok(found) => found,
            Err(why) => return self.unread(&why),
        };
        self.ivars().footer.read();
        footer::keep_current(self);
        let active = self.ivars().records.borrow_mut().queried(found, now());
        self.show_active(active);
        self.show_lacks();
    }

    /// Says what the list may lack below it, or in its place while it is empty.
    fn show_lacks(&self) {
        let lacks = self.ivars().records.borrow().lacks();
        if !self.ivars().footer.set_note(lacks) {
            return;
        }
        footer::keep_current(self);
        if self.ivars().openings.borrow().read() {
            self.show_empty();
        } else {
            self.show_unreachable();
        }
    }

    fn show_active(&self, found: Snapshots) {
        let same = self.ivars().openings.borrow().read() && **self.ivars().shown.borrow() == found;
        self.tell_outbox(&found, !same);
        if same {
            return;
        }
        crate::context::set_abilities(self.mtm(), ide_companion::Abilities::of(&found));
        crate::notify::withdraw(
            (no_longer_waiting(&found).into_iter())
                .map(|session| (session, Vec::new()))
                .collect(),
        );
        *self.ivars().listing.borrow_mut() = Listing::of(&found);
        let found = Rc::new(found);
        *self.ivars().shown.borrow_mut() = Rc::clone(&found);
        crate::widget::publish(&crate::widget::state(&*found), &mut self.ivars().widget.borrow_mut());
        self.show_empty();
        if let Some(table) = self.tableView() {
            table.reloadData();
        }
        for navigation in self.navigations() {
            for shown in navigation.viewControllers() {
                if let Some(sessions) = shown.downcast_ref::<SessionsController>() {
                    sessions.update(&*found);
                } else if let Some(thread) = shown.downcast_ref::<ThreadController>() {
                    thread.snapshot_changed(&*found);
                } else if let Some(list) = shown.downcast_ref::<crate::list::ListController>() {
                    list.snapshots_changed(&found);
                }
            }
        }
        let waiting = self.ivars().openings.borrow_mut().arrived();
        if let Some(opening) = waiting {
            self.follow(opening);
        }
    }

    /// The stacks of all tabs, as each may show a session.
    fn navigations(&self) -> Vec<Retained<UINavigationController>> {
        let tabs = self.tabBarController().and_then(|tabs| tabs.viewControllers());
        let tabs = tabs.map(|tabs| tabs.to_vec()).unwrap_or_default();
        tabs.into_iter().filter_map(|tab| tab.downcast().ok()).collect()
    }

    /// Shows the sessions of workspace and, after a slash, session `path`, without animation.
    pub(crate) fn open(&self, path: &str) {
        self.follow(Opening::Path(path.to_owned()));
    }

    /// Shows what `notice` is about over this screen, once the snapshots are there to find its workspace.
    pub(crate) fn open_notice(&self, notice: Notice) {
        self.follow(Opening::Notice(notice));
    }

    fn follow(&self, opening: Opening) {
        let source = Rc::clone(&self.ivars().shown.borrow());
        let front = self.front();
        let opened = (self.ivars().openings.borrow_mut()).open(opening, &*source, front.as_deref());
        if let Some(opened) = opened {
            self.show_opened(opened);
        }
    }

    fn show_opened(&self, opened: Shown) {
        let mtm = self.mtm();
        let demo = self.ivars().demo;
        match opened {
            Shown::Settings { accounts } => self.open_settings_at(accounts),
            Shown::Workspace(workspace, over) => self.push(&workspace, over.as_deref(), false),
            Shown::Reveal(workspace, session) => self.reveal(&workspace, session.as_deref()),
            Shown::Thread(session) => {
                self.show_alone(&ThreadController::new(mtm, &session, "", "", None, demo).into_super());
            }
            Shown::Order(session) => {
                let order = OrderController::new(mtm, &session, t("Auftrag"), demo);
                self.show_alone(&order.into_super().into_super());
            }
            Shown::List => {
                if let Some(navigation) = self.navigationController() {
                    navigation.popToRootViewControllerAnimated(true);
                }
            }
        }
    }

    /// Shows the settings and, with `accounts`, the accounts screen over them, without animation.
    fn open_settings_at(&self, accounts: bool) {
        let Some(navigation) = self.navigationController() else {
            return;
        };
        navigation.pushViewController_animated(&crate::settings::controller(self.mtm(), Rc::new(self.asked())), false);
        if accounts {
            let accounts = crate::accounts::controller(self.mtm(), &self.offered_accounts(), self.ivars().demo);
            navigation.pushViewController_animated(&accounts, false);
        }
    }

    fn push(&self, workspace: &Workspace, session: Option<&str>, animated: bool) {
        let Some(navigation) = self.navigationController() else {
            return;
        };
        let source = Rc::clone(&self.ivars().shown.borrow());
        let next = SessionsController::new(
            self.mtm(),
            (&*source, Box::new(self.asked())),
            workspace,
            self.ivars().demo,
        );
        navigation.pushViewController_animated(&next, animated);
        if let Some(session) = session {
            next.open(session);
        }
    }

    /// The session the screen in front shows.
    fn front(&self) -> Option<String> {
        let top = self.navigationController()?.topViewController()?;
        (top.downcast_ref::<ThreadController>().map(ThreadController::session)).or_else(|| {
            top.downcast_ref::<OrderController>()
                .map(|order| order.session().to_owned())
        })
    }

    /// Shows `next` over the list alone, sliding in.
    fn show_alone(&self, next: &UIViewController) {
        let Some(navigation) = self.navigationController() else {
            return;
        };
        navigation.popToRootViewControllerAnimated(false);
        navigation.pushViewController_animated(next, true);
    }

    /// Shows workspace `workspace`'s sessions and, with `session`, that session over them, sliding in from here.
    fn reveal(&self, workspace: &Workspace, session: Option<&str>) {
        if let Some(navigation) = self.navigationController() {
            self.reveal_on(&navigation, workspace, session);
        }
    }

    /// [`Self::reveal`] on the stack `navigation`, whose first screen the way back leads to.
    fn reveal_on(&self, navigation: &UINavigationController, workspace: &Workspace, session: Option<&str>) {
        navigation.popToRootViewControllerAnimated(false);
        let source = Rc::clone(&self.ivars().shown.borrow());
        let next = SessionsController::new(
            self.mtm(),
            (&*source, Box::new(self.asked())),
            workspace,
            self.ivars().demo,
        );
        let Some(session) = session else {
            navigation.pushViewController_animated(&next, true);
            return;
        };
        navigation.pushViewController_animated(&next, false);
        next.open(session);
        let stack = navigation.viewControllers();
        let Some(root) = stack.firstObject() else {
            return;
        };
        // Back from a session opened here leads to the first screen, so the workspace's screen leaves the stack once the
        // session lies on it; setting the stack again also animates the session in.
        let mut kept: Vec<Retained<UIViewController>> = stack.to_vec();
        if kept.len() > 2 {
            kept.remove(1);
        }
        navigation.setViewControllers_animated(&NSArray::from_retained_slice(&[root]), false);
        navigation.setViewControllers_animated(&NSArray::from_retained_slice(&kept), true);
    }

    fn row_at(&self, path: &NSIndexPath) -> Option<Row> {
        (self.ivars().listing.borrow()).row(index(path.section()), index(path.row()))
    }
}

/// The time the snapshots count in, in seconds since 1970.
fn now() -> f64 {
    crate::clock::now() / 1000.0
}

impl Aged for WorkspacesController {
    fn footer(&self) -> &Footer {
        &self.ivars().footer
    }

    fn show_age(&self) -> bool {
        if let Some(table) = self.tableView() {
            if self.ivars().listing.borrow().is_empty() {
                self.ivars().footer.clear(&table);
            } else {
                self.ivars().footer.update(&table);
            }
        }
        let active = UIApplication::sharedApplication(self.mtm()).applicationState() == UIApplicationState::Active;
        active && self.viewIfLoaded().is_some_and(|view| view.window().is_some())
    }
}
