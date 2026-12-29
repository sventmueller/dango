//! The overview in the inspector: what waits, runs and comes next in one list, or what to do where there is none. It
//! shows the app's one overview, so two windows never differ, and keeps its selection and place while that changes. The
//! tab with the tasks of every project is the same list, which reads them itself.

mod cells;
mod row_view;
mod rows;
#[cfg(feature = "selftest")]
mod selftest_probe;
mod table;

use std::cell::{Cell, OnceCell, RefCell};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ide_central::model::{Page, SYMBOL, tasks};
use ide_central::wire::{Call, Tasks};
use ide_ui_common::panel::{EmptyButton, EmptyState, empty_state, out_of_view, watch_view};
use ide_ui_common::source::{TableRows, TableSource};
use ide_ui_common::util::{Observation, observe};
use ide_ui_common::util::{activate, guarded, set_double_action};
use ide_ui_common::workspace_host::WorkspaceId;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSControl, NSScrollView, NSTableView, NSTableViewStyle, NSView};
use objc2_foundation::{
    NSEdgeInsets, NSIndexSet, NSMutableIndexSet, NSObjectNSDelayedPerforming, NSObjectProtocol, NSSize, NSString,
};
use splat_i18n::t;

use crate::host::{Away, ask, host};
use row_view::{Ends, EntryRow};
use rows::{Entry, Row};
use table::EntryTable;

/// How often the times are worded anew while the overview is in view.
const AGAIN: Duration = Duration::from_secs(20);
/// How wide an explanation gets, which the narrowest inspector still holds.
const EXPLANATION: f64 = 196.0;
/// The room below the last entry.
const BELOW: f64 = 24.0;

/// What the list is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shows {
    /// What the app keeps of what waits, runs and comes next.
    Overview,
    /// The threads and orders of every project.
    Tasks,
}

pub struct Ivars {
    /// The window it is in.
    workspace: WorkspaceId,
    shows: Shows,
    /// The tasks as the server said them last.
    tasks: RefCell<Option<Tasks>>,
    ui: OnceCell<Ui>,
    rows: RefCell<Vec<Row>>,
    page: RefCell<Page>,
    /// Why nothing could be asked as the page was drawn.
    away: RefCell<Option<Away>>,
    /// Why the tasks could not be read, while there are none to show.
    problem: RefCell<Option<String>>,
    /// Whether the times are to be worded anew after a while.
    asks_again: Cell<bool>,
    changes: OnceCell<Observation>,
}

struct Ui {
    scroll: Retained<NSScrollView>,
    table: Retained<EntryTable>,
    /// What stands in the list's place while there is none.
    instead: RefCell<Option<Retained<NSView>>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `OverviewView` does not implement Drop; objc2 drops its ivars.
    /// The overview, the source of its own list.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECentralOverview"]
    #[ivars = Ivars]
    pub struct OverviewView;

    unsafe impl NSObjectProtocol for OverviewView {}

    impl OverviewView {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            false
        }

        #[unsafe(method(ideCentralPress:))]
        fn press(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let row = sender.and_then(|sender| sender.downcast_ref::<NSControl>()).map(|control| control.tag());
                self.open(row.unwrap_or(-1));
            });
        }

        #[unsafe(method(ideCentralOpen:))]
        fn open_selected(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(ui) = self.ivars().ui.get() {
                    self.open(ui.table.selectedRow());
                }
            });
        }

        #[unsafe(method(ideCentralServers:))]
        fn servers_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || host().show_servers());
        }

        #[unsafe(method(ideCentralChoose:))]
        fn choose(&self, _sender: Option<&AnyObject>) {
            guarded((), || host().show_settings());
        }

        #[unsafe(method(ideCentralAgain))]
        fn again(&self) {
            guarded((), || {
                self.ivars().asks_again.set(false);
                self.word_anew();
            });
        }
    }
);

impl OverviewView {
    /// The overview for the inspector of the window `workspace`.
    pub fn new(mtm: MainThreadMarker, workspace: WorkspaceId) -> Retained<OverviewView> {
        OverviewView::of(mtm, workspace, Shows::Overview)
    }

    /// The tasks of every project for a tab of the window `workspace`.
    pub(crate) fn tasks(mtm: MainThreadMarker, workspace: WorkspaceId) -> Retained<OverviewView> {
        OverviewView::of(mtm, workspace, Shows::Tasks)
    }

    fn of(mtm: MainThreadMarker, workspace: WorkspaceId, shows: Shows) -> Retained<OverviewView> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            workspace,
            shows,
            tasks: RefCell::default(),
            ui: OnceCell::new(),
            rows: RefCell::default(),
            page: RefCell::new(Page::Empty),
            away: RefCell::default(),
            problem: RefCell::default(),
            asks_again: Cell::default(),
            changes: OnceCell::new(),
        });
        // SAFETY: NSView's plain initializer, called once on the newly allocated view.
        let this: Retained<OverviewView> = unsafe { msg_send![super(this), init] };
        let _ = this.ivars().ui.set(this.build(mtm));
        let me = Weak::from(&*this);
        let follow = move || {
            if let Some(me) = me.load() {
                me.refresh();
            }
        };
        let name = NSString::from_str(crate::CHANGED);
        let _ = this.ivars().changes.set(observe(mtm, &name, None, {
            let follow = follow.clone();
            move |_| follow()
        }));
        watch_view(&this, follow, None);
        this.word_anew();
        this
    }

    fn name(&self) -> &'static str {
        match self.ivars().shows {
            Shows::Overview => t("Zentrale"),
            Shows::Tasks => t("Aufgaben"),
        }
    }

    fn build(&self, mtm: MainThreadMarker) -> Ui {
        let table = EntryTable::new(mtm);
        let scroll = ide_ui_common::panel::source_list_table(mtm, &table, "central", self.name());
        table.setStyle(NSTableViewStyle::FullWidth);
        table.setBackgroundColor(&objc2_app_kit::NSColor::clearColor());
        table.setIntercellSpacing(NSSize::ZERO);
        TableSource::attach(&table, self, list());
        ide_ui_common::ui_size::follow_row_heights(&table);
        set_double_action(&table, self, sel!(ideCentralOpen:));
        scroll.setAutomaticallyAdjustsContentInsets(false);
        scroll.setContentInsets(NSEdgeInsets {
            top: 0.0,
            left: 0.0,
            bottom: BELOW,
            right: 0.0,
        });
        self.addSubview(&scroll);
        ide_ui_common::util::auto_layout(&[&scroll]);
        // The inspector reaches up under the toolbar and the window's tab bar.
        let guide = self.safeAreaLayoutGuide();
        activate([
            scroll.topAnchor().constraintEqualToAnchor(&guide.topAnchor()),
            scroll.leadingAnchor().constraintEqualToAnchor(&self.leadingAnchor()),
            scroll.trailingAnchor().constraintEqualToAnchor(&self.trailingAnchor()),
            scroll.bottomAnchor().constraintEqualToAnchor(&self.bottomAnchor()),
        ]);
        Ui {
            scroll,
            table,
            instead: RefCell::default(),
        }
    }

    /// Shows what the app knows now; the tasks are read first, while the list is in view.
    fn refresh(&self) {
        if self.ivars().shows == Shows::Tasks && !out_of_view(self) && !host().is_away() {
            self.read_tasks();
        }
        self.word_anew();
    }

    fn read_tasks(&self) {
        let me = Weak::from(self);
        ask::<Tasks>(Call::Tasks {}, move |tasks| {
            let Some(me) = me.load() else { return };
            match tasks {
                Ok(tasks) => {
                    me.ivars().tasks.replace(Some(tasks));
                    if me.ivars().problem.take().is_some() {
                        me.show_anew(&Page::Empty);
                    }
                    me.word_anew();
                }
                Err(why) if me.ivars().tasks.borrow().is_none() => {
                    me.ivars().problem.replace(Some(why.0));
                    me.show_anew(&Page::Empty);
                }
                Err(why) => ide_core::diag::report("reading the tasks of every project", why),
            }
        });
    }

    /// Shows what was read last, with the times as they read now.
    fn word_anew(&self) {
        let page = match self.ivars().shows {
            Shows::Overview => host().page(),
            Shows::Tasks => {
                let tasks = self.ivars().tasks.borrow();
                let is_away = host().is_away();
                if tasks.is_none() && !is_away {
                    return;
                }
                tasks::page(tasks.as_ref().filter(|_| !is_away), |agent| host().agent_name(agent))
            }
        };
        self.take(page);
        if !out_of_view(self) {
            self.again_soon();
        }
    }

    fn again_soon(&self) {
        if self.ivars().asks_again.replace(true) {
            return;
        }
        let object: &NSObject = self;
        // SAFETY: A selector without arguments that this class answers; the run loop retains the view until the call.
        unsafe { object.performSelector_withObject_afterDelay(sel!(ideCentralAgain), None, AGAIN.as_secs_f64()) };
    }

    /// Shows `page`: only the rows that differ are made anew, and the selected entry and what is in view stay.
    fn take(&self, page: Page) {
        let Some(ui) = self.ivars().ui.get() else { return };
        let new = rows::rows(&page, now(), crate::written::written);
        let away = host().away();
        let is_same_away = self.ivars().away.replace(away.clone()) == away;
        let is_other = !is_same_away || *self.ivars().page.borrow() != page;
        if is_other || ui.instead.borrow().is_none() && new.is_empty() {
            self.show_instead(ui, &page);
        }
        let selected = self.selected_id();
        let old = self.ivars().rows.replace(new.clone());
        self.ivars().page.replace(page);
        match rows::changed(&old, &new) {
            Some(rows) if rows.is_empty() => {}
            Some(rows) => {
                let indexes = NSMutableIndexSet::new();
                for row in rows {
                    indexes.addIndex(row);
                }
                let table = &ui.table;
                table.reloadDataForRowIndexes_columnIndexes(&indexes, &NSIndexSet::indexSetWithIndex(0));
                table.noteHeightOfRowsWithIndexesChanged(&indexes);
            }
            None => {
                ui.table.reloadData();
                self.select(selected.as_deref());
            }
        }
    }

    fn show_anew(&self, page: &Page) {
        if let Some(ui) = self.ivars().ui.get() {
            self.show_instead(ui, page);
        }
    }

    /// Puts what `page` says without groups in the list's place, or the list back.
    fn show_instead(&self, ui: &Ui, page: &Page) {
        if let Some(old) = ui.instead.take() {
            old.removeFromSuperview();
        }
        let has_groups = matches!(page, Page::Groups(_));
        ui.scroll.setHidden(!has_groups);
        let (problem, away) = (self.ivars().problem.borrow(), self.ivars().away.borrow());
        let Some(state) = self.words(page, problem.as_deref(), away.as_ref()) else {
            return;
        };
        let view = empty_state(self.mtm(), state).into_super();
        self.addSubview(&view);
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        activate([
            view.centerXAnchor().constraintEqualToAnchor(&self.centerXAnchor()),
            (view.centerYAnchor()).constraintEqualToAnchor(&self.safeAreaLayoutGuide().centerYAnchor()),
        ]);
        ui.instead.replace(Some(view));
    }

    fn words<'a>(&'a self, page: &Page, problem: Option<&'a str>, away: Option<&'a Away>) -> Option<EmptyState<'a>> {
        let (symbol, title, detail, button) = match page {
            Page::Groups(_) => return None,
            Page::Unreachable => {
                let away = away?;
                let own = t("Sobald der Server wieder da ist, steht hier, was wartet und läuft.");
                (
                    away.symbol,
                    away.title.as_str(),
                    crate::away::text(away, own),
                    crate::away::button(away, self, sel!(ideCentralServers:)),
                )
            }
            Page::NoProjects => (
                "folder.badge.questionmark",
                t("Kein Projekt ausgewählt"),
                t("Wähle die Projekte, die die Zentrale sehen darf."),
                Some(EmptyButton::Push {
                    title: t("Projekte wählen …"),
                    target: self,
                    action: sel!(ideCentralChoose:),
                }),
            ),
            Page::Empty if let Some(why) = problem => (
                "exclamationmark.triangle",
                t("Die Aufgaben lassen sich nicht lesen"),
                why,
                None,
            ),
            Page::Empty if self.ivars().shows == Shows::Tasks => (
                "checklist",
                t("Keine Aufgaben"),
                t("Hier stehen die Threads und Aufträge aller Projekte, die die Zentrale sieht."),
                None,
            ),
            Page::Empty => (
                SYMBOL,
                t("Nichts wartet auf dich"),
                t("Rückfragen, laufende Arbeit und die nächsten Automationen aller Projekte stehen hier."),
                None,
            ),
        };
        Some(EmptyState {
            symbol,
            title,
            detail,
            width: EXPLANATION,
            semibold: false,
            button,
        })
    }

    fn selected_id(&self) -> Option<String> {
        let ui = self.ivars().ui.get()?;
        let row = usize::try_from(ui.table.selectedRow()).ok()?;
        self.entry(row, |entry| entry.line.id.clone())
    }

    fn select(&self, id: Option<&str>) {
        let Some(ui) = self.ivars().ui.get() else { return };
        let row = id.and_then(|id| rows::position(&self.ivars().rows.borrow(), id));
        match row {
            Some(row) => {
                (ui.table).selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row), false);
            }
            // SAFETY: The method takes the sender, here none.
            None => unsafe { ui.table.deselectAll(None) },
        }
    }

    fn entry<R>(&self, row: usize, read: impl FnOnce(&Entry) -> R) -> Option<R> {
        self.ivars().rows.borrow().get(row)?.entry().map(read)
    }

    /// Opens the entry at `row` in its own project; a heading and no row open nothing.
    fn open(&self, row: isize) {
        let line = usize::try_from(row)
            .ok()
            .and_then(|row| self.entry(row, |entry| entry.line.clone()));
        if let Some(line) = line {
            host().open(self.ivars().workspace, &line);
        }
    }

    fn cell(&self, row: usize) -> Option<Retained<NSView>> {
        let mtm = self.mtm();
        let press = (self as &AnyObject, sel!(ideCentralPress:));
        match self.ivars().rows.borrow().get(row)? {
            Row::Heading(title) => Some(cells::heading(mtm, title)),
            Row::Entry(entry) => Some(cells::entry(mtm, (row, entry), press)),
        }
    }

    fn height(&self, row: usize) -> f64 {
        let mtm = self.mtm();
        match self.ivars().rows.borrow().get(row) {
            Some(Row::Heading(title)) => cells::heading_height(mtm, title),
            Some(Row::Entry(entry)) => cells::entry_height(mtm, entry),
            None => 1.0,
        }
    }
}

/// The rows of the overview's list, whose headings the user does not select.
fn list() -> TableRows<OverviewView> {
    TableRows::new(
        |view: &OverviewView, _| view.ivars().rows.borrow().len(),
        |view, _, _, row| view.cell(row),
    )
    .heights(|view, _: &NSTableView, row| view.height(row))
    .selectable(|view, _, row| view.entry(row, |_| ()).is_some())
    .row_views(|view, _, row| {
        let ends = view.entry(row, |entry| Ends {
            first: entry.first,
            last: entry.last,
        });
        Some(EntryRow::make(view.mtm(), ends))
    })
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}
