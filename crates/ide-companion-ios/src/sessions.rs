//! The second screen: a workspace's sessions, its terminals, agent threads and orders in a section each.

use std::cell::{OnceCell, RefCell};
use std::time::{Duration, Instant};

use ide_companion::{Detail, Kind, Session, Source, Want, Workspace};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_core_foundation::{CGFloat, CGPoint};
use objc2_foundation::{NSArray, NSIndexPath, NSInteger, NSObjectProtocol, NSString};
use objc2_ui_kit::{
    NSIndexPathUIKitAdditions, NSLineBreakMode, NSObjectUIAccessibility, UIBarButtonItem, UIBarButtonSystemItem,
    UIContextMenuConfiguration, UIListContentConfiguration, UINavigationItemLargeTitleDisplayMode, UIResponder,
    UIScrollView, UIScrollViewDelegate, UITableView, UITableViewAutomaticDimension, UITableViewCell,
    UITableViewController, UITableViewDataSource, UITableViewDelegate, UITableViewRowAnimation, UITableViewStyle,
    UIViewController,
};
use splat_i18n::t;

use crate::appearance::{Drawn, cell, guarded, kind_title, ns, session_image, session_name, status_colour};
use crate::compose;
use crate::order::OrderController;
use crate::pending::{MARK, PATIENCE};
use crate::project;
use crate::screen;
use crate::sessions_model::board::{Board, PROJECT, Redraw};
use crate::sessions_model::project::Place;
use crate::sessions_model::rows::{Ending, end_item};
use crate::thread::ThreadController;

/// What a workspace's screen asks the list of servers it was opened from.
pub(crate) trait Servers {
    /// Whether the server of `workspace` trusts its folder when the iPhone asks.
    fn can_trust(&self, workspace: &str) -> bool;
    /// Whether the server of `workspace` says it can `what`, one of [`ide_companion::SERVER_CAN`].
    fn server_can(&self, workspace: &str, what: &str) -> bool;
}

pub(crate) struct Ivars {
    workspace: Workspace,
    servers: Box<dyn Servers>,
    /// The demo's sessions, whose threads come from the demo too.
    demo: bool,
    board: RefCell<Board>,
    header: OnceCell<Header>,
    /// The agents' four-coloured symbols drawn so far.
    drawn: RefCell<Drawn>,
}

mod header;
mod opening;
mod tabs;
mod terminals;
use header::Header;
define_class!(
    // SAFETY: UITableViewController has no subclassing requirements and `SessionsController` does not implement Drop.
    #[unsafe(super(UITableViewController, UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionSessions"]
    #[ivars = Ivars]
    pub(crate) struct SessionsController;

    unsafe impl NSObjectProtocol for SessionsController {}

    impl SessionsController {
        #[unsafe(method(viewDidLoad))]
        fn did_load(&self) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewDidLoad] };
            guarded((), || {
                let header = Header::new(self.mtm(), &self.ivars().workspace.name);
                if let Some(table) = self.tableView() {
                    table.setTableHeaderView(Some(&header.root));
                }
                let _ = self.ivars().header.set(header);
                self.show_git();
            });
        }

        #[unsafe(method(viewWillAppear:))]
        fn will_appear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewWillAppear: animated] };
            guarded((), || self.load_git());
        }

        #[unsafe(method(compose:))]
        fn compose(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(item) = sender.and_then(|s| s.downcast_ref::<UIBarButtonItem>()) {
                    compose::offer(self, item, &self.ivars().workspace, self.ivars().demo);
                }
            });
        }
    }

    unsafe impl UIScrollViewDelegate for SessionsController {
        #[unsafe(method(scrollViewDidScroll:))]
        fn scrolled(&self, scroll: &UIScrollView) {
            guarded((), || self.title_in_bar(scroll));
        }
    }

    unsafe impl UITableViewDataSource for SessionsController {
        #[unsafe(method(numberOfSectionsInTableView:))]
        fn section_count(&self, _table: &UITableView) -> NSInteger {
            guarded(0, || count(self.ivars().board.borrow().sections()))
        }

        #[unsafe(method(tableView:numberOfRowsInSection:))]
        fn row_count(&self, _table: &UITableView, section: NSInteger) -> NSInteger {
            guarded(0, || count(self.ivars().board.borrow().rows(index(section))))
        }

        #[unsafe(method_id(tableView:titleForHeaderInSection:))]
        fn header(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || {
                if index(section) == PROJECT {
                    return Some(ns(t("Projekt")));
                }
                (self.ivars().board.borrow().kind(index(section))).map(|kind| ns(kind_title(kind)))
            })
        }

        #[unsafe(method_id(tableView:cellForRowAtIndexPath:))]
        fn cell_at(&self, table: &UITableView, path: &NSIndexPath) -> Retained<UITableViewCell> {
            let mtm = self.mtm();
            guarded(UITableViewCell::new(mtm), || self.row(table, path, mtm))
        }
    }

    unsafe impl UITableViewDelegate for SessionsController {
        #[unsafe(method(tableView:heightForRowAtIndexPath:))]
        fn height(&self, _table: &UITableView, path: &NSIndexPath) -> CGFloat {
            if index(path.section()) == PROJECT {
                // SAFETY: the constant is an immutable number UIKit exports.
                return unsafe { UITableViewAutomaticDimension };
            }
            session_height(self.mtm())
        }

        #[unsafe(method(tableView:didSelectRowAtIndexPath:))]
        fn select(&self, table: &UITableView, path: &NSIndexPath) {
            guarded((), || {
                table.deselectRowAtIndexPath_animated(path, true);
                self.tapped_at(path);
            });
        }

        #[unsafe(method_id(tableView:contextMenuConfigurationForRowAtIndexPath:point:))]
        fn menu(
            &self,
            _table: &UITableView,
            path: &NSIndexPath,
            _point: CGPoint,
        ) -> Option<Retained<UIContextMenuConfiguration>> {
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

impl SessionsController {
    pub(crate) fn new(
        mtm: MainThreadMarker,
        (source, servers): (&dyn Source, Box<dyn Servers>),
        workspace: &Workspace,
        demo: bool,
    ) -> Retained<Self> {
        let board = Board::new(workspace, source.sessions(&workspace.id));
        let this = Self::alloc(mtm).set_ivars(Ivars {
            workspace: workspace.clone(),
            servers,
            demo,
            board: RefCell::new(board),
            header: OnceCell::new(),
            drawn: RefCell::new(Drawn::new()),
        });
        // SAFETY: `initWithStyle:` is UITableViewController's designated initializer and the ivars are set.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithStyle: UITableViewStyle::InsetGrouped] };
        this.setTitle(Some(&ns(&workspace.name)));
        let navigation = this.navigationItem();
        navigation.setLargeTitleDisplayMode(UINavigationItemLargeTitleDisplayMode::Never);
        // The name stands in the header row below, and enters the bar only once that row scrolls under it.
        navigation.setTitle(None);
        // SAFETY: the controller answers `compose:` and owns the item through its navigation item.
        let item = unsafe {
            UIBarButtonItem::initWithBarButtonSystemItem_target_action(
                UIBarButtonItem::alloc(mtm),
                UIBarButtonSystemItem::Compose,
                Some(&this),
                Some(sel!(compose:)),
            )
        };
        item.setAccessibilityLabel(Some(&ns(t("Neu anlegen"))), mtm);
        this.navigationItem().setRightBarButtonItem(Some(&item));
        if !demo {
            this.take_outbox();
        }
        this
    }

    /// Shows what `path` names without animation: a project screen such as `git` or a session's id, either followed
    /// by `/` and what to open in it.
    pub(crate) fn open(&self, path: &str) {
        let (first, rest) = path.split_once('/').map_or((path, None), |(f, r)| (f, Some(r)));
        let place = self.ivars().board.borrow().place(first);
        if let Some(place) = place {
            return self.open_place(place, rest, false);
        }
        let found = self.ivars().board.borrow().shown(first).cloned();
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

    fn tapped_at(&self, path: &NSIndexPath) {
        let (section, row) = (index(path.section()), index(path.row()));
        if section == PROJECT {
            let place = self.ivars().board.borrow().project(row).map(|row| row.place);
            if let Some(place) = place {
                self.open_place(place, None, true);
            }
        } else if let Some(session) = self.session(path) {
            self.tapped(&session);
        }
    }

    fn open_place(&self, place: Place, then: Option<&str>, animated: bool) {
        let Some(navigation) = self.navigationController() else {
            return;
        };
        let next = project::screen(self.mtm(), place, &self.ivars().workspace, self.ivars().demo, then);
        navigation.pushViewController_animated(&next, animated);
    }

    /// Shows the workspace's sessions as `source` has them now; a thread asked for that arrived replaces its row.
    pub(crate) fn update(&self, source: &dyn Source) {
        let update = self.ivars().board.borrow_mut().update(source, Instant::now());
        if update.copy {
            self.show_git();
            self.load_git();
        }
        self.show_rows(update.redraw);
        self.open_wanted(update.open);
    }

    /// A thread of `agent` titled `title` was asked for: its row shows until the Mac lists it; gives the row's id.
    fn opening(&self, title: &str, agent: &str) -> String {
        let row = self.ivars().board.borrow_mut().ask(title, agent, Instant::now());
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
        row
    }

    /// Row `id`'s thread is opened by command `command`, which goes out now.
    fn opening_sent(&self, id: &str, command: &str) {
        self.ivars().board.borrow_mut().sent(id, command);
    }

    /// Row `id` goes: its command was not stored, or the user tapped it after it failed.
    fn not_opened(&self, id: &str) {
        self.ivars().board.borrow_mut().not_opened(id);
        self.redraw();
    }

    fn redraw(&self) {
        let redraw = self.ivars().board.borrow_mut().redraw(Instant::now());
        self.show_rows(redraw);
    }

    /// Shows the sessions again, loading only the rows that changed, so a context menu that opens stays.
    fn show_rows(&self, redraw: Redraw) {
        self.name_command();
        let Some(table) = self.tableView() else { return };
        let changed = match redraw {
            Redraw::Nothing => return,
            Redraw::Everything => return table.reloadData(),
            Redraw::Rows(changed) => changed,
        };
        let paths: Vec<Retained<NSIndexPath>> = changed
            .into_iter()
            .filter_map(|(section, row)| {
                Some(NSIndexPath::indexPathForRow_inSection(
                    NSInteger::try_from(row).ok()?,
                    NSInteger::try_from(section).ok()?,
                ))
            })
            .collect();
        table.reloadRowsAtIndexPaths_withRowAnimation(
            &NSArray::from_retained_slice(&paths),
            UITableViewRowAnimation::None,
        );
    }

    fn push(&self, session: &Session, animated: bool) {
        let Some(navigation) = self.navigationController() else {
            return;
        };
        let mtm = self.mtm();
        let next: Retained<UIViewController> = match session.kind {
            Kind::Agent => {
                let thread = ThreadController::new(
                    mtm,
                    &session.id,
                    &self.ivars().workspace.name,
                    &session.title,
                    session.agent.as_deref(),
                    self.ivars().demo,
                );
                let board = self.ivars().board.borrow();
                thread.listed(session, board.ids(), board.runs());
                if board.starts(&session.id) {
                    thread.starting();
                }
                thread.into_super()
            }
            Kind::Order => OrderController::new(mtm, &session.id, &session.title, self.ivars().demo)
                .into_super()
                .into_super(),
            Kind::Terminal => return self.show_terminal(&session.id, &session.title, animated),
        };
        navigation.pushViewController_animated(&next, animated);
    }

    /// The context menu of a session's row: a red item that closes its terminal or agent, or deletes its order.
    fn menu_of(&self, path: &NSIndexPath) -> Option<Retained<UIContextMenuConfiguration>> {
        let session = self.session(path).filter(|session| !session.id.starts_with(MARK))?;
        let (title, symbol) = end_item(session.kind);
        let weak = objc2::rc::Weak::from(self);
        let item = screen::destructive(self.mtm(), title, symbol, move || {
            if let Some(this) = weak.load() {
                this.confirm_end(&session);
            }
        });
        screen::menu(self.mtm(), vec![item])
    }

    /// Asks whether to close or delete `session`, and has the Mac do it; its row goes at once and comes back when the
    /// Mac refuses.
    fn confirm_end(&self, session: &Session) {
        let id = session.id.clone();
        let server = crate::direct::server_of(&self.ivars().workspace);
        let ending = Ending::of(session, server.as_deref());
        let weak = objc2::rc::Weak::from(self);
        let demo = self.ivars().demo;
        let action = ending.action;
        screen::confirm(self, &ending.title, &ending.message, ending.button, true, move || {
            let Some(this) = weak.load() else { return };
            this.ivars().board.borrow_mut().end(&id);
            this.redraw();
            let id = id.clone();
            screen::perform(&*this, action.clone(), demo, move |this: &Self, done| {
                if !done {
                    this.ivars().board.borrow_mut().not_ended(&id);
                    this.redraw();
                }
            });
        });
    }

    fn session(&self, path: &NSIndexPath) -> Option<Session> {
        (self
            .ivars()
            .board
            .borrow()
            .session(index(path.section()), index(path.row())))
        .cloned()
    }

    fn row(&self, table: &UITableView, path: &NSIndexPath, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
        if index(path.section()) == PROJECT
            && let Some(row) = self.ivars().board.borrow().project(index(path.row()))
        {
            return project::cell_of(table, row, mtm);
        }
        let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
        let mut opens = true;
        if let Some(session) = self.session(path) {
            content.setText(Some(&ns(&session_name(&session))));
            content.textProperties().setNumberOfLines(2);
            content.secondaryTextProperties().setNumberOfLines(1);
            content
                .secondaryTextProperties()
                .setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            let server = crate::direct::server_of(&self.ivars().workspace);
            let line;
            (line, opens) = self.ivars().board.borrow().line(&session, server.as_deref());
            content.setSecondaryText(Some(&ns(&line)));
            content
                .secondaryTextProperties()
                .setColor(&status_colour(session.status));
            session_image(&content, &session, &mut self.ivars().drawn.borrow_mut());
        }
        cell(table, &content, opens, mtm)
    }

    /// Reads the working copy's changes for the header's balance; without an answer the workspace list's stay.
    fn load_git(&self) {
        let want = Want::Git {
            workspace: self.ivars().workspace.id.clone(),
        };
        screen::load(self, self.mtm(), want, self.ivars().demo, |this: &Self, found| {
            if let Ok(Detail::Git(view)) = found {
                this.ivars().board.borrow_mut().copy.answered(view);
                this.show_git();
            }
        });
    }

    /// Shows the repository's folder, branch and balance: the workspace list's at once, what the Mac answered about the
    /// working copy once it came.
    fn show_git(&self) {
        let Some(header) = self.ivars().header.get() else {
            return;
        };
        let board = self.ivars().board.borrow();
        header.show(&board.copy.location(&self.ivars().workspace), board.copy.lines());
    }

    /// Puts the name in the navigation bar once the header's name scrolled under it.
    fn title_in_bar(&self, scroll: &UIScrollView) {
        let Some(header) = self.ivars().header.get() else {
            return;
        };
        let scrolled = scroll.contentOffset().y + scroll.adjustedContentInset().top;
        let under = scrolled >= header.name_bottom();
        let title = under.then(|| ns(&self.ivars().workspace.name));
        let item = self.navigationItem();
        if item.title().is_some() != under {
            item.setTitle(title.as_deref());
        }
    }
}

/// The height of every session row: two lines of title and one of status, so that all rows match.
fn session_height(mtm: MainThreadMarker) -> CGFloat {
    let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
    let margins = content.directionalLayoutMargins();
    // SAFETY: reading the line heights of fonts UIKit just made.
    let (title, status) = unsafe {
        (
            content.textProperties().font().lineHeight(),
            content.secondaryTextProperties().font().lineHeight(),
        )
    };
    (2.0 * title + status + content.textToSecondaryTextVerticalPadding() + margins.top + margins.bottom).ceil()
}
