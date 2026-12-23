//! The order screen (E254): an order of the Software Factory as its Mac reads it on demand, with its state,
//! description, criteria, open requests, checks and changed files, and what the user can do with it now. A draft
//! shows a form to edit and start it instead.

mod cells;
mod draft;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ptr::NonNull;

use block2::RcBlock;
use ide_companion::{Action, Detail, DraftEdit, OrderAct, OrderAction, OrderView, Want};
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
use crate::order_model::{Part, adopt, can_accept, others, parts, primary};
use crate::{remote, ui_helpers, write_sheet};

pub(crate) struct Ivars {
    session: String,
    demo: bool,
    view: RefCell<Option<OrderView>>,
    /// Why the order could not be read, while there is no view.
    error: RefCell<Option<String>>,
    parts: RefCell<Vec<Part>>,
    /// A command is on its way to the Mac.
    busy: Cell<bool>,
    /// The user opened a file's diff on this screen.
    diff_opened: Cell<bool>,
    /// What the user typed as answers, by request.
    drafts: RefCell<HashMap<String, String>>,
    /// The description's text and its set view, so scrolling it back in does not set the markdown again.
    description: RefCell<Option<(String, Retained<UIView>)>>,
    /// A draft as the user edits it, which differs from the Mac's until it is saved.
    form: RefCell<Option<DraftEdit>>,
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
            guarded(0, || count(self.ivars().parts.borrow().len()))
        }

        #[unsafe(method(tableView:numberOfRowsInSection:))]
        fn row_count(&self, _table: &UITableView, section: NSInteger) -> NSInteger {
            guarded(0, || count(self.part(section).map_or(0, |p| self.rows_of(p))))
        }

        #[unsafe(method_id(tableView:titleForHeaderInSection:))]
        fn header(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || self.part(section).and_then(header).map(ns))
        }

        #[unsafe(method_id(tableView:titleForFooterInSection:))]
        fn footer(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || self.part(section).and_then(|p| self.footer_of(p)).map(|f| ns(&f)))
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
            guarded(false, || match self.part(path.section()) {
                Some(Part::Files) => true,
                Some(Part::Actions) => !self.ivars().busy.get(),
                Some(part) => self.draft_highlights(part, path),
                None => false,
            })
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

fn header(part: Part) -> Option<&'static str> {
    Some(match part {
        Part::State | Part::Primary | Part::Actions | Part::DraftStart | Part::DraftDiscard => return None,
        Part::Requests => t("Rückfragen"),
        Part::Description | Part::DraftDescription => t("Beschreibung"),
        Part::Criteria | Part::DraftCriteria => t("Kriterien"),
        Part::Checks => t("Prüfungen"),
        Part::Files => t("Geänderte Dateien"),
        Part::DraftTitle => t("Titel"),
        Part::DraftCourse => t("Ablauf"),
        Part::DraftFiles => t("Anhänge"),
    })
}

/// What the row of `action` says.
pub(crate) fn action_title(action: OrderAction) -> &'static str {
    match action {
        OrderAction::Approve => t("Spezifikation freigeben"),
        OrderAction::Comment => t("Kommentieren …"),
        OrderAction::Back => t("Zurück an den Builder …"),
        OrderAction::Accept => t("Abnehmen"),
        OrderAction::Continue => t("Fortsetzen"),
        OrderAction::Resume => t("Wieder aufnehmen"),
        OrderAction::Abort => t("Auftrag abbrechen …"),
    }
}

impl OrderController {
    /// The screen of order session `session`, titled `title` until it has been read; `demo` asks the demo.
    pub(crate) fn new(mtm: MainThreadMarker, session: &str, title: &str, demo: bool) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            session: session.to_owned(),
            demo,
            view: RefCell::new(None),
            error: RefCell::new(None),
            parts: RefCell::new(Vec::new()),
            busy: Cell::new(false),
            diff_opened: Cell::new(false),
            drafts: RefCell::new(HashMap::new()),
            description: RefCell::new(None),
            form: RefCell::new(None),
            start: RefCell::new(None),
        });
        // SAFETY: `initWithStyle:` is UITableViewController's designated initializer and the ivars are set.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithStyle: UITableViewStyle::InsetGrouped] };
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
                match found {
                    Ok(Detail::Order(view)) => this.show_order(view),
                    Ok(_) => *this.ivars().error.borrow_mut() = Some(t("Die Antwort des Macs passt nicht.").to_owned()),
                    Err(why) => *this.ivars().error.borrow_mut() = Some(why),
                }
                this.redraw();
            },
        );
    }

    /// Takes `view` as the order to show, keeping a draft's unsaved edits.
    fn show_order(&self, view: OrderView) {
        let before = self.ivars().view.borrow_mut().take();
        let form = self.ivars().form.take();
        *self.ivars().form.borrow_mut() = adopt(form, before.as_ref(), &view);
        if view.draft.is_some() {
            self.setTitle(Some(&ns(t("Entwurf"))));
            if let Some(table) = self.tableView() {
                table.setKeyboardDismissMode(UIScrollViewKeyboardDismissMode::Interactive);
            }
        } else {
            self.setTitle(Some(&ns(&view.title)));
        }
        *self.ivars().view.borrow_mut() = Some(view);
        *self.ivars().error.borrow_mut() = None;
    }

    fn redraw(&self) {
        let view = self.ivars().view.borrow().clone();
        *self.ivars().parts.borrow_mut() = view.as_ref().map(parts).unwrap_or_default();
        self.show_state(view.is_some());
        self.show_busy();
        if let Some(table) = self.tableView() {
            table.reloadData();
        }
    }

    /// The loading or error state while there is no order to show.
    fn show_state(&self, shown: bool) {
        let mtm = self.mtm();
        let error = self.ivars().error.borrow().clone();
        let state = match (shown, error) {
            (true, _) => None,
            (false, None) => Some(UIContentUnavailableConfiguration::loadingConfiguration(mtm)),
            (false, Some(why)) => {
                let empty = UIContentUnavailableConfiguration::emptyConfiguration(mtm);
                empty.setImage(UIImage::systemImageNamed(&ns("exclamationmark.triangle")).as_deref());
                empty.setText(Some(&ns(t("Auftrag nicht geladen"))));
                empty.setSecondaryText(Some(&ns(&why)));
                let button = objc2_ui_kit::UIButtonConfiguration::grayButtonConfiguration(mtm);
                button.setTitle(Some(&ns(t("Erneut versuchen"))));
                empty.setButton(&button);
                let retry = ui_helpers::action(self, |this: &Self| {
                    *this.ivars().error.borrow_mut() = None;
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
        let item = if self.ivars().busy.get() {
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
        self.ivars().parts.borrow().get(usize::try_from(section).ok()?).copied()
    }

    fn rows_of(&self, part: Part) -> usize {
        let view = self.ivars().view.borrow();
        let Some(view) = view.as_ref() else { return 0 };
        match part {
            Part::State | Part::Description | Part::Primary => 1,
            Part::Criteria => view.criteria.len(),
            Part::Requests => view.requests.len(),
            Part::Checks => view.checks.len(),
            Part::Files => view.files.len(),
            Part::Actions => others(view).len(),
            _ => self.draft_rows(part, view),
        }
    }

    fn footer_of(&self, part: Part) -> Option<String> {
        let view = self.ivars().view.borrow();
        let view = view.as_ref()?;
        match part {
            Part::Primary if primary(view) == Some(OrderAction::Accept) && view.fingerprint.is_none() => {
                Some(t("Das Ergebnis hat noch keinen Fingerabdruck; lade neu.").to_owned())
            }
            Part::Primary
                if primary(view) == Some(OrderAction::Accept) && !can_accept(view, self.ivars().diff_opened.get()) =>
            {
                Some(t("Öffne vor der Abnahme den Diff einer geänderten Datei.").to_owned())
            }
            Part::Files => Some(t("Tippe auf eine Datei, um ihren Diff zu sehen.").to_owned()),
            _ => draft::footer(part, view),
        }
    }

    fn cell(&self, table: &UITableView, path: &NSIndexPath, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
        let view = self.ivars().view.borrow();
        let (Some(view), Some(part)) = (view.as_ref(), self.part(path.section())) else {
            return UITableViewCell::new(mtm);
        };
        let row = usize::try_from(path.row()).unwrap_or(0);
        let busy = self.ivars().busy.get();
        match part {
            Part::State => cells::state(table, view, mtm),
            Part::Description => cells::description(&self.ivars().description, &view.description, mtm),
            Part::Criteria => cells::criterion(table, view.criteria.get(row).map_or("", String::as_str), mtm),
            Part::Requests => match view.requests.get(row) {
                Some(request) => {
                    let draft = self
                        .ivars()
                        .drafts
                        .borrow()
                        .get(&request.id)
                        .cloned()
                        .unwrap_or_default();
                    cells::request(self, request, &draft, busy)
                }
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
            Part::Primary => match primary(view) {
                Some(action) => {
                    let enabled =
                        !busy && (action != OrderAction::Accept || can_accept(view, self.ivars().diff_opened.get()));
                    cells::primary(self, action, enabled)
                }
                None => UITableViewCell::new(mtm),
            },
            Part::Actions => match others(view).get(row) {
                Some(action) => cells::action_row(table, *action, busy, mtm),
                None => UITableViewCell::new(mtm),
            },
            _ => self.draft_cell(table, view, part, row),
        }
    }

    fn selected(&self, path: &NSIndexPath) {
        let view = self.ivars().view.borrow().clone();
        let Some(view) = view else { return };
        let row = usize::try_from(path.row()).unwrap_or(0);
        match self.part(path.section()) {
            Some(Part::Files) => {
                if let Some(file) = view.files.get(row) {
                    self.open_diff(&file.path);
                }
            }
            Some(Part::Actions) if !self.ivars().busy.get() => {
                if let Some(action) = others(&view).get(row) {
                    self.perform(*action);
                }
            }
            Some(part) if !self.ivars().busy.get() => self.draft_selected(part, row, &view),
            _ => {}
        }
    }

    /// Does `action`, asking first for its text or, for aborting, for a confirmation.
    pub(crate) fn perform(&self, action: OrderAction) {
        let view = self.ivars().view.borrow().clone();
        let Some(view) = view else { return };
        let me: &UIViewController = self.as_super().as_super();
        match action {
            OrderAction::Approve => self.send(OrderAct::Approve),
            OrderAction::Continue => self.send(OrderAct::Continue),
            OrderAction::Resume => self.send(OrderAct::Resume),
            OrderAction::Comment => self.write(
                t("Kommentar"),
                t("Was soll an der Spezifikation anders werden? Der Kommentar geht an den Spezifizierer."),
                OrderAct::Comment,
            ),
            OrderAction::Back => self.write(
                t("Zurück an den Builder"),
                t("Was soll der Builder ändern? Der Auftrag geht mit diesem Text zurück in den Bau."),
                OrderAct::Back,
            ),
            OrderAction::Accept => match &view.fingerprint {
                Some(fingerprint) if can_accept(&view, self.ivars().diff_opened.get()) => {
                    self.send(OrderAct::Accept {
                        fingerprint: fingerprint.clone(),
                    });
                }
                _ => ui_helpers::alert(
                    me,
                    t("Noch nicht abnehmbar"),
                    t("Öffne vor der Abnahme den Diff einer geänderten Datei."),
                ),
            },
            OrderAction::Abort => self.confirm_abort(&view.title),
        }
    }

    fn write(&self, title: &str, hint: &str, act: fn(String) -> OrderAct) {
        let weak = Weak::from(self);
        write_sheet::present(self.as_super().as_super(), title, hint, t("Senden"), move |text| {
            if let Some(this) = weak.load() {
                this.send(act(text));
            }
        });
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
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        self.ivars().drafts.borrow_mut().remove(request);
        self.send(OrderAct::Answer {
            request: request.to_owned(),
            text: text.to_owned(),
        });
    }

    /// Allows or refuses request `request`.
    pub(crate) fn decide(&self, request: &str, allow: bool) {
        self.send(OrderAct::Decide {
            request: request.to_owned(),
            allow,
        });
    }

    /// Keeps what the user typed as the answer to `request`, so a redraw does not lose it.
    pub(crate) fn draft(&self, request: &str, text: String) {
        self.ivars().drafts.borrow_mut().insert(request.to_owned(), text);
    }

    /// Sends `act`, shows a refusal and reads the order again.
    fn send(&self, act: OrderAct) {
        self.send_then(act, |this, _| this.load());
    }

    /// Sends `act`, shows a refusal and hands whether the Mac carried it out to `then`.
    fn send_then(&self, act: OrderAct, then: impl FnOnce(&Self, bool) + 'static) {
        self.ivars().busy.set(true);
        self.redraw();
        let weak = Weak::from(self);
        let action = Action::Order {
            session: self.ivars().session.clone(),
            act,
        };
        remote::act_while(
            self.mtm(),
            action,
            self.ivars().demo,
            remote::watch(self),
            move |_, done| {
                let Some(this) = weak.load() else { return };
                this.ivars().busy.set(false);
                let done = match done {
                    Ok(()) => true,
                    Err(why) => {
                        ui_helpers::alert(&this.presenter(), t("Nicht ausgeführt"), &why);
                        false
                    }
                };
                this.redraw();
                then(&this, done);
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
        let needs = self.ivars().view.borrow().as_ref().is_some_and(|v| v.needs_diff);
        if self.ivars().diff_opened.replace(true) || !needs {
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
                    this.ivars().diff_opened.set(false);
                    ui_helpers::alert(&this.presenter(), t("Nicht ausgeführt"), &why);
                }
                this.redraw();
            },
        );
    }
}
