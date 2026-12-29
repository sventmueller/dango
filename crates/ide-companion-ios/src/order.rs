//! The order screen (E254): an order of the Software Factory as its Mac reads it on demand, with its state,
//! description, criteria, open requests, checks and changed files, and what the user can do with it now. A draft
//! shows a form to edit and start it instead.

mod cells;
mod draft;

use std::cell::RefCell;
use std::ptr::NonNull;

use block2::RcBlock;
use ide_companion::{Action, OrderAct, OrderAction, Want};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_foundation::{NSIndexPath, NSInteger, NSObjectProtocol, NSString};
use objc2_ui_kit::{
    NSIndexPathUIKitAdditions, UIActivityIndicatorView, UIActivityIndicatorViewStyle, UIAlertAction,
    UIAlertActionStyle, UIAlertController, UIAlertControllerStyle, UIBarButtonItem, UIButton,
    UIContentUnavailableConfiguration, UIControlEvents, UIImage, UIRefreshControl, UIResponder, UIScrollViewDelegate,
    UIScrollViewKeyboardDismissMode, UISwipeActionsConfiguration, UITableView, UITableViewCell, UITableViewController,
    UITableViewDataSource, UITableViewDelegate, UITableViewStyle, UITextView, UITextViewDelegate, UIView,
    UIViewController,
};
use splat_i18n::{t, tf};

use crate::appearance::{guarded, ns};
use crate::order_model::state::{Cover, Order, Step, Tap, answer};
use crate::order_model::{Part, header, others};
use crate::{remote, ui_helpers, write_sheet};

pub(crate) struct Ivars {
    session: String,
    demo: bool,
    order: RefCell<Order>,
    /// The description's text and its set view, so scrolling it back in does not set the markdown again.
    description: RefCell<Option<(String, Retained<UIView>)>>,
    /// A draft's start button, enabled as the edits go.
    start: RefCell<Option<Weak<UIButton>>>,
}

define_class!(
    // SAFETY: UITableViewController has no subclassing requirements and `OrderController` does not implement Drop.
    #[unsafe(super(UITableViewController, UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionOrder"]
    #[ivars = Ivars]
    pub(crate) struct OrderController;

    unsafe impl NSObjectProtocol for OrderController {}

    impl OrderController {
        #[unsafe(method(refresh:))]
        fn refresh(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.load());
        }

        #[unsafe(method(viewWillDisappear:))]
        fn will_disappear(&self, animated: bool) {
            // SAFETY: calling the superclass's implementation of the same method.
            let _: () = unsafe { msg_send![super(self), viewWillDisappear: animated] };
            guarded((), || {
                if self.isMovingFromParentViewController() {
                    self.save_on_leaving();
                }
            });
        }
    }

    unsafe impl UIScrollViewDelegate for OrderController {}

    unsafe impl UITextViewDelegate for OrderController {
        #[unsafe(method(textViewDidChange:))]
        fn text_changed(&self, text: &UITextView) {
            guarded((), || self.description_changed(text));
        }
    }

    unsafe impl UITableViewDataSource for OrderController {
        #[unsafe(method(numberOfSectionsInTableView:))]
        fn section_count(&self, _table: &UITableView) -> NSInteger {
            guarded(0, || count(self.ivars().order.borrow().sections()))
        }

        #[unsafe(method(tableView:numberOfRowsInSection:))]
        fn row_count(&self, _table: &UITableView, section: NSInteger) -> NSInteger {
            guarded(0, || count(self.ivars().order.borrow().rows(index(section))))
        }

        #[unsafe(method_id(tableView:titleForHeaderInSection:))]
        fn header(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || self.part(section).and_then(header).map(ns))
        }

        #[unsafe(method_id(tableView:titleForFooterInSection:))]
        fn footer(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || self.ivars().order.borrow().footer(index(section)).map(|f| ns(&f)))
        }

        #[unsafe(method_id(tableView:cellForRowAtIndexPath:))]
        fn cell_at(&self, table: &UITableView, path: &NSIndexPath) -> Retained<UITableViewCell> {
            let mtm = self.mtm();
            guarded(UITableViewCell::new(mtm), || self.cell(table, path, mtm))
        }
    }

    unsafe impl UITableViewDelegate for OrderController {
        #[unsafe(method(tableView:shouldHighlightRowAtIndexPath:))]
        fn highlights(&self, _table: &UITableView, path: &NSIndexPath) -> bool {
            guarded(false, || self.tap(path).is_some())
        }

        #[unsafe(method(tableView:didSelectRowAtIndexPath:))]
        fn select(&self, table: &UITableView, path: &NSIndexPath) {
            guarded((), || {
                table.deselectRowAtIndexPath_animated(path, true);
                self.selected(path);
            });
        }

        #[unsafe(method_id(tableView:trailingSwipeActionsConfigurationForRowAtIndexPath:))]
        fn swipes(&self, _table: &UITableView, path: &NSIndexPath) -> Option<Retained<UISwipeActionsConfiguration>> {
            guarded(None, || self.draft_swipes(path))
        }
    }
);

fn count(n: usize) -> NSInteger {
    NSInteger::try_from(n).unwrap_or(NSInteger::MAX)
}

fn index(n: NSInteger) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

impl OrderController {
    /// The screen of order session `session`, titled `title` until it has been read; `demo` asks the demo.
    pub(crate) fn new(mtm: MainThreadMarker, session: &str, title: &str, demo: bool) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            session: session.to_owned(),
            demo,
            order: RefCell::default(),
            description: RefCell::new(None),
            start: RefCell::new(None),
        });
        // SAFETY: `initWithStyle:` is UITableViewController's designated initializer and the ivars are set.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithStyle: UITableViewStyle::InsetGrouped] };
        this.setHidesBottomBarWhenPushed(true);
        this.setTitle(Some(&ns(title)));
        let control = UIRefreshControl::new(mtm);
        // SAFETY: the controller answers `refresh:` and outlives its own table's control.
        unsafe {
            control.addTarget_action_forControlEvents(Some(&this), sel!(refresh:), UIControlEvents::ValueChanged);
        }
        this.setRefreshControl(Some(&control));
        this.redraw();
        this.load();
        this
    }

    pub(crate) fn session(&self) -> &str {
        &self.ivars().session
    }

    /// Asks the Mac for the order and shows it when it arrives.
    fn load(&self) {
        let weak = Weak::from(self);
        let want = Want::Order {
            session: self.ivars().session.clone(),
        };
        remote::fetch_while(
            self.mtm(),
            want,
            self.ivars().demo,
            remote::watch(self),
            move |_, found| {
                let Some(this) = weak.load() else { return };
                if let Some(control) = this.refreshControl() {
                    control.endRefreshing();
                }
                this.ivars().order.borrow_mut().arrived(found);
                this.show_title();
                this.redraw();
            },
        );
    }

    fn show_title(&self) {
        let order = self.ivars().order.borrow();
        let Some(title) = order.title() else { return };
        self.setTitle(Some(&ns(title)));
        if let (Some(_), Some(table)) = (order.form(), self.tableView()) {
            table.setKeyboardDismissMode(UIScrollViewKeyboardDismissMode::Interactive);
        }
    }

    fn redraw(&self) {
        self.show_cover();
        self.show_busy();
        if let Some(table) = self.tableView() {
            table.reloadData();
        }
    }

    /// The loading or error state while there is no order to show.
    fn show_cover(&self) {
        let mtm = self.mtm();
        let cover = self.ivars().order.borrow().cover();
        let state = match cover {
            None => None,
            Some(Cover::Loading) => Some(UIContentUnavailableConfiguration::loadingConfiguration(mtm)),
            Some(Cover::Failed(why)) => {
                let empty = UIContentUnavailableConfiguration::emptyConfiguration(mtm);
                empty.setImage(UIImage::systemImageNamed(&ns("exclamationmark.triangle")).as_deref());
                empty.setText(Some(&ns(t("Auftrag nicht geladen"))));
                empty.setSecondaryText(Some(&ns(&why)));
                let button = objc2_ui_kit::UIButtonConfiguration::grayButtonConfiguration(mtm);
                button.setTitle(Some(&ns(t("Erneut versuchen"))));
                empty.setButton(&button);
                let retry = ui_helpers::action(self, |this: &Self| {
                    this.ivars().order.borrow_mut().retry();
                    this.redraw();
                    this.load();
                });
                empty.buttonProperties().setPrimaryAction(Some(&retry));
                Some(empty)
            }
        };
        self.setContentUnavailableConfiguration(state.as_deref().map(objc2::runtime::ProtocolObject::from_ref));
    }

    /// A spinner in the navigation bar while a command is on its way.
    fn show_busy(&self) {
        let item = if self.ivars().order.borrow().busy() {
            let spinner = UIActivityIndicatorView::initWithActivityIndicatorStyle(
                UIActivityIndicatorView::alloc(self.mtm()),
                UIActivityIndicatorViewStyle::Medium,
            );
            spinner.startAnimating();
            Some(UIBarButtonItem::initWithCustomView(
                UIBarButtonItem::alloc(self.mtm()),
                &spinner,
            ))
        } else {
            None
        };
        self.navigationItem().setRightBarButtonItem(item.as_deref());
    }

    fn part(&self, section: NSInteger) -> Option<Part> {
        self.ivars().order.borrow().part(index(section))
    }

    fn tap(&self, path: &NSIndexPath) -> Option<Tap> {
        (self.ivars().order.borrow()).tap(index(path.section()), index(path.row()))
    }

    fn cell(&self, table: &UITableView, path: &NSIndexPath, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
        let order = self.ivars().order.borrow();
        let (Some(view), Some(part)) = (order.view(), order.part(index(path.section()))) else {
            return UITableViewCell::new(mtm);
        };
        let row = index(path.row());
        let busy = order.busy();
        match part {
            Part::State => cells::state(table, view, mtm),
            Part::Description => cells::description(&self.ivars().description, &view.description, mtm),
            Part::Criteria => cells::criterion(table, view.criteria.get(row).map_or("", String::as_str), mtm),
            Part::Requests => match view.requests.get(row) {
                Some(request) => cells::request(self, request, order.typed(&request.id), busy),
                None => UITableViewCell::new(mtm),
            },
            Part::Checks => match view.checks.get(row) {
                Some(check) => cells::check(table, check, mtm),
                None => UITableViewCell::new(mtm),
            },
            Part::Files => match view.files.get(row) {
                Some(file) => cells::file(table, file, mtm),
                None => UITableViewCell::new(mtm),
            },
            Part::Primary => match order.primary() {
                Some((action, enabled)) => cells::primary(self, action, enabled),
                None => UITableViewCell::new(mtm),
            },
            Part::Actions => match others(view).get(row) {
                Some(action) => cells::action_row(table, *action, busy, mtm),
                None => UITableViewCell::new(mtm),
            },
            _ => self.draft_cell(table, &order, part, row),
        }
    }

    fn selected(&self, path: &NSIndexPath) {
        match self.tap(path) {
            Some(Tap::Diff(file)) => self.open_diff(&file),
            Some(Tap::Do(action)) => self.perform(action),
            Some(Tap::AddCriterion) => self.add_criterion(),
            Some(Tap::Discard(title)) => self.confirm_discard(&title),
            None => {}
        }
    }

    /// Does `action`, asking first for its text or, for aborting, for a confirmation.
    pub(crate) fn perform(&self, action: OrderAction) {
        let step = self.ivars().order.borrow().step(action);
        match step {
            Some(Step::Send(act)) => self.send(act),
            Some(Step::Write(text)) if action == OrderAction::Back => self.write(
                t("Zurück an den Builder"),
                t("Was soll der Builder ändern? Der Auftrag geht mit diesem Text zurück in den Bau."),
                &text,
                OrderAct::Back,
            ),
            Some(Step::Write(text)) => self.write(
                t("Kommentar"),
                t("Was soll an der Spezifikation anders werden? Der Kommentar geht an den Spezifizierer."),
                &text,
                OrderAct::Comment,
            ),
            Some(Step::Unseen) => ui_helpers::alert(
                self.as_super().as_super(),
                t("Noch nicht abnehmbar"),
                t("Öffne vor der Abnahme den Diff einer geänderten Datei."),
            ),
            Some(Step::Confirm(title)) => self.confirm_abort(&title),
            None => {}
        }
    }

    fn write(&self, title: &str, hint: &str, draft: &str, act: fn(String) -> OrderAct) {
        let weak = Weak::from(self);
        write_sheet::present_draft(
            self.as_super().as_super(),
            (title, hint, t("Senden")),
            draft,
            move |text| {
                if let Some(this) = weak.load() {
                    this.send(act(text));
                }
            },
        );
    }

    fn confirm_abort(&self, title: &str) {
        let mtm = self.mtm();
        let sheet = UIAlertController::alertControllerWithTitle_message_preferredStyle(
            Some(&ns(t("Auftrag abbrechen?"))),
            Some(&ns(&tf(
                "„{}“ endet. Was bisher gebaut wurde, wird nicht übernommen.",
                &[title],
            ))),
            UIAlertControllerStyle::ActionSheet,
            mtm,
        );
        let weak = Weak::from(self);
        let abort = RcBlock::new(move |_: NonNull<UIAlertAction>| {
            if let Some(this) = weak.load() {
                guarded((), || this.send(OrderAct::Abort));
            }
        });
        sheet.addAction(&UIAlertAction::actionWithTitle_style_handler(
            Some(&ns(t("Auftrag abbrechen"))),
            UIAlertActionStyle::Destructive,
            Some(&abort),
            mtm,
        ));
        sheet.addAction(&UIAlertAction::actionWithTitle_style_handler(
            Some(&ns(t("Weiterlaufen lassen"))),
            UIAlertActionStyle::Cancel,
            None,
            mtm,
        ));
        if let (Some(popover), Some(table)) = (sheet.popoverPresentationController(), self.tableView()) {
            popover.setSourceView(Some(&table));
        }
        self.presentViewController_animated_completion(&sheet, true, None);
    }

    /// Answers question `request` with what the user typed.
    pub(crate) fn answer(&self, request: &str, text: &str) {
        if let Some(act) = answer(request, text) {
            self.send(act);
        }
    }

    pub(crate) fn decide(&self, request: &str, allow: bool) {
        self.send(OrderAct::Decide {
            request: request.to_owned(),
            allow,
        });
    }

    /// Keeps what the user typed as the answer to `request`, so a redraw does not lose it.
    pub(crate) fn draft(&self, request: &str, text: String) {
        self.ivars().order.borrow_mut().type_answer(request, text);
    }

    /// Sends `act`, shows a refusal and reads the order again.
    fn send(&self, act: OrderAct) {
        self.send_then(act, |this, _| this.load());
    }

    /// Sends `act`, shows a refusal and hands whether the Mac carried it out to `then`.
    fn send_then(&self, act: OrderAct, then: impl FnOnce(&Self, bool) + 'static) {
        self.ivars().order.borrow_mut().sent();
        self.redraw();
        let weak = Weak::from(self);
        let action = Action::Order {
            session: self.ivars().session.clone(),
            act: act.clone(),
        };
        remote::act_while(
            self.mtm(),
            action,
            self.ivars().demo,
            remote::watch(self),
            move |_, done| {
                let Some(this) = weak.load() else { return };
                this.ivars().order.borrow_mut().settled(&act, done.is_ok());
                if let Err(why) = &done {
                    ui_helpers::alert(&this.presenter(), t("Nicht ausgeführt"), why.reason());
                }
                this.redraw();
                then(&this, done.is_ok());
            },
        );
    }

    /// The controller in front, which alerts are shown over.
    fn presenter(&self) -> Retained<UIViewController> {
        self.navigationController()
            .and_then(|n| n.topViewController())
            .unwrap_or_else(|| self.retain().into_super().into_super())
    }

    /// Shows the diff of changed file `file` of the order's branch; where the risk class asks for it, the Mac learns
    /// that the diff was opened once it is on view, which accepting needs.
    pub(crate) fn open_diff(&self, file: &str) {
        let Some(navigation) = self.navigationController() else {
            return;
        };
        let want = Want::OrderDiff {
            session: self.ivars().session.clone(),
            file: file.to_owned(),
        };
        let screen = crate::code::CodeController::new(self.mtm(), file, want, self.ivars().demo, Vec::new());
        let weak = Weak::from(self);
        screen.when_on_view(move || {
            if let Some(this) = weak.load() {
                this.diff_seen();
            }
        });
        navigation.pushViewController_animated(&screen, true);
    }

    fn diff_seen(&self) {
        if !self.ivars().order.borrow_mut().diff_seen() {
            return;
        }
        let weak = Weak::from(self);
        let action = Action::Order {
            session: self.ivars().session.clone(),
            act: OrderAct::DiffOpened,
        };
        remote::act_while(
            self.mtm(),
            action,
            self.ivars().demo,
            remote::watch(self),
            move |_, done| {
                let Some(this) = weak.load() else { return };
                if let Err(why) = done {
                    this.ivars().order.borrow_mut().diff_unheard();
                    ui_helpers::alert(&this.presenter(), t("Nicht ausgeführt"), why.reason());
                }
                this.redraw();
            },
        );
    }
}
