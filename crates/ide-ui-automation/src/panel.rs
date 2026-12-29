//! The Automation panel of a window (E593): the inbox, the project's automations with a switch each, and the recurring
//! orders of its workflow file, read again every few seconds while the panel is in view.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use ide_automations::Need;
use ide_automations::wire::{AutomationList, Call, ListedAutomation, ProjectOrders, WaitingIssue};
use ide_core::explain::Explained;
use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::panel::{EmptyButton, EmptyState, HeldReload, header_button, header_of, note_line, padded};
use ide_ui_common::source::{TableRows, TableSource};
use ide_ui_common::util::{context_menu, guarded, item, ns, separator, set_action, set_label, set_target, symbol};
use ide_ui_common::workbench::{Panel, Panels};
use ide_ui_common::workspace_host::Workspace;
use ide_ui_common::{build, style, ui_size};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSMenu, NSMenuDelegate, NSStackView, NSStackViewGravity, NSTableView, NSTextField, NSView,
};
use objc2_foundation::{NSObjectNSDelayedPerforming, NSObjectProtocol, NSSize};
use splat_i18n::{t, tf};

use crate::host::{Answer, Place, host, new_id};
use crate::lines::{self, Line, Subject};
use crate::model::Words;
use crate::tab::OpenTabs;
use crate::template_sheet::TemplateSheet;
use crate::when;

mod adding;
mod consent;
mod row;

/// How often the list is read while the panel is in view, and while it is not, for the count of its symbol.
const IN_VIEW: Duration = Duration::from_secs(5);
const AWAY: Duration = Duration::from_secs(60);

/// How many reads of the list pass between two of the project's orders and issues.
const PROJECT_EVERY: u32 = 12;

pub(crate) struct Ivars {
    tabs: Rc<OpenTabs>,
    window: Workspace,
    template: RefCell<Option<Retained<TemplateSheet>>>,
    listed: RefCell<Option<AutomationList>>,
    project: RefCell<ProjectOrders>,
    problem: RefCell<Option<String>>,
    rows: RefCell<Vec<Line>>,
    reads: Cell<u32>,
    held: HeldReload,
    views: OnceCell<Views>,
}

struct Views {
    page: Retained<NSStackView>,
    header: Retained<NSStackView>,
    pause: Retained<NSButton>,
    note: Retained<NSTextField>,
    note_row: Retained<NSStackView>,
    empty: Retained<NSStackView>,
    table: Retained<NSTableView>,
    scroll: Retained<NSView>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `AutomationPanel` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAutomationPanel"]
    #[ivars = Ivars]
    pub(crate) struct AutomationPanel;

    unsafe impl NSObjectProtocol for AutomationPanel {}

    unsafe impl NSMenuDelegate for AutomationPanel {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            guarded((), || self.fill_menu(menu));
        }
    }

    impl AutomationPanel {
        #[unsafe(method(ideAutomationAdd:))]
        fn add_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.add());
        }

        #[unsafe(method(ideAutomationTemplate:))]
        fn template_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.add_from_template());
        }

        #[unsafe(method(ideAutomationAddMenu:))]
        fn add_menu_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(button) = sender.and_then(|sender| sender.downcast_ref::<NSButton>()) {
                    self.offer_ways(button);
                }
            });
        }

        #[unsafe(method(ideAutomationPause:))]
        fn pause_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let paused = self.ivars().listed.borrow().as_ref().is_some_and(|listed| listed.paused);
                self.change(Call::Pause { on: !paused });
            });
        }

        #[unsafe(method(ideAutomationSwitch:))]
        fn switch_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let place = build::place_of(sender);
                let subject = place.and_then(|place| self.ivars().rows.borrow().get(place).map(|row| row.subject.clone()));
                if let Some(Subject::Automation(id)) = subject {
                    self.turn(id, ide_ui_settings::form::is_on(sender));
                }
            });
        }

        #[unsafe(method(ideAutomationOpenRow:))]
        fn open_row_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(subject) = self.chosen() {
                    self.open(&subject);
                }
            });
        }

        #[unsafe(method(ideAutomationOpen:))]
        fn open_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(subject) = self.chosen() {
                    self.open(&subject);
                }
            });
        }

        #[unsafe(method(ideAutomationOrder:))]
        fn order_action(&self, sender: Option<&AnyObject>) {
            guarded((), || crate::orders::open_order(self.ivars().window, sender));
        }

        #[unsafe(method(ideAutomationSeen:))]
        fn seen_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(Subject::Need { automation, started }) = self.chosen() {
                    self.change(Call::Seen { id: automation, started });
                }
            });
        }

        #[unsafe(method(ideAutomationRun:))]
        fn run_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(Subject::Automation(id)) = self.chosen() {
                    self.change(Call::Run { id, once: new_id(), dry: false });
                }
            });
        }

        #[unsafe(method(ideAutomationTrial:))]
        fn trial_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(Subject::Automation(id)) = self.chosen() {
                    self.change(Call::Run { id, once: new_id(), dry: true });
                }
            });
        }

        #[unsafe(method(ideAutomationRemove:))]
        fn remove_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.ask_to_remove());
        }

        #[unsafe(method(ideAutomationIssuePage:))]
        fn issue_page_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(Subject::Issue(url)) = self.chosen() {
                    host().show_page(self.ivars().window.id(), &url);
                }
            });
        }

        #[unsafe(method(ideAutomationAgree:))]
        fn agree_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.ask_to_agree(sender));
        }

        #[unsafe(method(ideAutomationServices:))]
        fn services_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.show_services());
        }

        #[unsafe(method(ideAutomationAgain))]
        fn again_action(&self) {
            guarded((), || {
                if self.ivars().window.is_open() {
                    self.read();
                }
            });
        }
    }
);

impl AutomationPanel {
    pub(crate) fn new(tabs: &Rc<OpenTabs>, window: Workspace) -> Retained<AutomationPanel> {
        let mtm = window.mtm();
        let ivars = Ivars {
            tabs: tabs.clone(),
            window,
            template: RefCell::default(),
            listed: RefCell::default(),
            project: RefCell::default(),
            problem: RefCell::default(),
            rows: RefCell::default(),
            reads: Cell::new(0),
            held: HeldReload::default(),
            views: OnceCell::new(),
        };
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let panel: Retained<AutomationPanel> = unsafe { msg_send![super(Self::alloc(mtm).set_ivars(ivars)), init] };
        let views = panel.build();
        let _ = panel.ivars().views.set(views);
        let weak = Weak::from_retained(&panel);
        tabs.shared
            .follow(move || weak.load().map(|panel| panel.read_all()).is_some());
        panel
    }

    fn views(&self) -> Option<&Views> {
        self.ivars().views.get()
    }

    /// Puts the panel's page and buttons into its window.
    pub(crate) fn show_in(&self, window: Workspace) {
        if let Some(views) = self.views() {
            window.set_panel_page(Panel::Automation, &views.page);
            window.set_panel_accessory(Panel::Automation, &views.header);
        }
    }

    fn build(&self) -> Views {
        let mtm = self.mtm();
        let me: &AnyObject = self.as_ref();
        let pause = header_button(mtm, "pause", t("Alle pausieren"), Some(me), sel!(ideAutomationPause:));
        let add = header_button(
            mtm,
            "plus",
            t("Automation hinzufügen"),
            Some(me),
            sel!(ideAutomationAddMenu:),
        );
        let header = header_of(mtm, &[&pause, &add]);
        let table = NSTableView::initWithFrame(NSTableView::alloc(mtm), ide_ui_common::panel::LIST_FRAME);
        let scroll = ide_ui_common::panel::source_list_table(mtm, &table, "automation", t("Automation"));
        // The source list would set its rows in past the panel's title.
        table.setStyle(objc2_app_kit::NSTableViewStyle::FullWidth);
        table.setBackgroundColor(&objc2_app_kit::NSColor::clearColor());
        let rows = TableRows::new(
            |me: &AutomationPanel, _| me.ivars().rows.borrow().len(),
            |me: &AutomationPanel, _, _, row| me.cell(row),
        )
        .row_views(|me, _, _| Some(ide_ui_common::panel::WideRow::make(me.mtm())))
        .heights(|me, _, row| {
            let heading = me.ivars().rows.borrow().get(row).is_some_and(Line::is_heading);
            ui_size::scaled(if heading { row::HEADING } else { row::HEIGHT })
        })
        .selectable(|me, _, row| {
            let rows = me.ivars().rows.borrow();
            rows.get(row)
                .is_some_and(|row| !row.is_heading() && row.subject != Subject::Recurring)
        });
        TableSource::attach(&table, self, rows);
        set_action(&table, me, sel!(ideAutomationOpenRow:));
        context_menu(mtm, &table, self);
        ui_size::follow_row_heights(&table);
        let note = note_line(mtm, style::SMALL);
        let note_row = padded(mtm, &note);
        note_row.setHidden(true);
        let empty = ide_ui_common::panel::empty_state(
            mtm,
            EmptyState {
                symbol: Panel::Automation.symbol(),
                title: t("Keine Automation"),
                detail: t(
                    "Lass den Server nach Zeitplan einen Agenten arbeiten, ein Skript laufen oder freigegebene Issues umsetzen, auch wenn dieses Fenster zu ist.",
                ),
                width: style::EXPLANATION_WIDTH,
                semibold: false,
                button: Some(EmptyButton::Push {
                    title: t("Automation hinzufügen"),
                    target: me,
                    action: sel!(ideAutomationAdd:),
                }),
            },
        );
        empty.setHidden(true);
        let page = ide_ui_common::panel::panel_page(mtm);
        page.addView_inGravity(&note_row, NSStackViewGravity::Top);
        page.addView_inGravity(&empty, NSStackViewGravity::Center);
        page.addView_inGravity(&scroll, NSStackViewGravity::Top);
        let weak = Weak::from(self);
        HeldReload::watch(&page, move || {
            if let Some(me) = weak.load() {
                me.read_all();
            }
        });
        Views {
            page,
            header,
            pause,
            note,
            note_row,
            empty,
            table,
            scroll: scroll.into_super(),
        }
    }

    fn place(&self) -> Option<Place> {
        host().place(self.ivars().window.id())
    }

    /// Reads the list from the server, and now and then what the project has beside it.
    pub(crate) fn read(&self) {
        self.again();
        let Some(place) = self.place() else {
            let why = t("Der Server kennt diesen Ordner noch nicht als Arbeitsbereich.");
            return self.failed_to_read(why.to_owned());
        };
        if let Some(why) = host().refuses(&place) {
            return self.failed_to_read(why);
        }
        self.ask(&place, Call::List {}, |me, answer| match answer {
            Ok(answer) => me.heard(answer),
            Err(why) => me.failed_to_read(why.0),
        });
        let reads = self.ivars().reads.get();
        self.ivars().reads.set(reads.wrapping_add(1));
        let orders = self
            .ivars()
            .listed
            .borrow()
            .as_ref()
            .is_some_and(|listed| listed.orders);
        if orders && (reads <= 1 || reads.is_multiple_of(PROJECT_EVERY)) {
            let workspace = place.workspace.clone();
            self.ask(&place, Call::Project { workspace }, |me, answer| {
                // The list says why its server does not answer.
                if let Ok(answer) = answer {
                    me.heard(answer);
                }
            });
        }
    }

    /// Reads the list again after a while.
    fn again(&self) {
        let object: &NSObject = self;
        // SAFETY: Cancels only this panel's own wait, whose selector takes no argument.
        unsafe {
            NSObject::cancelPreviousPerformRequestsWithTarget_selector_object(object, sel!(ideAutomationAgain), None);
        }
        let away = self
            .views()
            .is_none_or(|views| ide_ui_common::panel::out_of_view(&views.page));
        let wait = if away { AWAY } else { IN_VIEW };
        // SAFETY: A selector without arguments that this class answers; the run loop retains the object until the call.
        unsafe { object.performSelector_withObject_afterDelay(sel!(ideAutomationAgain), None, wait.as_secs_f64()) };
    }

    /// Reads the list with the project's orders and issues, which come with every few reads else.
    pub(crate) fn read_all(&self) {
        self.ivars().reads.set(0);
        self.read();
    }

    /// Ends the panel's reads, as its window lets go of it.
    pub(crate) fn stop(&self) {
        let object: &NSObject = self;
        // SAFETY: Cancels only this panel's own wait, whose selector takes no argument.
        unsafe {
            NSObject::cancelPreviousPerformRequestsWithTarget_selector_object(object, sel!(ideAutomationAgain), None);
        }
    }

    fn ask(&self, place: &Place, call: Call, then: impl FnOnce(&AutomationPanel, Result<Answer, Explained>) + 'static) {
        let me = Weak::from(self);
        let then = move |answer| {
            if let Some(me) = me.load() {
                then(&me, answer);
            }
        };
        host().ask(place, call, Box::new(then));
    }

    fn failed_to_read(&self, why: String) {
        if self.ivars().problem.borrow().as_ref() != Some(&why) {
            *self.ivars().problem.borrow_mut() = Some(why);
            self.draw();
        }
    }

    fn heard(&self, answer: Answer) {
        let ivars = self.ivars();
        match answer {
            Answer::List(listed) => {
                *ivars.problem.borrow_mut() = None;
                let first = ivars.listed.borrow().is_none();
                let orders = listed.orders;
                *ivars.listed.borrow_mut() = Some(listed);
                self.draw();
                if first && orders {
                    self.read();
                }
            }
            Answer::Project(project) => {
                *ivars.project.borrow_mut() = project;
                self.draw();
            }
            Answer::Run(_) | Answer::Runs(_) | Answer::Targets(_) => {}
        }
    }

    /// Has the server do what the user asked, or tells why it did not.
    fn change(&self, call: Call) {
        let Some(place) = self.place() else { return };
        self.ask(&place, call, |me, answer| match answer {
            Ok(answer) => {
                me.heard(answer);
                me.ivars().tabs.shared.changed();
            }
            Err(why) => {
                me.reload(me.views().and_then(|views| me.subject_at(views.table.selectedRow())));
                me.tell(t("Das hat der Server nicht ausgeführt"), &why.0);
            }
        });
    }

    fn tell(&self, message: &str, detail: &str) {
        if let Some(window) = self.ivars().window.window() {
            Alert::new(self.mtm(), message)
                .warning()
                .informative(detail)
                .button(t("OK"), Role::Plain)
                .sheet(&window, |_| {});
        }
    }

    /// Shows the rows as they are now; the same rows again leave the list and an open menu as they are.
    fn draw(&self) {
        let ivars = self.ivars();
        let days = when::weekdays();
        let words = Words {
            time: &when::day_and_time,
            days: &days,
        };
        let workspace = self.place().map(|place| place.workspace).unwrap_or_default();
        let listed = ivars.listed.borrow();
        let rows = listed.as_ref().map_or_else(Vec::new, |listed| {
            lines::lines(listed, &ivars.project.borrow(), &workspace, &words)
        });
        let paused = listed.as_ref().is_some_and(|listed| listed.paused);
        let read = listed.is_some();
        drop(listed);
        ivars
            .window
            .set_symbol_status(Panel::Automation, lines::status(&rows).as_deref());
        let Some(views) = self.views() else { return };
        let selection = self.subject_at(views.table.selectedRow());
        let problem = ivars.problem.borrow().clone();
        let note = (problem.clone())
            .or_else(|| paused.then(|| t("Alle Automationen dieses Servers sind pausiert.").to_owned()))
            .or_else(|| ivars.project.borrow().problem.clone())
            .or_else(|| (!read).then(|| t("Lädt …").to_owned()));
        views.note.setStringValue(&ns(note.as_deref().unwrap_or("")));
        views.note_row.setHidden(note.is_none());
        views.empty.setHidden(!rows.is_empty() || !read || problem.is_some());
        views.scroll.setHidden(rows.is_empty());
        let (name, words) = if paused {
            ("play", t("Alle fortsetzen"))
        } else {
            ("pause", t("Alle pausieren"))
        };
        views.pause.setImage(symbol(name, words).as_deref());
        views.pause.setToolTip(Some(&ns(words)));
        set_label(&views.pause, Some(words));
        views.pause.setEnabled(read && problem.is_none());
        let caught_up = ivars.held.catch_up(&views.table);
        // Keep the table's indices bound to the displayed rows until the reload actually happens.
        if !ivars.held.holds(&views.table) && (caught_up || *ivars.rows.borrow() != rows) {
            ivars.rows.replace(rows);
            self.reload(selection);
        }
    }

    fn reload(&self, selection: Option<Subject>) {
        let Some(views) = self.views() else { return };
        let selected = selection.and_then(|subject| lines::position(&self.ivars().rows.borrow(), &subject));
        views.table.reloadData();
        if let Some(selected) = selected {
            let set = objc2_foundation::NSIndexSet::indexSetWithIndex(selected);
            views.table.selectRowIndexes_byExtendingSelection(&set, false);
        } else {
            // SAFETY: AppKit permits a nil sender for this action.
            unsafe { views.table.deselectAll(None) };
        }
    }

    fn cell(&self, row: usize) -> Option<Retained<NSView>> {
        let rows = self.ivars().rows.borrow();
        Some(row::view(self, rows.get(row)?, row))
    }

    fn subject_at(&self, row: isize) -> Option<Subject> {
        let rows = self.ivars().rows.borrow();
        rows.get(usize::try_from(row).ok()?).map(|row| row.subject.clone())
    }

    /// The row a menu is about: the one clicked, or else the selected one.
    fn chosen(&self) -> Option<Subject> {
        let table = &self.views()?.table;
        let clicked = table.clickedRow();
        self.subject_at(if clicked >= 0 { clicked } else { table.selectedRow() })
    }

    fn entry(&self, id: &str) -> Option<ListedAutomation> {
        let listed = self.ivars().listed.borrow();
        let mut entries = listed.as_ref()?.automations.iter();
        entries.find(|entry| entry.automation.id == id).cloned()
    }

    fn add(&self) {
        let window = self.ivars().window;
        if self.place_to_add().is_none() {
            return;
        }
        crate::tab::add(&self.ivars().tabs, window);
    }

    /// Opens what the row `subject` leads to.
    fn open(&self, subject: &Subject) {
        let window = self.ivars().window;
        match subject {
            Subject::Automation(id) | Subject::Agree(id) => {
                crate::tab::open(&self.ivars().tabs, window, id);
            }
            Subject::Need { automation, started } => self.open_need(automation, *started),
            Subject::Issue(url) => {
                let issue = (self.ivars().project.borrow().issues.iter())
                    .find(|issue| issue.url == *url)
                    .cloned();
                if let Some(issue) = issue {
                    self.ask_to_release(&issue);
                }
            }
            Subject::Heading | Subject::Recurring => {}
        }
    }

    /// Shows the tab or order of the run that waits, or its automation's tab with the run.
    fn open_need(&self, automation: &str, started: u64) {
        let window = self.ivars().window;
        let Some(entry) = self.entry(automation) else { return };
        let run = entry.needs.iter().find(|run| run.started == started);
        let shown = run.is_some_and(|run| match run.need {
            Some(Need::Question | Need::Acceptance) => {
                if run.orders.len() > 1
                    && let Some(views) = self.views()
                {
                    let table = &views.table;
                    let row = table.clickedRow();
                    let row = if row >= 0 { row } else { table.selectedRow() };
                    if row >= 0 {
                        crate::orders::choose_order(self, table, table.rectOfRow(row), run);
                        return true;
                    }
                }
                (crate::orders::first_here(run)).is_some_and(|order| host().show_order(window.id(), &order.id))
                    || (run.tab.as_ref()).is_some_and(|tab| host().show_tab(window.id(), tab))
            }
            _ => false,
        });
        if !shown {
            self.open(&Subject::Automation(automation.to_owned()));
        }
    }

    /// Shows the issue's whole text, which the user releases for work or not.
    fn ask_to_release(&self, issue: &WaitingIssue) {
        let Some(window) = self.ivars().window.window() else {
            return;
        };
        let mtm = self.mtm();
        let body = if issue.body.trim().is_empty() {
            t("Ohne Beschreibung.")
        } else {
            &issue.body
        };
        let field = ide_ui_common::alert::text::field(
            mtm,
            NSSize::new(480.0, 260.0),
            &style::body(),
            body,
            Some(t("Beschreibung des Issues")),
        );
        let author = issue.author.as_deref().unwrap_or(t("Unbekannt"));
        let detail = tf(
            "Von {}. Der Text kommt von außen und wird zum Auftrag eines Agenten, so wie er hier steht. Eine spätere Änderung hebt die Freigabe auf.",
            &[author],
        );
        let (me, issue) = (Weak::from(self), issue.clone());
        Alert::new(mtm, &format!("#{} {}", issue.number, issue.title))
            .informative(&detail)
            .accessory(&field)
            .button(t("Zur Umsetzung freigeben"), Role::Plain)
            .button(t("Abbrechen"), Role::CancelOnEscape)
            .sheet(&window, move |response| {
                let Some(me) = me.load().filter(|_| ide_ui_common::alert::first(response)) else {
                    return;
                };
                if let Some(place) = me.place() {
                    me.change(Call::Release {
                        workspace: place.workspace,
                        url: issue.url,
                        hash: issue.hash,
                    });
                }
            });
    }

    fn ask_to_remove(&self) {
        let Some(Subject::Automation(id)) = self.chosen() else {
            return;
        };
        let (Some(entry), Some(window)) = (self.entry(&id), self.ivars().window.window()) else {
            return;
        };
        let me = Weak::from(self);
        ide_ui_common::alert::confirm_delete(
            &window,
            &tf("„{}“ entfernen?", &[&entry.automation.name]),
            t("Der Zeitplan und der Verlauf gehen verloren. Was gerade läuft, läuft zu Ende."),
            t("Entfernen"),
            move || {
                if let Some(me) = me.load() {
                    me.change(Call::Remove { id });
                }
            },
        );
    }

    fn fill_menu(&self, menu: &NSMenu) {
        menu.removeAllItems();
        let Some(subject) = self.chosen() else { return };
        let mtm = self.mtm();
        let add = |title: &str, action: Sel, can: bool| {
            let entry = item(mtm, title, Some(action), "");
            set_target(&entry, self);
            entry.setEnabled(can);
            menu.addItem(&entry);
        };
        menu.setAutoenablesItems(false);
        match subject {
            Subject::Automation(id) => {
                let entry = self.entry(&id);
                let is_connected = (entry.as_ref())
                    .is_some_and(|entry| matches!(entry.automation.work, ide_automations::Work::Connected(_)));
                let running = (entry.and_then(|entry| entry.last)).is_some_and(|run| run.is_running());
                add(t("Öffnen"), sel!(ideAutomationOpen:), true);
                add(t("Jetzt ausführen"), sel!(ideAutomationRun:), !running);
                if is_connected {
                    add(t("Probelauf starten"), sel!(ideAutomationTrial:), !running);
                }
                menu.addItem(&separator(mtm));
                add(t("Entfernen …"), sel!(ideAutomationRemove:), true);
            }
            Subject::Need { automation, started } => {
                let entry = self.entry(&automation);
                let need = entry.and_then(|entry| entry.needs.into_iter().find(|run| run.started == started)?.need);
                add(t("Öffnen"), sel!(ideAutomationOpen:), true);
                // A question and changes to accept go once they are answered.
                let settles = matches!(need, Some(Need::Question | Need::Acceptance));
                add(t("Erledigt"), sel!(ideAutomationSeen:), !settles);
                if need == Some(Need::SignIn) {
                    add(t("Konnektoren öffnen …"), sel!(ideAutomationServices:), true);
                }
            }
            Subject::Agree(_) => {
                add(t("Öffnen"), sel!(ideAutomationOpen:), true);
                add(t("Bestätigen …"), sel!(ideAutomationAgree:), true);
            }
            Subject::Issue(_) => {
                add(t("Zur Umsetzung freigeben …"), sel!(ideAutomationOpen:), true);
                add(t("Seite öffnen"), sel!(ideAutomationIssuePage:), true);
            }
            Subject::Heading | Subject::Recurring => {}
        }
    }
}

impl ide_ui_common::registry::WorkspacePart for AutomationPanel {
    fn workspace(&self) -> Option<Workspace> {
        self.ivars().window.load()
    }

    fn root(&self) -> &std::path::Path {
        std::path::Path::new("")
    }
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
