//! The sheet of a thread's background tasks: those that run, each with a stop button, then those that ended.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ptr::NonNull;

use block2::RcBlock;
use ide_companion::{Task, TaskKind, TaskState};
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
use splat_i18n::{t, tf};

use crate::link;
use crate::look::{cell, guarded, ns, symbol};

pub(crate) struct Ivars {
    tasks: RefCell<Vec<Task>>,
    /// The tasks a stop was sent for that still run.
    stopping: RefCell<HashSet<String>>,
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
            guarded(0, || NSInteger::try_from(self.sections().len()).unwrap_or(0))
        }

        #[unsafe(method(tableView:numberOfRowsInSection:))]
        fn row_count(&self, _table: &UITableView, section: NSInteger) -> NSInteger {
            guarded(0, || {
                let rows = self.section(section).map_or(0, |(_, tasks)| tasks.len());
                NSInteger::try_from(rows).unwrap_or(0)
            })
        }

        #[unsafe(method_id(tableView:titleForHeaderInSection:))]
        fn header(&self, _table: &UITableView, section: NSInteger) -> Option<Retained<NSString>> {
            guarded(None, || {
                self.section(section)
                    .map(|(title, tasks)| ns(&format!("{title} {}", tasks.len())))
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
pub(super) fn present(
    from: &UIViewController,
    tasks: Vec<Task>,
    stop: impl Fn(&str) + 'static,
) -> Retained<TasksController> {
    let mtm = from.mtm();
    let this = TasksController::alloc(mtm).set_ivars(Ivars {
        tasks: RefCell::new(tasks),
        stopping: RefCell::new(HashSet::new()),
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
    pub(super) fn update(&self, tasks: Vec<Task>) {
        let stopping_before = self.ivars().stopping.borrow().len();
        self.ivars()
            .stopping
            .borrow_mut()
            .retain(|id| tasks.iter().any(|task| task.id == *id && !task.state.ended()));
        let same = *self.ivars().tasks.borrow() == tasks && self.ivars().stopping.borrow().len() == stopping_before;
        let Some(table) = self.tableView() else {
            *self.ivars().tasks.borrow_mut() = tasks;
            return;
        };
        if !same {
            *self.ivars().tasks.borrow_mut() = tasks;
            table.reloadData();
        } else if tasks.iter().any(|task| !task.state.ended())
            && let Some(visible) = table.indexPathsForVisibleRows()
        {
            // Only the running tasks' durations moved on.
            table.reconfigureRowsAtIndexPaths(&visible);
        }
    }

    /// The stop for task `id` did not reach iCloud, so its button comes back.
    pub(super) fn not_stopped(&self, id: &str) {
        self.ivars().stopping.borrow_mut().remove(id);
        if let Some(table) = self.tableView() {
            table.reloadData();
        }
    }

    fn sections(&self) -> Vec<(&'static str, Vec<Task>)> {
        let (ended, running): (Vec<Task>, Vec<Task>) = self
            .ivars()
            .tasks
            .borrow()
            .iter()
            .cloned()
            .partition(|task| task.state.ended());
        [(t("Laufend"), running), (t("Abgeschlossen"), ended)]
            .into_iter()
            .filter(|(_, tasks)| !tasks.is_empty())
            .collect()
    }

    fn section(&self, section: NSInteger) -> Option<(&'static str, Vec<Task>)> {
        self.sections().into_iter().nth(usize::try_from(section).ok()?)
    }

    fn row(&self, table: &UITableView, path: &NSIndexPath, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
        let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
        let task = self
            .section(path.section())
            .and_then(|(_, tasks)| tasks.into_iter().nth(usize::try_from(path.row()).ok()?));
        let Some(task) = task else {
            return cell(table, &content, false, mtm);
        };
        let stopping = self.ivars().stopping.borrow().contains(&task.id);
        content.setText(Some(&ns(&task.label)));
        content.textProperties().setNumberOfLines(2);
        let mut parts = vec![crate::look::lowercase_first(if stopping {
            t("Wird gestoppt …")
        } else {
            state_text(task.state)
        })];
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a positive time in ms"
        )]
        let now = link::now() as u64;
        let until = task.ended.or_else(|| (!task.state.ended()).then_some(now));
        if let Some((started, until)) = task.started.zip(until) {
            parts.push(elapsed(until.saturating_sub(started) / 1000));
        }
        content.setSecondaryText(Some(&ns(&parts.join(" · "))));
        content
            .secondaryTextProperties()
            .setColor(&UIColor::secondaryLabelColor());
        let tint = if task.state.ended() {
            UIColor::tertiaryLabelColor()
        } else {
            UIColor::secondaryLabelColor()
        };
        symbol(&content, kind_symbol(task.kind), &tint);
        let row = cell(table, &content, false, mtm);
        let button = (!task.state.ended() && !stopping).then(|| self.stop_button(&task.id, mtm));
        row.setAccessoryView(button.as_deref().map(|b| &***b));
        row
    }

    fn stop_button(&self, id: &str, mtm: MainThreadMarker) -> Retained<UIButton> {
        let weak = Weak::from(self);
        let id = id.to_owned();
        let block = RcBlock::new(move |_: NonNull<UIAction>| {
            if let Some(this) = weak.load() {
                guarded((), || {
                    this.ivars().stopping.borrow_mut().insert(id.clone());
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

fn state_text(state: TaskState) -> &'static str {
    match state {
        TaskState::Pending => t("Wartet"),
        TaskState::Running => t("Läuft"),
        TaskState::Paused => t("Pausiert"),
        TaskState::Completed => t("Fertig"),
        TaskState::Failed => t("Fehlgeschlagen"),
        TaskState::Stopped => t("Gestoppt"),
    }
}

fn kind_symbol(kind: TaskKind) -> &'static str {
    match kind {
        TaskKind::Shell => "apple.terminal",
        TaskKind::Monitor => "eye",
        TaskKind::Subagent => "person.2",
        TaskKind::Workflow => "flowchart",
        TaskKind::Other => "gearshape.2",
    }
}

/// `seconds` as the Mac's activity view shows a duration, such as `1 min 21 s`.
fn elapsed(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3600 => format!("{} min {} s", seconds / 60, seconds % 60),
        _ => format!("{} h {} min", seconds / 3600, seconds % 3600 / 60),
    }
}

impl super::ThreadController {
    /// Shows how many background tasks run above the bar and brings an open sheet up to date.
    pub(super) fn show_tasks(&self) {
        let tasks = self.tasks();
        if let Some(bar) = self.ivars().bar.get() {
            bar.set_tasks(running(&tasks).as_deref());
        }
        if let Some(sheet) = self.ivars().sheet.borrow().as_ref().and_then(Weak::load) {
            sheet.update(tasks);
        }
    }

    pub(super) fn open_tasks(&self) {
        let weak = Weak::from(self);
        let sheet = present(self, self.tasks(), move |id| {
            if let Some(this) = weak.load() {
                this.stop_task(id);
            }
        });
        *self.ivars().sheet.borrow_mut() = Some(Weak::from(&*sheet));
    }

    fn tasks(&self) -> Vec<Task> {
        self.ivars()
            .feed
            .borrow()
            .view()
            .map(|view| view.tasks.clone())
            .unwrap_or_default()
    }

    fn stop_task(&self, id: &str) {
        let action = ide_companion::Action::StopTask {
            session: self.ivars().session.clone(),
            task: id.to_owned(),
        };
        let id = id.to_owned();
        self.send(action, Vec::new(), move |this, result| match result {
            Ok(()) => this.poll(),
            Err(why) => {
                if let Some(sheet) = this.ivars().sheet.borrow().as_ref().and_then(Weak::load) {
                    sheet.not_stopped(&id);
                }
                this.alert(&why);
            }
        });
    }
}

/// What the thread's bar says about `tasks`: how many run, none when none does.
fn running(tasks: &[Task]) -> Option<String> {
    match tasks.iter().filter(|task| !task.state.ended()).count() {
        0 => None,
        1 => Some(t("Eine laufende Aufgabe").to_owned()),
        n => Some(tf("{} laufende Aufgaben", &[n.to_string().as_str()])),
    }
}
