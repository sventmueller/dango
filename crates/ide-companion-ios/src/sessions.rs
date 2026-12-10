//! The second screen: a workspace's sessions, its terminals, agent threads and orders in a section each.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use ide_companion::{Kind, Session, Source, Workspace, sections};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::{NSIndexPath, NSInteger, NSObjectProtocol, NSString};
use objc2_ui_kit::{
    NSIndexPathUIKitAdditions, NSObjectUIAccessibility, UIBarButtonItem, UIBarButtonSystemItem,
    UIListContentConfiguration, UIResponder, UIScrollViewDelegate, UITableView, UITableViewCell, UITableViewController,
    UITableViewDataSource, UITableViewDelegate, UITableViewStyle, UIViewController,
};
use splat_i18n::t;

use crate::compose;
use crate::look::{cell, guarded, kind_title, ns, session_image, status_colour, status_text};
use crate::order::OrderController;
use crate::pending::{MARK, PATIENCE, Placeholders};
use crate::project;
use crate::thread::ThreadController;

pub(crate) struct Ivars {
    workspace: Workspace,
    /// The demo's sessions, whose threads come from the demo too.
    demo: bool,
    /// The sessions the Mac lists.
    listed: RefCell<Vec<Session>>,
    /// Threads asked for that the Mac does not list yet.
    pending: RefCell<Placeholders>,
    sections: RefCell<Vec<(Kind, Vec<Session>)>>,
    /// The rows of the project's section, above the sessions.
    project: RefCell<Vec<project::Row>>,
}

/// The project's section comes first, the sessions' sections after it.
const PROJECT: NSInteger = 0;

define_class!(
    // SAFETY: UITableViewController has no subclassing requirements and `SessionsController` does not implement Drop.
    #[unsafe(super(UITableViewController, UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionSessions"]
    #[ivars = Ivars]
    pub(crate) struct SessionsController;

    unsafe impl NSObjectProtocol for SessionsController {}

    impl SessionsController {
        #[unsafe(method(compose:))]
        fn compose(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(item) = sender.and_then(|s| s.downcast_ref::<UIBarButtonItem>()) {
                    compose::offer(self, item, &self.ivars().workspace, self.ivars().demo);
                }
            });
        }
    }

    unsafe impl UIScrollViewDelegate for SessionsController {}

    unsafe impl UITableViewDataSource for SessionsController {
        #[unsafe(method(numberOfSectionsInTableView:))]
        fn section_count(&self, _table: &UITableView) -> NSInteger {
            guarded(0, || {
                NSInteger::try_from(self.ivars().sections.borrow().len() + 1).unwrap_or(0)
            })
        }

        #[unsafe(method(tableView:numberOfRowsInSection:))]
        fn row_count(&self, _table: &UITableView, section: NSInteger) -> NSInteger {
            guarded(0, || {
                let rows = if section == PROJECT {
                    self.ivars().project.borrow().len()
                } else {
                    self.section(section).map_or(0, |(_, s)| s.len())
                };
                NSInteger::try_from(rows).unwrap_or(0)
            })
        }

        #[unsafe(method_id(tableView:titleForHeaderInSection:))]
        fn header(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || {
                if section == PROJECT {
                    return Some(ns(t("Projekt")));
                }
                self.section(section).map(|(kind, _)| ns(kind_title(kind)))
            })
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
                if path.section() == PROJECT {
                    return self.open_row(path);
                }
                match self.session(path) {
                    Some(session) if session.id.starts_with(MARK) => {
                        if session.status == ide_companion::Status::Failed {
                            self.not_opened(&session.id);
                        }
                    }
                    Some(session) => self.push(&session, true),
                    None => {}
                }
            });
        }
    }
);

impl SessionsController {
    pub(crate) fn new(mtm: MainThreadMarker, source: &dyn Source, workspace: &Workspace, demo: bool) -> Retained<Self> {
        let listed = source.sessions(&workspace.id);
        let this = Self::alloc(mtm).set_ivars(Ivars {
            workspace: workspace.clone(),
            demo,
            sections: RefCell::new(sections(&listed)),
            listed: RefCell::new(listed),
            pending: RefCell::new(Placeholders::default()),
            project: RefCell::new(project::rows(workspace)),
        });
        // SAFETY: `initWithStyle:` is UITableViewController's designated initializer and the ivars are set.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithStyle: UITableViewStyle::InsetGrouped] };
        this.setTitle(Some(&ns(&workspace.name)));
        // SAFETY: the controller answers `compose:` and owns the item through its navigation item.
        let item = unsafe {
            UIBarButtonItem::initWithBarButtonSystemItem_target_action(
                UIBarButtonItem::alloc(mtm),
                UIBarButtonSystemItem::Compose,
                Some(&this),
                Some(sel!(compose:)),
            )
        };
        item.setAccessibilityLabel(Some(&ns(t("Neu"))), mtm);
        this.navigationItem().setRightBarButtonItem(Some(&item));
        this
    }

    /// Shows what `path` names without animation: a project screen such as `git` or a session's id, either followed
    /// by `/` and what to open in it.
    pub(crate) fn open(&self, path: &str) {
        let (first, rest) = path.split_once('/').map_or((path, None), |(f, r)| (f, Some(r)));
        if let Some(place) = project::named(&self.ivars().workspace, first) {
            return self.open_place(place, rest, false);
        }
        let found = self
            .ivars()
            .sections
            .borrow()
            .iter()
            .flat_map(|(_, s)| s)
            .find(|s| s.id == first)
            .cloned();
        if let Some(session) = found {
            self.push(&session, false);
            if session.kind == Kind::Agent
                && let Some(rest) = rest.and_then(|r| r.strip_prefix("changes"))
                && let Some(navigation) = self.navigationController()
            {
                let then = rest.strip_prefix('/');
                let changes = crate::changes::controller(self.mtm(), &session.id, self.ivars().demo, then);
                navigation.pushViewController_animated(&changes, false);
            }
        }
    }

    fn open_row(&self, path: &NSIndexPath) {
        let row = usize::try_from(path.row()).ok();
        let place = row.and_then(|n| self.ivars().project.borrow().get(n).map(|r| r.place));
        if let Some(place) = place {
            self.open_place(place, None, true);
        }
    }

    fn open_place(&self, place: project::Place, then: Option<&str>, animated: bool) {
        let Some(navigation) = self.navigationController() else {
            return;
        };
        let next = project::screen(self.mtm(), place, &self.ivars().workspace, self.ivars().demo, then);
        navigation.pushViewController_animated(&next, animated);
    }

    /// Shows the workspace's sessions as `source` has them now; a thread asked for that arrived replaces its row.
    pub(crate) fn update(&self, source: &dyn Source) {
        let listed = source.sessions(&self.ivars().workspace.id);
        let id = &self.ivars().workspace.id;
        if let Some(workspace) = source.workspaces().into_iter().find(|w| w.id == *id) {
            *self.ivars().project.borrow_mut() = project::rows(&workspace);
        }
        self.ivars().pending.borrow_mut().settle(&listed);
        *self.ivars().listed.borrow_mut() = listed;
        self.redraw();
    }

    /// A thread of `agent` titled `title` was asked for: its row shows until the Mac lists it; gives the row's id.
    pub(crate) fn opening(&self, title: &str, agent: &str) -> String {
        let id = self
            .ivars()
            .pending
            .borrow_mut()
            .add(title, agent, &self.ivars().listed.borrow(), Instant::now());
        self.redraw();
        let me = dispatch2::MainThreadBound::new(objc2::rc::Weak::from(self), self.mtm());
        let when = dispatch2::DispatchTime::try_from(PATIENCE + Duration::from_millis(100))
            .unwrap_or(dispatch2::DispatchTime::NOW);
        let _ = dispatch2::DispatchQueue::main().after(when, move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            if let Some(this) = me.get(mtm).load() {
                guarded((), || this.redraw());
            }
        });
        id
    }

    /// Row `id` goes: its command was not stored, or the user tapped it after it failed.
    pub(crate) fn not_opened(&self, id: &str) {
        self.ivars().pending.borrow_mut().remove(id);
        self.redraw();
    }

    fn redraw(&self) {
        let mut all = self.ivars().listed.borrow().clone();
        all.extend(
            self.ivars()
                .pending
                .borrow()
                .sessions(&self.ivars().workspace.id, Instant::now()),
        );
        *self.ivars().sections.borrow_mut() = sections(&all);
        if let Some(table) = self.tableView() {
            table.reloadData();
        }
    }

    fn push(&self, session: &Session, animated: bool) {
        let Some(navigation) = self.navigationController() else {
            return;
        };
        let mtm = self.mtm();
        let next: Retained<UIViewController> = match session.kind {
            Kind::Agent => ThreadController::new(
                mtm,
                &session.id,
                &session.title,
                session.agent.as_deref(),
                self.ivars().demo,
            )
            .into_super(),
            Kind::Order => OrderController::new(mtm, &session.id, &session.title, self.ivars().demo)
                .into_super()
                .into_super(),
            Kind::Terminal => {
                crate::terminal::controller(mtm, &session.id, &session.title, self.ivars().demo).into_super()
            }
        };
        navigation.pushViewController_animated(&next, animated);
    }

    fn section(&self, section: NSInteger) -> Option<(Kind, Vec<Session>)> {
        self.ivars()
            .sections
            .borrow()
            .get(usize::try_from(section - 1).ok()?)
            .cloned()
    }

    fn session(&self, path: &NSIndexPath) -> Option<Session> {
        self.section(path.section())?
            .1
            .get(usize::try_from(path.row()).ok()?)
            .cloned()
    }

    fn row(&self, table: &UITableView, path: &NSIndexPath, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
        if path.section() == PROJECT {
            let project = self.ivars().project.borrow();
            if let Some(row) = usize::try_from(path.row()).ok().and_then(|n| project.get(n)) {
                return project::cell_of(table, row, mtm);
            }
        }
        let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
        let mut opens = true;
        if let Some(session) = self.session(path) {
            content.setText(Some(&ns(&session.title)));
            content.textProperties().setNumberOfLines(2);
            let placeholder = session.id.starts_with(MARK);
            opens = !placeholder;
            let line = match (placeholder, session.status) {
                (true, ide_companion::Status::Failed) => {
                    t("Der Mac hat den Thread nicht geöffnet. Tippen zum Entfernen.").to_owned()
                }
                (true, _) => t("Wird auf dem Mac erstellt …").to_owned(),
                (false, status) if session.detail.is_empty() => status_text(status).to_owned(),
                (false, status) => format!("{} · {}", status_text(status), session.detail),
            };
            content.setSecondaryText(Some(&ns(&line)));
            content
                .secondaryTextProperties()
                .setColor(&status_colour(session.status));
            session_image(&content, &session);
        }
        cell(table, &content, opens, mtm)
    }
}
