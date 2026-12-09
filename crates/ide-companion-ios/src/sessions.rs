//! The second screen: a workspace's sessions, its terminals, agent threads and orders in a section each.

use std::cell::RefCell;

use ide_companion::{Kind, Session, Source, Workspace, sections};
use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSIndexPath, NSInteger, NSObjectProtocol, NSString};
use objc2_ui_kit::{
    NSIndexPathUIKitAdditions, UIListContentConfiguration, UIResponder, UIScrollViewDelegate, UITableView,
    UITableViewCell, UITableViewController, UITableViewDataSource, UITableViewDelegate, UITableViewStyle,
    UIViewController,
};

use crate::detail::DetailController;
use crate::look::{cell, guarded, kind_title, ns, session_symbol, status_colour, status_text, symbol};

pub(crate) struct Ivars {
    workspace: Workspace,
    sections: RefCell<Vec<(Kind, Vec<Session>)>>,
}

define_class!(
    // SAFETY: UITableViewController has no subclassing requirements and `SessionsController` does not implement Drop.
    #[unsafe(super(UITableViewController, UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionSessions"]
    #[ivars = Ivars]
    pub(crate) struct SessionsController;

    unsafe impl NSObjectProtocol for SessionsController {}

    unsafe impl UIScrollViewDelegate for SessionsController {}

    unsafe impl UITableViewDataSource for SessionsController {
        #[unsafe(method(numberOfSectionsInTableView:))]
        fn section_count(&self, _table: &UITableView) -> NSInteger {
            guarded(0, || {
                NSInteger::try_from(self.ivars().sections.borrow().len()).unwrap_or(0)
            })
        }

        #[unsafe(method(tableView:numberOfRowsInSection:))]
        fn row_count(&self, _table: &UITableView, section: NSInteger) -> NSInteger {
            guarded(0, || {
                let rows = self.section(section).map_or(0, |(_, s)| s.len());
                NSInteger::try_from(rows).unwrap_or(0)
            })
        }

        #[unsafe(method_id(tableView:titleForHeaderInSection:))]
        fn header(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || self.section(section).map(|(kind, _)| ns(kind_title(kind))))
        }

        #[unsafe(method_id(tableView:cellForRowAtIndexPath:))]
        fn cell_at(&self, table: &UITableView, path: &NSIndexPath) -> Retained<UITableViewCell> {
            let mtm = self.mtm();
            guarded(UITableViewCell::new(mtm), || self.row(table, path, mtm))
        }
    }

    unsafe impl UITableViewDelegate for SessionsController {
        #[unsafe(method(tableView:didSelectRowAtIndexPath:))]
        fn select(&self, table: &UITableView, path: &NSIndexPath) {
            guarded((), || {
                table.deselectRowAtIndexPath_animated(path, true);
                if let Some(session) = self.session(path) {
                    self.push(&session, true);
                }
            });
        }
    }
);

impl SessionsController {
    pub(crate) fn new(mtm: MainThreadMarker, source: &dyn Source, workspace: &Workspace) -> Retained<Self> {
        let sections = sections(&source.sessions(&workspace.id));
        let this = Self::alloc(mtm).set_ivars(Ivars {
            workspace: workspace.clone(),
            sections: RefCell::new(sections),
        });
        // SAFETY: `initWithStyle:` is UITableViewController's designated initializer and the ivars are set.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithStyle: UITableViewStyle::InsetGrouped] };
        this.setTitle(Some(&ns(&workspace.name)));
        this
    }

    /// Shows session `id`'s details without animation.
    pub(crate) fn open(&self, id: &str) {
        let found = self
            .ivars()
            .sections
            .borrow()
            .iter()
            .flat_map(|(_, s)| s)
            .find(|s| s.id == id)
            .cloned();
        if let Some(session) = found {
            self.push(&session, false);
        }
    }

    /// Shows the workspace's sessions as `source` has them now.
    pub(crate) fn update(&self, source: &dyn Source) {
        *self.ivars().sections.borrow_mut() = sections(&source.sessions(&self.ivars().workspace.id));
        if let Some(table) = self.tableView() {
            table.reloadData();
        }
    }

    fn push(&self, session: &Session, animated: bool) {
        let Some(navigation) = self.navigationController() else {
            return;
        };
        let next = DetailController::new(self.mtm(), &self.ivars().workspace, session);
        navigation.pushViewController_animated(&next, animated);
    }

    fn section(&self, section: NSInteger) -> Option<(Kind, Vec<Session>)> {
        self.ivars()
            .sections
            .borrow()
            .get(usize::try_from(section).ok()?)
            .cloned()
    }

    fn session(&self, path: &NSIndexPath) -> Option<Session> {
        self.section(path.section())?
            .1
            .get(usize::try_from(path.row()).ok()?)
            .cloned()
    }

    fn row(&self, table: &UITableView, path: &NSIndexPath, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
        let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
        if let Some(session) = self.session(path) {
            content.setText(Some(&ns(&session.title)));
            let line = format!("{} · {}", status_text(session.status), session.detail);
            content.setSecondaryText(Some(&ns(&line)));
            content
                .secondaryTextProperties()
                .setColor(&status_colour(session.status));
            let (name, tint) = session_symbol(&session);
            symbol(&content, name, &tint);
        }
        cell(table, &content, true, mtm)
    }
}
