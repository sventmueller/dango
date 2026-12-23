//! The sheet of a thread's background tasks: those that run, each with a stop button, then those that ended.

use std::cell::RefCell;
use std::ptr::NonNull;

use block2::RcBlock;
use ide_companion::{Action, Task};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::{NSArray, NSIndexPath, NSInteger, NSObjectProtocol, NSString};
use objc2_ui_kit::{
    NSIndexPathUIKitAdditions, NSObjectUIAccessibility, UIAction, UIBarButtonItem, UIBarButtonSystemItem, UIButton,
    UIButtonConfiguration, UIColor, UIImage, UIListContentConfiguration, UINavigationController, UIResponder,
    UIScrollViewDelegate, UISheetPresentationControllerDetent, UITableView, UITableViewCell, UITableViewController,
    UITableViewDataSource, UITableViewDelegate, UITableViewStyle, UIViewController,
};
use splat_i18n::t;

use super::ThreadController;
use super::bar::Bar;
use crate::appearance::{cell, guarded, ns, symbol};
use crate::link;
use crate::thread_model::tasks::{Change, TaskList, running};

pub(crate) struct Ivars {
    tasks: RefCell<TaskList>,
    stop: Box<dyn Fn(&str)>,
}

define_class!(
    // SAFETY: UITableViewController has no subclassing requirements and `TasksController` does not implement Drop.
    #[unsafe(super(UITableViewController, UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionTasks"]
    #[ivars = Ivars]
    pub(crate) struct TasksController;

    unsafe impl NSObjectProtocol for TasksController {}

    impl TasksController {
        #[unsafe(method(close:))]
        fn close(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.dismissViewControllerAnimated_completion(true, None));
        }
    }

    unsafe impl UIScrollViewDelegate for TasksController {}

    unsafe impl UITableViewDataSource for TasksController {
        #[unsafe(method(numberOfSectionsInTableView:))]
        fn section_count(&self, _table: &UITableView) -> NSInteger {
            guarded(0, || NSInteger::try_from(self.ivars().tasks.borrow().sections()).unwrap_or(0))
        }

        #[unsafe(method(tableView:numberOfRowsInSection:))]
        fn row_count(&self, _table: &UITableView, section: NSInteger) -> NSInteger {
            guarded(0, || {
                let rows = usize::try_from(section).map_or(0, |section| self.ivars().tasks.borrow().rows(section));
                NSInteger::try_from(rows).unwrap_or(0)
            })
        }

        #[unsafe(method_id(tableView:titleForHeaderInSection:))]
        fn header(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || {
                let header = self.ivars().tasks.borrow().header(usize::try_from(section).ok()?);
                header.as_deref().map(ns)
            })
        }

        #[unsafe(method_id(tableView:cellForRowAtIndexPath:))]
        fn cell_at(&self, table: &UITableView, path: &NSIndexPath) -> Retained<UITableViewCell> {
            let mtm = self.mtm();
            guarded(UITableViewCell::new(mtm), || self.row(table, path, mtm))
        }
    }

    unsafe impl UITableViewDelegate for TasksController {}
);

/// Shows `tasks` in a sheet over `from`; `stop` sends the stop for a task's id. Gives the sheet's list for updates.
fn present(from: &UIViewController, tasks: Vec<Task>, stop: impl Fn(&str) + 'static) -> Retained<TasksController> {
    let mtm = from.mtm();
    let this = TasksController::alloc(mtm).set_ivars(Ivars {
        tasks: RefCell::new(TaskList::new(tasks)),
        stop: Box::new(stop),
    });
    // SAFETY: `initWithStyle:` is UITableViewController's designated initializer and the ivars are set.
    let this: Retained<TasksController> =
        unsafe { msg_send![super(this), initWithStyle: UITableViewStyle::InsetGrouped] };
    this.setTitle(Some(&ns(t("Hintergrundaufgaben"))));
    // SAFETY: the controller answers `close:` and owns the item through its navigation item.
    let close = unsafe {
        UIBarButtonItem::initWithBarButtonSystemItem_target_action(
            UIBarButtonItem::alloc(mtm),
            UIBarButtonSystemItem::Close,
            Some(&this),
            Some(sel!(close:)),
        )
    };
    this.navigationItem().setLeftBarButtonItem(Some(&close));
    let navigation = UINavigationController::initWithRootViewController(UINavigationController::alloc(mtm), &this);
    if let Some(sheet) = navigation.sheetPresentationController() {
        sheet.setDetents(&NSArray::from_retained_slice(&[
            UISheetPresentationControllerDetent::mediumDetent(mtm),
            UISheetPresentationControllerDetent::largeDetent(mtm),
        ]));
        sheet.setPrefersGrabberVisible(true);
    }
    from.presentViewController_animated_completion(&navigation, true, None);
    this
}

impl TasksController {
    /// Shows `tasks` as the thread has them now.
    fn update(&self, tasks: Vec<Task>) {
        let change = self.ivars().tasks.borrow_mut().update(tasks);
        let Some(table) = self.tableView() else { return };
        match change {
            Change::Nothing => {}
            Change::Durations => {
                if let Some(visible) = table.indexPathsForVisibleRows() {
                    table.reconfigureRowsAtIndexPaths(&visible);
                }
            }
            Change::All => table.reloadData(),
        }
    }

    /// The stop for task `id` did not get through, so its button comes back.
    fn not_stopped(&self, id: &str) {
        self.ivars().tasks.borrow_mut().not_stopped(id);
        if let Some(table) = self.tableView() {
            table.reloadData();
        }
    }

    fn row(&self, table: &UITableView, path: &NSIndexPath, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
        let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a positive time in ms"
        )]
        let now = link::now() as u64;
        let at = usize::try_from(path.section())
            .ok()
            .zip(usize::try_from(path.row()).ok());
        let task = at.and_then(|(section, row)| self.ivars().tasks.borrow().row(section, row, now));
        let Some(task) = task else {
            return cell(table, &content, false, mtm);
        };
        content.setText(Some(&ns(&task.label)));
        content.textProperties().setNumberOfLines(2);
        content.setSecondaryText(Some(&ns(&task.state)));
        content
            .secondaryTextProperties()
            .setColor(&UIColor::secondaryLabelColor());
        let tint = if task.ended {
            UIColor::tertiaryLabelColor()
        } else {
            UIColor::secondaryLabelColor()
        };
        symbol(&content, task.symbol, &tint);
        let row = cell(table, &content, false, mtm);
        let button = task.stops.then(|| self.stop_button(&task.id, mtm));
        row.setAccessoryView(button.as_deref().map(|b| &***b));
        row
    }

    fn stop_button(&self, id: &str, mtm: MainThreadMarker) -> Retained<UIButton> {
        let weak = Weak::from(self);
        let id = id.to_owned();
        let block = RcBlock::new(move |_: NonNull<UIAction>| {
            if let Some(this) = weak.load() {
                guarded((), || {
                    this.ivars().tasks.borrow_mut().stop(&id);
                    if let Some(table) = this.tableView() {
                        table.reloadData();
                    }
                    (this.ivars().stop)(&id);
                });
            }
        });
        // SAFETY: the action copies the block, which holds the controller weakly.
        let action = unsafe { UIAction::actionWithHandler(RcBlock::as_ptr(&block), mtm) };
        let config = UIButtonConfiguration::grayButtonConfiguration(mtm);
        config.setImage(UIImage::systemImageNamed(&ns("stop.fill")).as_deref());
        config.setBaseForegroundColor(Some(&UIColor::labelColor()));
        config.setCornerStyle(objc2_ui_kit::UIButtonConfigurationCornerStyle::Capsule);
        let button = UIButton::buttonWithConfiguration_primaryAction(&config, Some(&action));
        button.setAccessibilityLabel(Some(&ns(t("Stopp"))), mtm);
        button.sizeToFit();
        button
    }
}

/// The sheet of a thread's background tasks while it is open.
#[derive(Default)]
pub(super) struct TaskSheet(RefCell<Option<Weak<TasksController>>>);

impl TaskSheet {
    fn open_now(&self) -> Option<Retained<TasksController>> {
        self.0.borrow().as_ref().and_then(Weak::load)
    }

    /// Shows in `bar` how many of `tasks` run and brings an open sheet up to date.
    pub(super) fn show(&self, bar: &Bar, tasks: Vec<Task>) {
        bar.set_tasks(running(&tasks).as_deref());
        if let Some(sheet) = self.open_now() {
            sheet.update(tasks);
        }
    }

    /// Opens the sheet of `tasks` over `thread`.
    pub(super) fn open(&self, thread: &ThreadController, tasks: Vec<Task>) {
        let weak = Weak::from(thread);
        let sheet = present(thread, tasks, move |id| {
            if let Some(thread) = weak.load() {
                Self::stop(&thread, id);
            }
        });
        *self.0.borrow_mut() = Some(Weak::from(&*sheet));
    }

    fn stop(thread: &ThreadController, id: &str) {
        let action = Action::StopTask {
            session: thread.session(),
            task: id.to_owned(),
        };
        let id = id.to_owned();
        thread.send(action, move |thread, result| match result {
            Ok(()) => thread.poll(),
            Err(why) => {
                if let Some(sheet) = thread.ivars().sheet.open_now() {
                    sheet.not_stopped(&id);
                }
                thread.alert(&why);
            }
        });
    }
}
