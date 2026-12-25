//! The first screen: what needs the user across every Mac (E256) and what works, then the workspaces open on the user's Macs, one
//! section per Mac.

mod asked;
mod manage;
mod rows;
mod servers;

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use dispatch2::{DispatchQueue, MainThreadBound};
use ide_base::reading::{Ended, Reading};
use ide_cloud::CloudError;

use ide_companion::{
    Attention, Demo, Device, Notice, Publication, Snapshots, Source, Status, Workspace, attention, working,
};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::{
    NSArray, NSIndexPath, NSInteger, NSNotification, NSNotificationCenter, NSObjectProtocol, NSString,
};
use objc2_ui_kit::{
    NSIndexPathUIKitAdditions, NSObjectUIAccessibility, UIApplication, UIApplicationState, UIBarButtonItem,
    UIBarButtonItemStyle, UIControlEvents, UIImage, UIRefreshControl, UIResponder, UIScrollViewDelegate, UITableView,
    UITableViewCell, UITableViewController, UITableViewDataSource, UITableViewDelegate, UITableViewStyle,
    UIViewController,
};
use splat_i18n::t;

use crate::appearance::{guarded, ns};
use crate::context::with_cloud;
use crate::link;
use crate::order::OrderController;
use crate::screen;
use crate::sessions::SessionsController;
use crate::signals::CHANGED;
use crate::staleness::footer::{self, Aged, Footer};
use crate::thread::ThreadController;

pub(crate) struct Ivars {
    /// The fixed demo workspaces instead of the Macs' snapshots.
    demo: bool,
    source: RefCell<Rc<dyn Source>>,
    groups: RefCell<Vec<(String, Vec<Workspace>)>>,
    /// The kind of machine of each group.
    devices: RefCell<Vec<Device>>,
    /// The prefix of each group's server and what it does with its list of workspaces.
    hosts: RefCell<Vec<ide_companion::Host>>,
    publications: RefCell<Vec<Publication>>,
    active: RefCell<Option<Rc<Snapshots>>>,
    /// The query for every Mac's snapshot.
    reading: RefCell<Reading<()>>,
    /// The sections before the Macs' with their titles: what needs the user, then what works, each while there is any.
    leads: RefCell<Vec<(&'static str, Vec<Attention>)>>,
    /// What the widget shows, so the same content does not redraw it.
    widget: RefCell<Option<ide_companion::WidgetState>>,
    /// The agents' four-coloured symbols drawn so far.
    drawn: RefCell<crate::appearance::Drawn>,
    /// The snapshots have been read once, so a missing workspace or session is really missing.
    loaded: Cell<bool>,
    /// What to show once the snapshots holding it have arrived.
    pending: RefCell<Option<Opening>>,
    footer: Footer,
    /// What the iPhone keeps of the servers it reads directly (E306).
    kept: RefCell<crate::server_cache::Kept>,
    /// The records shown from what was kept until their server answers or all were tried, with when each last answered.
    provisional: RefCell<Vec<(String, f64)>>,
    /// The records shown from what was kept whose servers did not answer in this run.
    unheard: RefCell<Vec<crate::server_cache::Unheard>>,
    /// The prefixes of the servers whose lists the outbox knows.
    answering: RefCell<HashSet<String>>,
    /// `kept` holds snapshots its file does not yet.
    unwritten: Cell<bool>,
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
                    navigation.pushViewController_animated(&crate::settings::controller(self.mtm(), Rc::new(self.asked())), true);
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
                if let Some((_, items)) = self.ivars().leads.borrow().get(lead_index(section)) {
                    return count(items.len());
                }
                count(self.group(section).map_or(0, |(_, w)| w.len()) + self.extra_rows(section))
            })
        }

        #[unsafe(method_id(tableView:titleForHeaderInSection:))]
        fn header(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || {
                if let Some((title, _)) = self.ivars().leads.borrow().get(lead_index(section)) {
                    return Some(ns(title));
                }
                self.group(section).map(|(mac, _)| ns(&mac))
            })
        }

        #[unsafe(method_id(tableView:titleForFooterInSection:))]
        fn footer(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || self.footer_text(section).map(ns))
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
                } else if self.extra_rows(path.section()) > 0 {
                    self.create_in(path.section());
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

/// The sections before the Macs', each with its title, left out while empty.
fn leads(source: &dyn Source) -> Vec<(&'static str, Vec<Attention>)> {
    [(t("Braucht dich"), attention(source)), (t("Arbeitet"), working(source))]
        .into_iter()
        .filter(|(_, items)| !items.is_empty())
        .collect()
}

/// The index of `section` among the sections before the Macs', past them when it is none of them.
fn lead_index(section: NSInteger) -> usize {
    usize::try_from(section).unwrap_or(usize::MAX)
}

fn count(n: usize) -> NSInteger {
    NSInteger::try_from(n).unwrap_or(NSInteger::MAX)
}

impl WorkspacesController {
    /// The list of the Macs' workspaces, or of the demo's with `demo`.
    pub(crate) fn new(mtm: MainThreadMarker, demo: bool) -> Retained<Self> {
        let shown = if demo && !crate::context::launched_with("-demo-empty") {
            Demo.snapshots()
        } else {
            Snapshots::default()
        };
        let (groups, devices, hosts) = (shown.groups(), shown.devices(), shown.hosts());
        let source: Rc<dyn Source> = Rc::new(shown);
        let this = Self::alloc(mtm).set_ivars(Ivars {
            demo,
            leads: RefCell::new(leads(&*source)),
            widget: RefCell::default(),
            source: RefCell::new(source),
            groups: RefCell::new(groups),
            devices: RefCell::new(devices),
            hosts: RefCell::new(hosts),
            publications: RefCell::default(),
            active: RefCell::default(),
            reading: RefCell::new(Reading::new(())),
            loaded: Cell::new(demo),
            pending: RefCell::new(None),
            drawn: RefCell::default(),
            footer: Footer::new(mtm, demo),
            kept: RefCell::default(),
            provisional: RefCell::default(),
            unheard: RefCell::default(),
            answering: RefCell::default(),
            unwritten: Cell::new(false),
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

    /// Whether the list shows the demo's workspaces instead of the Macs'.
    fn demo(&self) -> bool {
        self.ivars().demo
    }

    /// The agent accounts the Macs offer, each with the name of its section (E238).
    fn offered_accounts(&self) -> Vec<(String, ide_companion::Accounts)> {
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
        let now = crate::clock::local() / 1000.0;
        let active = {
            let mut records = self.ivars().publications.borrow_mut();
            Publication::take_in(&mut records, record, found);
            records.retain(|record| record.is_active(now));
            self.active_of(&mut records, now)
        };
        self.show_active(active);
    }

    /// Drops expired instances even if the next CloudKit request fails.
    fn expire(&self) -> bool {
        let now = crate::clock::local() / 1000.0;
        let active = {
            let mut records = self.ivars().publications.borrow_mut();
            let before = records.len();
            records.retain(|record| record.is_active(now));
            (records.len() != before).then(|| self.active_of(&mut records, now))
        };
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
        if !self.ivars().loaded.get() {
            let account = t(
                "Die Arbeitsbereiche kommen über iCloud. Prüfe in den Einstellungen des iPhones, ob du mit deinem Apple Account angemeldet bist.",
            );
            let said = crate::icloud_error::say(why);
            let detail = if why.cause() == ide_cloud::Cause::NoAccount {
                account
            } else {
                &said
            };
            screen::empty(
                self.as_super().as_super(),
                "icloud.slash",
                t("iCloud nicht erreichbar"),
                Some(detail),
            );
        }
        let pending = self.ivars().pending.borrow_mut().take();
        if let Some(Opening::Notice(notice)) = pending {
            self.open_directly(&notice);
        }
    }

    /// Shows the snapshots `found`, or, when iCloud could not be read, why (E422).
    fn show(&self, found: Result<Vec<Publication>, CloudError>) {
        if let Some(control) = self.refreshControl() {
            control.endRefreshing();
        }
        let mut found = match found {
            Ok(found) => found,
            Err(why) => return self.unread(&why),
        };
        self.ivars().footer.read();
        footer::keep_current(self);
        let now = crate::clock::local() / 1000.0;
        let kept = std::mem::take(&mut *self.ivars().publications.borrow_mut());
        found = crate::server_cache::with_query(kept, found);
        found.retain(|record| record.is_active(now));
        let active = self.active_of(&mut found, now);
        *self.ivars().publications.borrow_mut() = found;
        self.show_active(active);
    }

    fn show_active(&self, found: Snapshots) {
        let same = self.ivars().active.borrow().as_deref() == Some(&found);
        self.tell_outbox(&found, !same);
        if same {
            return;
        }
        *self.ivars().groups.borrow_mut() = found.groups();
        *self.ivars().devices.borrow_mut() = found.devices();
        *self.ivars().hosts.borrow_mut() = found.hosts();
        crate::context::set_abilities(self.mtm(), ide_companion::Abilities::of(&found));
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
        *self.ivars().leads.borrow_mut() = leads(&*source);
        crate::widget::publish(&crate::widget::state(&*source), &mut self.ivars().widget.borrow_mut());
        *self.ivars().source.borrow_mut() = Rc::clone(&source);
        self.show_empty();
        if let Some(table) = self.tableView() {
            table.reloadData();
        }
        if let Some(navigation) = self.navigationController() {
            for shown in navigation.viewControllers() {
                if let Some(sessions) = shown.downcast_ref::<SessionsController>() {
                    sessions.update(&*source);
                } else if let Some(thread) = shown.downcast_ref::<ThreadController>() {
                    thread.snapshot_changed(&*source);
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
        navigation.pushViewController_animated(&crate::settings::controller(self.mtm(), Rc::new(self.asked())), false);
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
        // Back from a session opened here leads to this list, so the workspace's screen leaves the stack once the
        // session lies on it; setting the stack again also animates the session in.
        let mut kept: Vec<Retained<UIViewController>> = stack.to_vec();
        if kept.len() > 2 {
            kept.remove(1);
        }
        navigation.setViewControllers_animated(&NSArray::from_retained_slice(&[root]), false);
        navigation.setViewControllers_animated(&NSArray::from_retained_slice(&kept), true);
    }

    /// How many sections come before the Macs: what needs the user and what works, each while there is any.
    fn offset(&self) -> usize {
        self.ivars().leads.borrow().len()
    }

    fn item(&self, path: &NSIndexPath) -> Option<Attention> {
        let leads = self.ivars().leads.borrow();
        let (_, items) = leads.get(lead_index(path.section()))?;
        items.get(usize::try_from(path.row()).ok()?).cloned()
    }

    fn group(&self, section: NSInteger) -> Option<(String, Vec<Workspace>)> {
        let index = usize::try_from(section).ok()?.checked_sub(self.offset())?;
        self.ivars().groups.borrow().get(index).cloned()
    }

    /// The kind of machine of section `section`; a Mac for the demo's.
    fn device(&self, section: NSInteger) -> Device {
        let index = usize::try_from(section)
            .ok()
            .and_then(|section| section.checked_sub(self.offset()));
        (index.and_then(|index| self.ivars().devices.borrow().get(index).copied())).unwrap_or(Device::Mac)
    }

    fn workspace(&self, path: &NSIndexPath) -> Option<Workspace> {
        self.group(path.section())?
            .1
            .get(usize::try_from(path.row()).ok()?)
            .cloned()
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
