//! The first screen: the workspaces open on the user's Macs, one section per Mac.

use std::cell::RefCell;
use std::rc::Rc;

use dispatch2::{DispatchQueue, MainThreadBound};

use ide_companion::{Demo, Snapshots, Source, Workspace, macs};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::{NSIndexPath, NSInteger, NSNotificationCenter, NSObjectProtocol, NSString};
use objc2_ui_kit::{
    NSIndexPathUIKitAdditions, UIColor, UIControlEvents, UIListContentConfiguration, UIRefreshControl, UIResponder,
    UIScrollViewDelegate, UITableView, UITableViewCell, UITableViewController, UITableViewDataSource,
    UITableViewDelegate, UITableViewStyle, UIViewController,
};
use splat_i18n::t;

use crate::app::with_cloud;
use crate::link::{self, CHANGED};
use crate::look::{cell, guarded, ns, symbol};
use crate::sessions::SessionsController;

pub(crate) struct Ivars {
    /// The fixed demo workspaces instead of the Macs' snapshots.
    demo: bool,
    source: RefCell<Rc<dyn Source>>,
    groups: RefCell<Vec<(String, Vec<Workspace>)>>,
    /// The `-open` path, until the snapshots holding it have arrived.
    pending: RefCell<Option<String>>,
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
        fn refresh(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.load());
        }
    }

    unsafe impl UIScrollViewDelegate for WorkspacesController {}

    unsafe impl UITableViewDataSource for WorkspacesController {
        #[unsafe(method(numberOfSectionsInTableView:))]
        fn section_count(&self, _table: &UITableView) -> NSInteger {
            guarded(0, || count(self.ivars().groups.borrow().len()))
        }

        #[unsafe(method(tableView:numberOfRowsInSection:))]
        fn row_count(&self, _table: &UITableView, section: NSInteger) -> NSInteger {
            guarded(0, || count(self.group(section).map_or(0, |(_, w)| w.len())))
        }

        #[unsafe(method_id(tableView:titleForHeaderInSection:))]
        fn header(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || self.group(section).map(|(mac, _)| ns(&mac)))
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
                if let Some(workspace) = self.workspace(path) {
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
            source: RefCell::new(source),
            groups: RefCell::new(groups),
            pending: RefCell::new(None),
        });
        // SAFETY: `initWithStyle:` is UITableViewController's designated initializer and the ivars are set.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithStyle: UITableViewStyle::InsetGrouped] };
        this.setTitle(Some(&ns(t("Arbeitsbereiche"))));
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
            }
        }
        this
    }

    /// Asks CloudKit for every Mac's snapshot and shows them when they arrive.
    fn load(&self) {
        let mtm = self.mtm();
        let this = MainThreadBound::new(Weak::from(self), mtm);
        with_cloud(mtm, |cloud| {
            link::snapshots(cloud, move |found| {
                DispatchQueue::main().exec_async(move || {
                    let Some(mtm) = MainThreadMarker::new() else {
                        return;
                    };
                    if let Some(this) = this.get(mtm).load() {
                        guarded((), || this.show(found));
                    }
                });
            });
        });
    }

    fn show(&self, found: Option<Snapshots>) {
        if let Some(control) = self.refreshControl() {
            control.endRefreshing();
        }
        let Some(found) = found else {
            return;
        };
        let source: Rc<dyn Source> = Rc::new(found);
        *self.ivars().groups.borrow_mut() = macs(&source.workspaces());
        *self.ivars().source.borrow_mut() = Rc::clone(&source);
        if let Some(table) = self.tableView() {
            table.reloadData();
        }
        if let Some(navigation) = self.navigationController() {
            for shown in navigation.viewControllers() {
                if let Some(sessions) = shown.downcast_ref::<SessionsController>() {
                    sessions.update(&*source);
                }
            }
        }
        let pending = self.ivars().pending.borrow_mut().take();
        if let Some(path) = pending {
            self.open(&path);
        }
    }

    /// Shows the sessions of workspace and, after a slash, session `path`, without animation.
    pub(crate) fn open(&self, path: &str) {
        let (workspace, session) = path.split_once('/').map_or((path, None), |(w, s)| (w, Some(s)));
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
            None if !self.ivars().demo => *self.ivars().pending.borrow_mut() = Some(path.to_owned()),
            None => {}
        }
    }

    fn push(&self, workspace: &Workspace, session: Option<&str>, animated: bool) {
        let Some(navigation) = self.navigationController() else {
            return;
        };
        let source = Rc::clone(&self.ivars().source.borrow());
        let next = SessionsController::new(self.mtm(), &*source, workspace);
        navigation.pushViewController_animated(&next, animated);
        if let Some(session) = session {
            next.open(session);
        }
    }

    fn group(&self, section: NSInteger) -> Option<(String, Vec<Workspace>)> {
        self.ivars()
            .groups
            .borrow()
            .get(usize::try_from(section).ok()?)
            .cloned()
    }

    fn workspace(&self, path: &NSIndexPath) -> Option<Workspace> {
        self.group(path.section())?
            .1
            .get(usize::try_from(path.row()).ok()?)
            .cloned()
    }

    fn row(&self, table: &UITableView, path: &NSIndexPath, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
        let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
        if let Some(workspace) = self.workspace(path) {
            content.setText(Some(&ns(&workspace.name)));
            let place = match &workspace.remote {
                Some(server) => format!("{server}: {}", workspace.path),
                None => workspace.path.clone(),
            };
            content.setSecondaryText(Some(&ns(&place)));
            content
                .secondaryTextProperties()
                .setColor(&UIColor::secondaryLabelColor());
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
