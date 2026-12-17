//! The Software Factory tab (E175; the Kanban board struck, F66): without orders the four steps of an order and "Neuer
//! Auftrag …" (E228); with orders the fleet line with the figures read from the orders' logs (E180) folded under it once five orders give them
//! weight, the station strip whose buttons filter the table, and the sortable table of every order, which shows first
//! what has waited longest for the user. A double click or Return opens an order's tab; the gear opens "Software
//! Factory für <Ordner>".

use std::cell::{Cell, OnceCell, RefCell};

use ide_factory::OrderId;
use ide_factory::station::Station;
use ide_ui_common::util::{guarded, ns};
use ide_ui_common::workspace_host::{AgentStatus, TabDecor, TabId, TabKind, Tabs};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSColor, NSControlStateValueOff, NSControlStateValueOn, NSControlTextEditingDelegate,
    NSStackView, NSTableColumn, NSTableView, NSTableViewDataSource, NSTableViewDelegate, NSTextField, NSView,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSSortDescriptor};
use splat_i18n::{t, tf};

use crate::actions::Target;
use crate::host::host;
use crate::model::board::{
    BoardLook, BoardView, COLUMNS, FleetWords, column_of, column_title, confirm_label, key_of, loosening_of,
};
use crate::table::OrderTable;
use crate::ui;
use ide_factory::workflow::rules::Loosening;
use ide_ui_common::style::space;

/// The key of the Leitstand tab, one per window (E64).
pub(crate) const TAB_KEY: &str = "leitstand";

pub(crate) struct BoardIvars {
    target: Target,
    tab: Cell<Option<TabId>>,
    view: RefCell<BoardView>,
    /// The hashes of the loosenings shown, by the tags of their buttons.
    loosenings: RefCell<Vec<String>>,
    /// What the strip and the table, the fleet line and the notices show, each built again only when it changes.
    look: RefCell<Option<BoardLook>>,
    fleet: RefCell<Option<FleetWords>>,
    notices: RefCell<Option<Vec<String>>>,
    /// Whether the tab shows the red dot.
    waits: Cell<Option<bool>>,
    /// Whether a reload came while the tab was out of view, which it catches up on in view.
    stale: Cell<bool>,
    ui: OnceCell<BoardUi>,
}

/// How many orders the figures from the logs (E180) rest on before the tab shows them (E228).
const FIGURES_FROM: u32 = 5;

struct BoardUi {
    /// The four steps and "Neuer Auftrag …", while the folder has no order.
    intro: Retained<NSStackView>,
    /// The drafts of orders, each a button that opens its tab (E219).
    drafts: Retained<NSStackView>,
    /// The fleet, the figures, the strip and the table, while it has some.
    orders: Vec<Retained<NSView>>,
    notices: Retained<NSStackView>,
    fleet: Retained<NSStackView>,
    metrics: Retained<crate::metrics::MetricsSection>,
    strip: Retained<NSStackView>,
    table: Retained<OrderTable>,
    empty: Retained<NSTextField>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `BoardTab` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEFactoryBoardTab"]
    #[ivars = BoardIvars]
    pub(crate) struct BoardTab;

    unsafe impl NSObjectProtocol for BoardTab {}

    unsafe impl NSTableViewDataSource for BoardTab {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn row_count(&self, _table: &NSTableView) -> isize {
            guarded(0, || isize::try_from(self.ivars().view.borrow().rows().len()).unwrap_or(0))
        }

        #[unsafe(method(tableView:sortDescriptorsDidChange:))]
        fn sort_changed(&self, table: &NSTableView, _old: &NSArray<NSSortDescriptor>) {
            guarded((), || self.sorted(table));
        }
    }

    unsafe impl NSControlTextEditingDelegate for BoardTab {}

    unsafe impl NSTableViewDelegate for BoardTab {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for(&self, table: &NSTableView, column: Option<&NSTableColumn>, row: isize) -> Option<Retained<NSView>> {
            guarded(None, || {
                let key = column?.identifier().to_string();
                let column = column_of(&key)?;
                let view = self.ivars().view.borrow();
                let row = view.rows().get(usize::try_from(row).ok()?)?;
                Some(crate::table::cell(table, row, column, &key))
            })
        }
    }

    impl BoardTab {
        #[unsafe(method(ideFactoryStation:))]
        fn station_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let station = sender
                    .and_then(|s| s.downcast_ref::<NSButton>())
                    .and_then(|b| Station::ALL.get(usize::try_from(b.tag()).ok()?).copied());
                if let Some(station) = station {
                    self.ivars().view.borrow_mut().click(station);
                    self.show();
                }
            });
        }

        #[unsafe(method(ideFactoryOpenRow:))]
        fn open_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let table = &self.ui().table;
                let row = if table.clickedRow() >= 0 { table.clickedRow() } else { table.selectedRow() };
                if let Some(id) = self.order_at(row) {
                    crate::order::open(&self.ivars().target, &id);
                }
            });
        }

        #[unsafe(method(ideFactoryConfirm:))]
        fn confirm_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(button) = sender.and_then(|s| s.downcast_ref::<objc2_app_kit::NSButton>()) {
                    self.confirm(button.tag());
                }
            });
        }

        #[unsafe(method(ideFactoryNewOrder:))]
        fn new_order_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                crate::draft::new(&self.ivars().target, None);
            });
        }

        #[unsafe(method(ideFactoryOpenDraft:))]
        fn open_draft_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(id) = ui::draft_of(sender) {
                    crate::draft::open(&self.ivars().target, &id);
                }
            });
        }

        #[unsafe(method(ideFactoryProjectSettings:))]
        fn settings_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || crate::project::show(&self.ivars().target));
        }
    }
);

/// Opens the Leitstand tab in `target`'s window, or brings it to the front; whether it shows.
pub(crate) fn show(target: &Target) -> bool {
    let window = target.window();
    if window.select_tab(TAB_KEY) {
        if let Some(state) = target.state() {
            crate::came_to_front(window, &state);
        }
        return true;
    }
    let Some(state) = target.state() else { return false };
    let tab = BoardTab::new(window.mtm(), target.clone());
    let Some(id) = window.add_tab(
        TabKind::Leitstand,
        Some(TAB_KEY.to_string()),
        t("Software Factory"),
        Retained::into_super(tab.clone()),
    ) else {
        return false;
    };
    tab.ivars().tab.set(Some(id));
    let number = state.boards.next_id();
    state.boards.insert(number, objc2::rc::Weak::from_retained(&tab));
    tab.reload();
    true
}

impl BoardTab {
    fn new(mtm: MainThreadMarker, target: Target) -> Retained<BoardTab> {
        let ivars = BoardIvars {
            target,
            tab: Cell::new(None),
            view: RefCell::new(BoardView::default()),
            loosenings: RefCell::new(Vec::new()),
            look: RefCell::new(None),
            fleet: RefCell::new(None),
            notices: RefCell::new(None),
            waits: Cell::new(None),
            stale: Cell::new(false),
            ui: OnceCell::new(),
        };
        // SAFETY: NSView's initializer, called once on the newly allocated object.
        let tab: Retained<BoardTab> = unsafe { msg_send![super(BoardTab::alloc(mtm).set_ivars(ivars)), init] };
        let _ = tab.ivars().ui.set(tab.build(mtm));
        let weak = objc2::rc::Weak::from_retained(&tab);
        let came = move || {
            if let Some(tab) = weak.load() {
                tab.catch_up();
            }
        };
        ide_ui_common::panel::watch_view(&tab, came, None);
        tab
    }

    fn build(&self, mtm: MainThreadMarker) -> BoardUi {
        let me: &AnyObject = self.as_ref();
        let head = ui::row(mtm, space::M);
        head.addArrangedSubview(&ui::title(mtm, t("Software Factory")));
        let gear = ide_ui_common::util::symbol_button(
            mtm,
            "gearshape",
            t("Software-Factory-Einstellungen …"),
            ide_ui_common::style::symbol::MEDIUM,
            Some(me),
            sel!(ideFactoryProjectSettings:),
        );
        ide_ui_common::util::set_label(&gear, Some(t("Software-Factory-Einstellungen …")));
        head.addArrangedSubview(&gear);
        let notices = ui::column(mtm, space::XS);
        let fleet = ui::column(mtm, space::XXS);
        let metrics = crate::metrics::MetricsSection::new(mtm);
        let strip = ui::row(mtm, space::XS);
        strip.setAccessibilityLabel(Some(&ns(t("Stationen"))));
        let table = OrderTable::new(mtm);
        for (column, key) in COLUMNS {
            let item = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns(key));
            item.setTitle(&ns(column_title(column)));
            item.setSortDescriptorPrototype(Some(&NSSortDescriptor::sortDescriptorWithKey_ascending(
                Some(&ns(key)),
                true,
            )));
            item.setWidth(if key == "title" { 220.0 } else { 120.0 });
            table.addTableColumn(&item);
        }
        table.setUsesAlternatingRowBackgroundColors(true);
        table.setAllowsColumnReordering(false);
        table.setAccessibilityLabel(Some(&ns(t("Aufträge"))));
        let (sort, ascending) = self.ivars().view.borrow().sorting();
        let first = NSSortDescriptor::sortDescriptorWithKey_ascending(Some(&ns(key_of(sort))), ascending);
        table.setSortDescriptors(&NSArray::from_retained_slice(&[first]));
        ide_ui_common::util::set_table_source(&table, self);
        ide_ui_common::util::set_double_action(&table, me, sel!(ideFactoryOpenRow:));
        let scroll = objc2_app_kit::NSScrollView::new(mtm);
        scroll.setHasVerticalScroller(true);
        scroll.setDocumentView(Some(&table));
        scroll.setBorderType(objc2_app_kit::NSBorderType::BezelBorder);
        scroll
            .heightAnchor()
            .constraintGreaterThanOrEqualToConstant(240.0)
            .setActive(true);
        let empty = ui::note(mtm, "", 520.0);
        let intro = intro(mtm, me);
        let drafts = ui::drafts(mtm);
        let column = ui::column(mtm, space::L);
        column.setEdgeInsets(objc2_foundation::NSEdgeInsets {
            top: space::M,
            left: space::GROUP,
            bottom: space::GROUP,
            right: space::GROUP,
        });
        for view in [
            &*head as &NSView,
            &notices,
            &drafts,
            &intro,
            &fleet,
            &metrics,
            &strip,
            &empty,
            &scroll,
        ] {
            column.addArrangedSubview(view);
        }
        for wide in [&*scroll as &NSView, &metrics] {
            wide.widthAnchor()
                .constraintEqualToAnchor_constant(&column.widthAnchor(), -2.0 * space::GROUP)
                .setActive(true);
        }
        column.setHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Vertical);
        self.addSubview(&column);
        ide_ui_common::util::auto_layout(&[&column]);
        ide_ui_common::util::pin_edges(&column, self);
        let orders: Vec<Retained<NSView>> = [&*fleet as &NSView, &metrics, &strip, &scroll]
            .into_iter()
            .map(objc2::Message::retain)
            .collect();
        BoardUi {
            intro,
            drafts,
            orders,
            notices,
            fleet,
            metrics,
            strip,
            table,
            empty,
        }
    }

    #[expect(
        clippy::expect_used,
        reason = "the view builds its parts when it is made, before anything calls this"
    )]
    fn ui(&self) -> &BoardUi {
        self.ivars().ui.get().expect("the tab builds its views in `new`")
    }

    /// The folder of its window.
    pub(crate) fn root(&self) -> &std::path::Path {
        self.ivars().target.root()
    }

    pub(crate) fn window(&self) -> ide_ui_common::workspace_host::Workspace {
        self.ivars().target.window()
    }

    pub(crate) fn tab(&self) -> Option<TabId> {
        self.ivars().tab.get()
    }

    pub(crate) fn view(&self) -> std::cell::Ref<'_, BoardView> {
        self.ivars().view.borrow()
    }

    /// Reads the folder's orders and fleet again and shows what changed, with the filter and sort kept; out of view
    /// only the tab's red dot follows until it comes back.
    pub(crate) fn reload(&self) {
        let now = crate::now();
        let board = host().board(self.root());
        self.ivars().view.borrow_mut().set(board, now);
        let waits = self.view().waits();
        if self.ivars().waits.replace(Some(waits)) != Some(waits)
            && let Some(tab) = self.tab()
        {
            let status = if waits { AgentStatus::Waiting } else { AgentStatus::Idle };
            self.ivars().target.window().set_tab_status(tab, status);
        }
        let away = !ui::on_screen(self);
        self.ivars().stale.set(away);
        if !away {
            self.show_changes(now);
        }
    }

    /// Shows what changed of the board read last, the fleet line at `now` (wall clock), the figures and the notices.
    fn show_changes(&self, now: u64) {
        self.ivars().stale.set(false);
        self.show_fleet(now);
        let figures = host().metrics(self.root()).filter(|m| m.orders() >= FIGURES_FROM);
        self.ui().metrics.set(figures.as_ref());
        self.ui().metrics.setHidden(figures.is_none() || self.view().is_empty());
        self.show_notices();
        if self.ivars().look.borrow().as_ref() != Some(&self.view().look()) {
            self.show();
        }
    }

    /// Reads the folder again if a reload came while the tab was out of view and it is in view now.
    pub(crate) fn catch_up(&self) {
        if self.ivars().stale.get() && ui::on_screen(self) {
            self.reload();
        }
    }

    /// The fleet line at `now` (wall clock), built again when its words changed.
    fn show_fleet(&self, now: u64) {
        let fleet = FleetWords::new(host().fleet(self.root()).as_ref(), now, &crate::local_day(now));
        if self.ivars().fleet.borrow().as_ref() == Some(&fleet) {
            return;
        }
        let mtm = self.mtm();
        let ui = self.ui();
        ui::clear(&ui.fleet);
        for line in [fleet.orders(), fleet.day(), fleet.disk()]
            .into_iter()
            .chain(fleet.quotas().iter().map(String::as_str))
            .filter(|line| !line.is_empty())
        {
            ui.fleet.addArrangedSubview(&ui::note(mtm, line, 640.0));
        }
        *self.ivars().fleet.borrow_mut() = Some(fleet);
    }

    /// Errors of the workflow file, unreadable logs and loosenings that wait for confirmation, above the fleet; built
    /// again when they changed.
    fn show_notices(&self) {
        let notices = host().notices(self.root());
        let errors = notices
            .errors
            .iter()
            .map(|error| tf("Workflow-Datei: {}", &[&crate::model::words::workflow_error(error)]));
        let problems = notices.problems.iter().map(crate::model::words::restore_problem);
        let loosenings = notices
            .loosenings
            .iter()
            .flat_map(|loosening| [crate::model::words::loosening(loosening), loosening.hash()]);
        let unreachable = (notices.blocked.clone()).or_else(|| notices.unreachable.then(unreachable_words));
        let busy = (self.ivars().target.state())
            .is_some_and(|state| crate::actions::is_under_way(&state, self.root()))
            .then(|| crate::actions::under_way_words().to_string());
        let said: Vec<String> = (busy.iter().cloned())
            .chain(unreachable.iter().cloned())
            .chain(errors)
            .chain(problems)
            .chain(loosenings)
            .collect();
        if self.ivars().notices.borrow().as_ref() == Some(&said) {
            return;
        }
        *self.ivars().notices.borrow_mut() = Some(said);
        let mtm = self.mtm();
        let me: &AnyObject = self.as_ref();
        let ui = self.ui();
        ui::clear(&ui.notices);
        if let Some(words) = &busy {
            ui.notices.addArrangedSubview(&ui::note(mtm, words, 640.0));
        }
        if let Some(words) = &unreachable {
            ui.notices.addArrangedSubview(&ui::note(mtm, words, 640.0));
        }
        for error in &notices.errors {
            let line = tf("Workflow-Datei: {}", &[&crate::model::words::workflow_error(error)]);
            ui.notices.addArrangedSubview(&ui::note(mtm, &line, 640.0));
        }
        for problem in &notices.problems {
            let line = crate::model::words::restore_problem(problem);
            ui.notices.addArrangedSubview(&ui::note(mtm, &line, 640.0));
        }
        for (index, loosening) in notices.loosenings.iter().enumerate() {
            let row = ui::row(mtm, space::M);
            row.addArrangedSubview(&ui::note(mtm, &crate::model::words::loosening(loosening), 520.0));
            let tag = isize::try_from(index).unwrap_or(0);
            let confirm = ui::button(mtm, t("Bestätigen"), me, sel!(ideFactoryConfirm:), tag);
            ide_ui_common::util::set_label(&confirm, Some(&confirm_label(loosening)));
            row.addArrangedSubview(&confirm);
            ui.notices.addArrangedSubview(&row);
        }
        *self.ivars().loosenings.borrow_mut() = notices.loosenings.iter().map(Loosening::hash).collect();
        ui.notices.setHidden(
            busy.is_none()
                && unreachable.is_none()
                && notices.errors.is_empty()
                && notices.problems.is_empty()
                && notices.loosenings.is_empty(),
        );
    }

    /// Confirms the loosening the button at `index` stood beside, if the folder still asks for it.
    fn confirm(&self, index: isize) {
        let shown = usize::try_from(index)
            .ok()
            .and_then(|i| self.ivars().loosenings.borrow().get(i).cloned());
        let notices = host().notices(self.root());
        if let Some(loosening) = shown.and_then(|hash| loosening_of(&notices.loosenings, &hash)) {
            host().confirm_loosening(self.root(), loosening);
        }
        self.reload();
    }

    /// Shows the strip and the table as the model has them now, building again only what changed.
    fn show(&self) {
        let look = self.view().look();
        let before = self.ivars().look.borrow_mut().take();
        if before.as_ref().is_none_or(|before| !look.same_strip(before)) {
            self.show_strip();
        }
        let changed = before.as_ref().and_then(|before| look.changed_rows(before));
        *self.ivars().look.borrow_mut() = Some(look);
        let table = &self.ui().table;
        match changed {
            Some(rows) if rows.is_empty() => {}
            Some(rows) => {
                let indexes = objc2_foundation::NSMutableIndexSet::new();
                for row in rows {
                    indexes.addIndex(row);
                }
                let columns = objc2_foundation::NSIndexSet::indexSetWithIndexesInRange(objc2_foundation::NSRange::new(
                    0,
                    usize::try_from(table.numberOfColumns()).unwrap_or(0),
                ));
                table.reloadDataForRowIndexes_columnIndexes(&indexes, &columns);
            }
            None => {
                let selected = self.order_at(table.selectedRow());
                table.reloadData();
                if let Some(id) = selected
                    && let Some(index) = self.ivars().view.borrow().rows().iter().position(|r| *r.id() == id)
                {
                    let rows = objc2_foundation::NSIndexSet::indexSetWithIndex(index);
                    table.selectRowIndexes_byExtendingSelection(&rows, false);
                }
            }
        }
    }

    /// Builds the strip again and says why the table is empty, if it is; a folder without orders shows the steps
    /// instead.
    fn show_strip(&self) {
        let mtm = self.mtm();
        let ui = self.ui();
        let me: &AnyObject = self.as_ref();
        ui::clear(&ui.strip);
        let view = self.view();
        let none = view.is_empty();
        let drafts = host().drafts(self.root());
        ui::show_drafts(&ui.drafts, &drafts, me, sel!(ideFactoryOpenDraft:));
        ui.intro.setHidden(!none || !drafts.is_empty());
        for part in &ui.orders {
            part.setHidden(none);
        }
        if none {
            ui.metrics.setHidden(true);
            ui.empty.setHidden(true);
            return;
        }
        for (index, stop) in view.strip().iter().enumerate() {
            if index > 0 {
                let chevron = objc2_app_kit::NSImageView::new(mtm);
                chevron.setImage(ide_ui_common::util::symbol("chevron.forward", "").as_deref());
                chevron.setContentTintColor(Some(&NSColor::tertiaryLabelColor()));
                chevron.setAccessibilityElement(false);
                ui.strip.addArrangedSubview(&chevron);
            }
            let button = ui::button(
                mtm,
                &stop.title(),
                me,
                sel!(ideFactoryStation:),
                isize::try_from(index).unwrap_or(0),
            );
            button.setButtonType(objc2_app_kit::NSButtonType::PushOnPushOff);
            button.setBezelStyle(objc2_app_kit::NSBezelStyle::Push);
            button.setState(if stop.active() {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            ide_ui_common::util::set_label(&button, Some(&stop.spoken()));
            ui.strip.addArrangedSubview(&button);
        }
        let rows = view.rows();
        ui.empty.setStringValue(&ns(&if rows.is_empty() {
            view.empty_words()
        } else {
            String::new()
        }));
        ui.empty.setHidden(!rows.is_empty());
    }

    fn sorted(&self, table: &NSTableView) {
        let descriptors = table.sortDescriptors();
        let Some(first) = descriptors.firstObject() else { return };
        let Some(column) = first.key().and_then(|key| column_of(&key.to_string())) else {
            return;
        };
        self.ivars().view.borrow_mut().sort(column, first.ascending());
        self.show();
    }

    fn order_at(&self, row: isize) -> Option<OrderId> {
        let index = usize::try_from(row).ok()?;
        self.ivars().view.borrow().rows().get(index).map(|r| r.id().clone())
    }

    /// The order selected in the table.
    pub(crate) fn selected_order(&self) -> Option<OrderId> {
        self.order_at(self.ui().table.selectedRow())
    }
}

/// The four steps of an order, a symbol, a title and a sentence each, and "Neuer Auftrag …" as the tab's main action.
fn intro(mtm: MainThreadMarker, me: &AnyObject) -> Retained<NSStackView> {
    let column = ui::column(mtm, space::L);
    column.addArrangedSubview(&ui::text(mtm, &crate::model::words::order_explained(), 640.0));
    for (number, (symbol, title, sentence)) in crate::model::words::steps().into_iter().enumerate() {
        let image = objc2_app_kit::NSImageView::new(mtm);
        image.setImage(ide_ui_common::util::symbol(symbol, title).as_deref());
        image.setContentTintColor(Some(&NSColor::controlAccentColor()));
        image.setAccessibilityElement(false);
        let words = ui::column(mtm, space::XXS);
        words.addArrangedSubview(&ui::subheading(mtm, &format!("{}. {title}", number + 1)));
        words.addArrangedSubview(&ui::note(mtm, &sentence, 560.0));
        let row = ui::row(mtm, space::M);
        row.setAlignment(objc2_app_kit::NSLayoutAttribute::Top);
        row.addArrangedSubview(&image);
        row.addArrangedSubview(&words);
        column.addArrangedSubview(&row);
    }
    let start = ui::button(mtm, t("Neuer Auftrag …"), me, sel!(ideFactoryNewOrder:), 0);
    ui::prominent(&start, true);
    column.addArrangedSubview(&start);
    column.setHidden(true);
    column
}

#[cfg(feature = "selftest")]
mod selftest_probe;

/// What the board says while the server that runs the folder's orders cannot be reached.
fn unreachable_words() -> String {
    t("Der Server ist nicht erreichbar. Die Aufträge laufen dort weiter und erscheinen, sobald er wieder antwortet.")
        .into()
}
