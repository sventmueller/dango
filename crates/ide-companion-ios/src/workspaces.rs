//! The first screen: what needs the user across every Mac (E256), then the workspaces open on the user's Macs, one
//! section per Mac.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dispatch2::{DispatchQueue, MainThreadBound};

use ide_companion::{
    Activity, Attention, Demo, Device, Notice, Publication, Snapshots, Source, Status, Workspace, attention,
    mac_prefix, macs,
};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::{
    NSArray, NSAttributedString, NSDictionary, NSIndexPath, NSInteger, NSMutableAttributedString, NSNotification,
    NSNotificationCenter, NSObjectProtocol, NSString,
};
use objc2_ui_kit::{
    NSIndexPathUIKitAdditions, NSObjectUIAccessibility, UIApplication, UIApplicationState, UIBarButtonItem,
    UIBarButtonItemStyle, UIColor, UIControlEvents, UIImage, UIListContentConfiguration, UIRefreshControl, UIResponder,
    UIScrollViewDelegate, UITableView, UITableViewCell, UITableViewController, UITableViewDataSource,
    UITableViewDelegate, UITableViewStyle, UIViewController,
};
use splat_i18n::{t, tf};

use crate::age::footer::{self, Aged, Footer};
use crate::app::with_cloud;
use crate::link::{self, CHANGED};
use crate::look::{cell, guarded, ns, symbol};
use crate::order::OrderController;
use crate::screen;
use crate::sessions::SessionsController;
use crate::thread::ThreadController;

pub(crate) struct Ivars {
    /// The fixed demo workspaces instead of the Macs' snapshots.
    demo: bool,
    source: RefCell<Rc<dyn Source>>,
    groups: RefCell<Vec<(String, Vec<Workspace>)>>,
    /// The kind of machine of each group and whether its pairing needs renewing (E298).
    devices: RefCell<Vec<(Device, bool)>>,
    publications: RefCell<Vec<Publication>>,
    active: RefCell<Option<Rc<Snapshots>>>,
    loading: Cell<bool>,
    reload: Cell<bool>,
    /// What needs the user, the first section while there is any.
    attention: RefCell<Vec<Attention>>,
    /// The snapshots have been read once, so a missing workspace or session is really missing.
    loaded: Cell<bool>,
    /// What to show once the snapshots holding it have arrived.
    pending: RefCell<Option<Opening>>,
    /// A periodic reading of every snapshot was skipped while neither this list nor a workspace's sessions showed.
    missed: Cell<bool>,
    footer: Footer,
}

/// A screen to show once the snapshots are there.
enum Opening {
    /// The `-open` path, `<workspace>[/<session>]`.
    Path(String),
    /// What a tapped notification is about.
    Notice(Notice),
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

        #[unsafe(method(viewWillAppear:))]
        fn will_appear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewWillAppear: animated] };
            guarded((), || self.catch_up());
        }

        #[unsafe(method(viewDidAppear:))]
        fn did_appear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewDidAppear: animated] };
            guarded((), || footer::keep_current(self));
        }

        #[unsafe(method(refreshMacs:))]
        fn refresh_macs(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if self.lists_in_front() {
                    self.load();
                } else {
                    self.ivars().missed.set(true);
                }
            });
        }

        #[unsafe(method(macPushed:))]
        fn mac_pushed(&self, notification: &NSNotification) {
            guarded((), || {
                let record = notification.object();
                match record.as_deref().and_then(|record| record.downcast_ref::<NSString>()) {
                    Some(record) if self.ivars().loaded.get() => self.load_one(&record.to_string()),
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
                    navigation.pushViewController_animated(&crate::voice::settings_controller(self.mtm()), true);
                }
            });
        }
    }

    unsafe impl UIScrollViewDelegate for WorkspacesController {}

    unsafe impl UITableViewDataSource for WorkspacesController {
        #[unsafe(method(numberOfSectionsInTableView:))]
        fn section_count(&self, _table: &UITableView) -> NSInteger {
            guarded(0, || count(self.ivars().groups.borrow().len() + self.offset()))
        }

        #[unsafe(method(tableView:numberOfRowsInSection:))]
        fn row_count(&self, _table: &UITableView, section: NSInteger) -> NSInteger {
            guarded(0, || {
                if self.is_attention(section) {
                    return count(self.ivars().attention.borrow().len());
                }
                count(self.group(section).map_or(0, |(_, w)| w.len()))
            })
        }

        #[unsafe(method_id(tableView:titleForHeaderInSection:))]
        fn header(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || {
                if self.is_attention(section) {
                    return Some(ns(t("Braucht dich")));
                }
                self.group(section).map(|(mac, _)| ns(&mac))
            })
        }

        #[unsafe(method_id(tableView:titleForFooterInSection:))]
        fn footer(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || {
                let (device, repair) = self.device(section);
                if repair {
                    return Some(ns(t(
                        "Kopplung erneuern: Verbinde Dango auf einem Mac einmal mit diesem Server.",
                    )));
                }
                let (_, workspaces) = self.group(section)?;
                let prefix = mac_prefix(&workspaces.first()?.id);
                match (crate::reach::reachable(self.mtm(), prefix), device) {
                    (Some((false, _)), Device::Mac) => {
                        Some(ns(t("Der Mac antwortet nicht. Ist er wach und Dango geöffnet?")))
                    }
                    (Some((false, _)), Device::Linux) => Some(ns(t("Der Server antwortet nicht."))),
                    _ => None,
                }
            })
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
                if let Some(item) = self.item(path) {
                    self.reveal(&item.workspace, item.session.as_ref().map(|s| s.id.as_str()));
                } else if let Some(workspace) = self.workspace(path) {
                    self.push(&workspace, None, true);
                }
            });
        }
    }
);

fn count(n: usize) -> NSInteger {
    NSInteger::try_from(n).unwrap_or(NSInteger::MAX)
}

impl WorkspacesController {
    /// The list of the Macs' workspaces, or of the demo's with `demo`.
    pub(crate) fn new(mtm: MainThreadMarker, demo: bool) -> Retained<Self> {
        let source: Rc<dyn Source> = if demo {
            Rc::new(Demo)
        } else {
            Rc::new(Snapshots::default())
        };
        let groups = macs(&source.workspaces());
        let this = Self::alloc(mtm).set_ivars(Ivars {
            demo,
            attention: RefCell::new(attention(&*source)),
            source: RefCell::new(source),
            groups: RefCell::new(groups),
            devices: RefCell::default(),
            publications: RefCell::default(),
            active: RefCell::default(),
            loading: Cell::new(false),
            reload: Cell::new(false),
            loaded: Cell::new(demo),
            pending: RefCell::new(None),
            missed: Cell::new(false),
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
                    Some(&NSString::from_str(link::REFRESH_MACS)),
                    None,
                );
                NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                    &this,
                    sel!(macPushed:),
                    Some(&NSString::from_str(link::MAC_PUSHED)),
                    None,
                );
                NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                    &this,
                    sel!(reachChanged:),
                    Some(&NSString::from_str(crate::reach::REACH)),
                    None,
                );
            }
        }
        this
    }

    /// Whether the list shows the demo's workspaces instead of the Macs'.
    pub(crate) fn demo(&self) -> bool {
        self.ivars().demo
    }

    /// The agent accounts the Macs offer, each with the name of its section (E238).
    pub(crate) fn offered_accounts(&self) -> Vec<(String, ide_companion::Accounts)> {
        if self.ivars().demo {
            return Demo.accounts();
        }
        self.ivars()
            .active
            .borrow()
            .as_ref()
            .map(|active| active.accounts())
            .unwrap_or_default()
    }

    /// Reads every snapshot when a periodic reading was skipped, as this list or a workspace's sessions come to show.
    pub(crate) fn catch_up(&self) {
        if self.ivars().missed.replace(false) {
            self.load();
        }
    }

    /// Whether this list or a workspace's sessions show, which the periodic reading of every snapshot keeps current;
    /// other screens read what they show themselves.
    fn lists_in_front(&self) -> bool {
        let Some(top) = self.navigationController().and_then(|n| n.topViewController()) else {
            return true;
        };
        std::ptr::eq(&*top, self.as_super().as_super()) || top.downcast_ref::<SessionsController>().is_some()
    }

    /// Asks CloudKit for every Mac's snapshot and shows them when they arrive.
    fn load(&self) {
        self.expire();
        if self.ivars().loading.replace(true) {
            self.ivars().reload.set(true);
            return;
        }
        self.load_direct();
        self.take_grants();
        let mtm = self.mtm();
        let this = MainThreadBound::new(Weak::from(self), mtm);
        with_cloud(mtm, |cloud| {
            link::publications(cloud, move |found| {
                DispatchQueue::main().exec_async(move || {
                    let Some(mtm) = MainThreadMarker::new() else {
                        return;
                    };
                    if let Some(this) = this.get(mtm).load() {
                        guarded((), || {
                            this.ivars().loading.set(false);
                            this.show(found);
                            if this.ivars().reload.replace(false) {
                                this.load();
                            }
                        });
                    }
                });
            });
        });
    }

    /// Takes in the servers a Mac handed this iPhone (E304) and reads them directly once a new one came.
    fn take_grants(&self) {
        let mtm = self.mtm();
        let this = MainThreadBound::new(Weak::from(self), mtm);
        with_cloud(mtm, |cloud| {
            link::grants(cloud, move |grants| {
                if grants.is_empty() || !crate::direct::take_grants(&grants) {
                    return;
                }
                DispatchQueue::main().exec_async(move || {
                    let Some(mtm) = MainThreadMarker::new() else { return };
                    if let Some(this) = this.get(mtm).load() {
                        guarded((), || this.load_direct());
                    }
                });
            });
        });
    }

    /// Reads the paired servers that answer directly and shows their snapshots in place of what iCloud brings of them.
    fn load_direct(&self) {
        let this = MainThreadBound::new(Weak::from(self), self.mtm());
        let spawned = std::thread::Builder::new()
            .name("companion-direct".into())
            .spawn(move || {
                let servers = crate::direct::saved();
                if servers.is_empty() {
                    return;
                }
                let found = crate::direct::read_all(&servers, ide_product::VERSION, link::now() / 1000.0);
                DispatchQueue::main().exec_async(move || {
                    let Some(mtm) = MainThreadMarker::new() else { return };
                    if let Some(this) = this.get(mtm).load() {
                        guarded((), || {
                            for publication in found {
                                let record = publication.record.clone();
                                this.take_in(&record, Some(publication));
                            }
                        });
                    }
                });
            });
        if let Err(error) = spawned {
            eprintln!("companion: cannot reach the servers directly: {error}");
        }
    }

    /// Reads the snapshot of record `record` by name, as a push about it names it, and shows it; a query may not see
    /// the change yet. A read that fails falls back to the query.
    fn load_one(&self, record: &str) {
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
        let now = link::now() / 1000.0;
        let active = {
            let mut records = self.ivars().publications.borrow_mut();
            Publication::take_in(&mut records, record, found);
            records.retain(|record| record.is_active(now));
            Snapshots::active(&records, now, ide_product::NAME)
        };
        self.show_active(active);
    }

    /// Drops expired instances even if the next CloudKit request fails.
    fn expire(&self) -> bool {
        let now = link::now() / 1000.0;
        let active = {
            let mut records = self.ivars().publications.borrow_mut();
            let before = records.len();
            records.retain(|record| record.is_active(now));
            (records.len() != before).then(|| Snapshots::active(&records, now, ide_product::NAME))
        };
        if let Some(active) = active {
            self.show_active(active);
            return true;
        }
        false
    }

    fn show(&self, found: Option<Vec<Publication>>) {
        if let Some(control) = self.refreshControl() {
            control.endRefreshing();
        }
        let Some(mut found) = found else {
            footer::keep_current(self);
            self.expire();
            if !self.ivars().loaded.get() {
                screen::empty(
                    self.as_super().as_super(),
                    "icloud.slash",
                    t("iCloud nicht erreichbar"),
                    Some(t(
                        "Die Arbeitsbereiche kommen über iCloud. Prüfe in den Einstellungen des iPhones, ob du mit deinem Apple Account angemeldet bist.",
                    )),
                );
            }
            let pending = self.ivars().pending.borrow_mut().take();
            if let Some(Opening::Notice(notice)) = pending {
                self.open_directly(&notice);
            }
            return;
        };
        self.ivars().footer.read();
        footer::keep_current(self);
        let now = link::now() / 1000.0;
        let kept = std::mem::take(&mut *self.ivars().publications.borrow_mut());
        found = Publication::newest(kept, found);
        found.retain(|record| record.is_active(now));
        let active = Snapshots::active(&found, now, ide_product::NAME);
        *self.ivars().publications.borrow_mut() = found;
        self.show_active(active);
    }

    fn show_active(&self, found: Snapshots) {
        if self.ivars().active.borrow().as_deref() == Some(&found) {
            return;
        }
        *self.ivars().groups.borrow_mut() = found.groups();
        *self.ivars().devices.borrow_mut() = found.devices();
        crate::app::set_abilities(self.mtm(), ide_companion::Abilities::of(&found));
        crate::notify::withdraw(
            (found.workspaces().iter())
                .flat_map(|workspace| found.sessions(&workspace.id))
                .filter(|session| session.kind == ide_companion::Kind::Agent && session.status != Status::Waiting)
                .map(|session| (session.id, Vec::new()))
                .collect(),
        );
        let active = Rc::new(found);
        *self.ivars().active.borrow_mut() = Some(Rc::clone(&active));
        let source: Rc<dyn Source> = active.clone();
        self.ivars().loaded.set(true);
        *self.ivars().attention.borrow_mut() = attention(&*source);
        *self.ivars().source.borrow_mut() = Rc::clone(&source);
        if self.ivars().groups.borrow().is_empty() {
            screen::empty(
                self.as_super().as_super(),
                "macbook",
                t("Kein Mac verbunden"),
                Some(t(
                    "Schalte in Dango auf dem Mac unter Einstellungen > Allgemein „Mit der iPhone-App verbinden“ ein.",
                )),
            );
        } else {
            screen::clear(self.as_super().as_super());
        }
        if let Some(table) = self.tableView() {
            table.reloadData();
        }
        if let Some(navigation) = self.navigationController() {
            for shown in navigation.viewControllers() {
                if let Some(sessions) = shown.downcast_ref::<SessionsController>() {
                    sessions.update(&*source);
                } else if let Some(list) = shown.downcast_ref::<crate::list::ListController>() {
                    list.snapshots_changed(&active);
                }
            }
        }
        let pending = self.ivars().pending.borrow_mut().take();
        match pending {
            Some(Opening::Path(path)) => self.open(&path),
            Some(Opening::Notice(notice)) => self.open_notice(notice),
            None => {}
        }
    }

    /// Shows the sessions of workspace and, after a slash, session `path`, without animation.
    pub(crate) fn open(&self, path: &str) {
        let (workspace, session) = path.split_once('/').map_or((path, None), |(w, s)| (w, Some(s)));
        if workspace == "settings" {
            return self.open_settings_at(session);
        }
        let found = self
            .ivars()
            .groups
            .borrow()
            .iter()
            .flat_map(|(_, w)| w)
            .find(|w| w.id == workspace)
            .cloned();
        match found {
            Some(workspace) => self.push(&workspace, session, false),
            None if !self.ivars().loaded.get() => {
                *self.ivars().pending.borrow_mut() = Some(Opening::Path(path.to_owned()));
            }
            None => {}
        }
    }

    /// Shows the settings and, with `then` naming it, the accounts screen over them, without animation.
    fn open_settings_at(&self, then: Option<&str>) {
        let Some(navigation) = self.navigationController() else {
            return;
        };
        navigation.pushViewController_animated(&crate::voice::settings_controller(self.mtm()), false);
        if then == Some("accounts") {
            let accounts = crate::accounts::controller(self.mtm(), &self.offered_accounts(), self.ivars().demo);
            navigation.pushViewController_animated(&accounts, false);
        }
    }

    fn push(&self, workspace: &Workspace, session: Option<&str>, animated: bool) {
        let Some(navigation) = self.navigationController() else {
            return;
        };
        let source = Rc::clone(&self.ivars().source.borrow());
        let next = SessionsController::new(self.mtm(), &*source, workspace, self.ivars().demo);
        navigation.pushViewController_animated(&next, animated);
        if let Some(session) = session {
            next.open(session);
        }
    }

    /// Shows what `notice` is about over this screen, once the snapshots are there to find its workspace.
    pub(crate) fn open_notice(&self, notice: Notice) {
        if !self.ivars().loaded.get() {
            *self.ivars().pending.borrow_mut() = Some(Opening::Notice(notice));
            return;
        }
        let source = Rc::clone(&self.ivars().source.borrow());
        let workspaces = source.workspaces();
        match &notice {
            Notice::Waits(session) | Notice::Done(session) | Notice::Order(session) => {
                if self.showing(session) {
                    return;
                }
                let home = workspaces
                    .iter()
                    .find(|w| source.sessions(&w.id).iter().any(|s| s.id == *session));
                match home {
                    Some(workspace) => self.reveal(workspace, Some(session)),
                    None => self.open_directly(&notice),
                }
            }
            Notice::Ci(workspace) => {
                if let Some(workspace) = workspaces.iter().find(|w| w.id == *workspace) {
                    self.reveal(workspace, None);
                }
            }
            Notice::Many(_) => self.open_directly(&notice),
        }
    }

    /// Whether the screen in front already shows session `session`.
    fn showing(&self, session: &str) -> bool {
        let Some(top) = self.navigationController().and_then(|n| n.topViewController()) else {
            return false;
        };
        top.downcast_ref::<ThreadController>()
            .is_some_and(|t| t.session() == session)
            || top
                .downcast_ref::<OrderController>()
                .is_some_and(|o| o.session() == session)
    }

    /// Shows the thread or order `notice` is about without its workspace, which the snapshots do not list.
    fn open_directly(&self, notice: &Notice) {
        let Some(navigation) = self.navigationController() else {
            return;
        };
        let mtm = self.mtm();
        let demo = self.ivars().demo;
        let next: Retained<UIViewController> = match notice {
            Notice::Waits(session) | Notice::Done(session) => {
                ThreadController::new(mtm, session, "", "", None, demo).into_super()
            }
            Notice::Order(session) => OrderController::new(mtm, session, t("Auftrag"), demo)
                .into_super()
                .into_super(),
            Notice::Ci(_) => return,
            Notice::Many(_) => {
                navigation.popToRootViewControllerAnimated(true);
                return;
            }
        };
        navigation.popToRootViewControllerAnimated(false);
        navigation.pushViewController_animated(&next, true);
    }

    /// Shows workspace `workspace`'s sessions and, with `session`, that session over them, sliding in from here.
    fn reveal(&self, workspace: &Workspace, session: Option<&str>) {
        let Some(navigation) = self.navigationController() else {
            return;
        };
        navigation.popToRootViewControllerAnimated(false);
        let source = Rc::clone(&self.ivars().source.borrow());
        let next = SessionsController::new(self.mtm(), &*source, workspace, self.ivars().demo);
        let Some(session) = session else {
            navigation.pushViewController_animated(&next, true);
            return;
        };
        navigation.pushViewController_animated(&next, false);
        next.open(session);
        // The sessions screen pushes the session without animation; setting the whole stack again animates it in.
        let stack = navigation.viewControllers();
        if let Some(root) = stack.firstObject() {
            navigation.setViewControllers_animated(&NSArray::from_retained_slice(&[root]), false);
            navigation.setViewControllers_animated(&stack, true);
        }
    }

    /// How many sections come before the Macs: the one of what needs the user, while there is any.
    fn offset(&self) -> usize {
        usize::from(!self.ivars().attention.borrow().is_empty())
    }

    fn is_attention(&self, section: NSInteger) -> bool {
        section == 0 && self.offset() == 1
    }

    fn item(&self, path: &NSIndexPath) -> Option<Attention> {
        if !self.is_attention(path.section()) {
            return None;
        }
        self.ivars()
            .attention
            .borrow()
            .get(usize::try_from(path.row()).ok()?)
            .cloned()
    }

    fn group(&self, section: NSInteger) -> Option<(String, Vec<Workspace>)> {
        let index = usize::try_from(section).ok()?.checked_sub(self.offset())?;
        self.ivars().groups.borrow().get(index).cloned()
    }

    /// The kind of machine of section `section` and whether its pairing needs renewing; a Mac for the demo's.
    fn device(&self, section: NSInteger) -> (Device, bool) {
        let index = usize::try_from(section)
            .ok()
            .and_then(|section| section.checked_sub(self.offset()));
        (index.and_then(|index| self.ivars().devices.borrow().get(index).copied())).unwrap_or((Device::Mac, false))
    }

    fn workspace(&self, path: &NSIndexPath) -> Option<Workspace> {
        self.group(path.section())?
            .1
            .get(usize::try_from(path.row()).ok()?)
            .cloned()
    }

    fn row(&self, table: &UITableView, path: &NSIndexPath, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
        if let Some(item) = self.item(path) {
            return crate::overview::row(table, &item, mtm);
        }
        let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
        if let Some(workspace) = self.workspace(path) {
            content.setText(Some(&ns(&workspace.name)));
            let place = match &workspace.remote {
                Some(server) => format!("{server}: {}", workspace.path),
                None => workspace.path.clone(),
            };
            let activity = ide_companion::activity(&**self.ivars().source.borrow(), &workspace.id);
            content.setSecondaryAttributedText(Some(&with_activity(&place, activity)));
            let icon = if workspace.remote.is_some() {
                "server.rack"
            } else {
                "folder"
            };
            symbol(&content, icon, &UIColor::tintColor());
        }
        cell(table, &content, true, mtm)
    }
}

impl Aged for WorkspacesController {
    fn footer(&self) -> &Footer {
        &self.ivars().footer
    }

    fn show_age(&self) -> bool {
        if let Some(table) = self.tableView() {
            if self.ivars().groups.borrow().is_empty() {
                self.ivars().footer.clear(&table);
            } else {
                self.ivars().footer.update(&table);
            }
        }
        let active = UIApplication::sharedApplication(self.mtm()).applicationState() == UIApplicationState::Active;
        active && self.viewIfLoaded().is_some_and(|view| view.window().is_some())
    }
}

/// A workspace's place, followed by how many of its agents are at work, in green, and wait for the user, in red.
fn with_activity(place: &str, activity: Activity) -> Retained<NSAttributedString> {
    let line = NSMutableAttributedString::new();
    line.appendAttributedString(&coloured(place, &UIColor::secondaryLabelColor()));
    let working = match activity.working {
        0 => None,
        1 => Some(crate::look::lowercase_first(t("Arbeitet"))),
        n => Some(tf("{} arbeiten", &[&n.to_string()])),
    };
    let waiting = match activity.waiting {
        0 => None,
        1 => Some(crate::look::lowercase_first(t("Wartet"))),
        n => Some(tf("{} warten", &[&n.to_string()])),
    };
    let parts = [
        (working, UIColor::systemGreenColor()),
        (waiting, UIColor::systemRedColor()),
    ];
    for (text, colour) in parts {
        if let Some(text) = text {
            line.appendAttributedString(&coloured(" · ", &UIColor::secondaryLabelColor()));
            line.appendAttributedString(&coloured(&text, &colour));
        }
    }
    Retained::into_super(line)
}

fn coloured(text: &str, colour: &UIColor) -> Retained<NSAttributedString> {
    // SAFETY: the attribute name is an immutable string UIKit exports.
    let key = unsafe { objc2_ui_kit::NSForegroundColorAttributeName };
    let attributes = NSDictionary::from_slices(&[key], &[colour.as_ref() as &AnyObject]);
    // SAFETY: the foreground colour attribute holds a colour, as UIKit expects.
    unsafe { NSAttributedString::initWithString_attributes(NSAttributedString::alloc(), &ns(text), Some(&attributes)) }
}
