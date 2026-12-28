//! The Tests panel's view and controller (E111): a tree of package, file and test with each one's state as a symbol
//! whose shape tells the state apart, not its colour alone (E101); a header to run everything, list the tests again,
//! show failed ones only and stop; a context menu to run, debug or show a test's output.

use std::cell::{Cell, Ref, RefCell, RefMut};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::Duration;

use ide_test::board::{Board, Node, Row};
use ide_test::{DebugTarget, Scope, State, TestId, Tool};
use ide_ui_common::build;
use ide_ui_common::paint;
use ide_ui_common::panel::{Fold, KeyedTree, Nesting, PanelFolder, TreeOwner};
use ide_ui_common::registry::{Handle, Registry, WorkspacePart};
use ide_ui_common::ui_size;
use ide_ui_common::workspace_host::{WindowId, Workspace};
use ide_ui_remote::Remote;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSColor, NSControlStateValueOn, NSMenu, NSMenuDelegate, NSOutlineView, NSProgressIndicator, NSStackView,
    NSStackViewGravity, NSTextField, NSView,
};
use objc2_foundation::{NSIndexSet, NSObjectProtocol, NSRange};
use splat_i18n::{t, tf};

use crate::agents::Agents;
use crate::flow::{Event, Flow};
use crate::model::{Marks, RowCommand, row_commands, scope_of};
use crate::outline::{Change, Listing};
use ide_ui_common::util::{guarded, ns, set_double_action};

mod coverage;

/// The side of the spinner of the status line, AppKit's small one.
const SPINNER_SIDE: f64 = 16.0;

/// The way back to a window's Tests panel from an answer that arrives later or on another thread.
pub(crate) type PanelHandle = Handle<Retained<TestsPanel>>;

pub struct PanelIvars {
    handle: PanelHandle,
    /// The debuggers of every window, which debug the tests.
    debugger: Weak<ide_ui_debug::State>,
    /// The open editors, which show the tests' marks and open the places the panel names.
    editor: ide_ui_editor::State,
    /// The panel's window and folder; the tests of a remote workspace run on its server.
    pub(crate) folder: PanelFolder<Remote>,
    pub(crate) flow: RefCell<Flow>,
    pub(crate) agents: Agents<TestsPanel>,
    listing: RefCell<Listing>,
    tree: KeyedTree<Node>,
    /// Whether the rows were last opened as the board wanted with only failed tests shown.
    unfolded_failed_only: Cell<bool>,
    /// The gutter's test states of each file it drew.
    pub(crate) marks: RefCell<HashMap<PathBuf, Marks>>,
    views: RefCell<Option<Views>>,
    /// What shows the last run with coverage.
    pub(crate) coverage: crate::coverage::PanelCoverage,
}

/// The views of the page that change after it is built.
#[derive(Clone)]
struct Views {
    table: Retained<NSOutlineView>,
    scroll: Retained<NSView>,
    /// What the panel shows before the first run.
    empty: Retained<NSView>,
    /// What the panel shows when the folder has no tool that runs tests.
    none_found: Retained<NSView>,
    spinner: Retained<NSProgressIndicator>,
    status: Retained<NSTextField>,
    /// The row of the spinner and the status, hidden while neither has anything to show.
    status_row: Retained<NSStackView>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `TestsPanel` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDETestsPanel"]
    #[ivars = PanelIvars]
    pub struct TestsPanel;

    unsafe impl NSObjectProtocol for TestsPanel {}

    unsafe impl NSMenuDelegate for TestsPanel {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            guarded((), || self.fill_menu(menu));
        }
    }

    impl TestsPanel {
        #[unsafe(method(ideTestsRunAll:))]
        fn run_all(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.tell(Event::RunAll));
        }

        #[unsafe(method(ideTestsList:))]
        fn list_again(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.tell(Event::List { all: true }));
        }

        #[unsafe(method(ideTestsFailedOnly:))]
        fn failed_only(&self, sender: Option<&AnyObject>) {
            guarded((), || self.tell(Event::FailedOnly(is_on(sender))));
        }

        #[unsafe(method(ideTestsStop:))]
        fn stop(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.tell(Event::Stop));
        }

        #[unsafe(method(ideTestsDoubleClicked:))]
        fn double_clicked(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.reveal_clicked());
        }

        #[unsafe(method(ideTestsRunRow:))]
        fn run_row(&self, sender: Option<&AnyObject>) {
            guarded((), || self.on_row(sender, false));
        }

        #[unsafe(method(ideTestsDebugRow:))]
        fn debug_row(&self, sender: Option<&AnyObject>) {
            guarded((), || self.on_row(sender, true));
        }

        #[unsafe(method(ideTestsShowOutput:))]
        fn show_output(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.output_sheet());
        }

        #[unsafe(method(ideTestsRunCoverage:))]
        fn run_coverage(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.tell(Event::RunCoverage));
        }

        #[unsafe(method(ideTestsShowCoverage:))]
        fn show_coverage(&self, sender: Option<&AnyObject>) {
            guarded((), || self.tell(Event::CoverageShown(is_on(sender))));
        }
    }
);

impl TestsPanel {
    /// The panel of the window and folder `folder`, one of `panels` by its number.
    pub(crate) fn new(
        mtm: MainThreadMarker,
        panels: &Rc<Registry<Retained<TestsPanel>>>,
        debugger: &Rc<ide_ui_debug::State>,
        editor: &ide_ui_editor::State,
        folder: PanelFolder<Remote>,
    ) -> Retained<TestsPanel> {
        let window = folder.window;
        let this = Self::alloc(mtm).set_ivars(PanelIvars {
            handle: Handle::new(panels, folder.id, mtm),
            debugger: Rc::downgrade(debugger),
            editor: editor.clone(),
            flow: RefCell::new(Flow::new(folder.root.clone())),
            agents: Agents::default(),
            folder,
            listing: RefCell::new(Listing::default()),
            tree: KeyedTree::default(),
            unfolded_failed_only: Cell::new(false),
            marks: RefCell::new(HashMap::new()),
            views: RefCell::new(None),
            coverage: crate::coverage::PanelCoverage::new(mtm, window, editor),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    pub(crate) fn handle(&self) -> PanelHandle {
        self.ivars().handle.clone()
    }

    pub(crate) fn editor(&self) -> &ide_ui_editor::State {
        &self.ivars().editor
    }

    pub(crate) fn window(&self) -> WindowId {
        self.ivars().folder.window
    }

    pub(crate) fn root(&self) -> &Path {
        self.ivars().folder.root()
    }

    pub(crate) fn flow(&self) -> Ref<'_, Flow> {
        self.ivars().flow.borrow()
    }

    pub(crate) fn flow_mut(&self) -> RefMut<'_, Flow> {
        self.ivars().flow.borrow_mut()
    }

    pub(crate) fn board(&self) -> Ref<'_, Board> {
        Ref::map(self.flow(), |flow| &flow.board)
    }

    pub(crate) fn board_mut(&self) -> RefMut<'_, Board> {
        RefMut::map(self.flow_mut(), |flow| &mut flow.board)
    }

    fn views(&self) -> Option<Views> {
        self.ivars().views.borrow().clone()
    }

    /// The page and its header, for the window's sidebar.
    pub(crate) fn build(&self) -> (Retained<NSView>, Retained<NSStackView>) {
        let mtm = self.mtm();
        let me: &AnyObject = self.as_ref();
        let button =
            |name: &str, title: &str, action| ide_ui_common::panel::header_button(mtm, name, title, Some(me), action);
        let run = button("play.fill", t("Alle Tests ausführen"), sel!(ideTestsRunAll:));
        let find = button("arrow.clockwise", t("Tests suchen"), sel!(ideTestsList:));
        let failed = button(
            "line.3.horizontal.decrease.circle",
            t("Nur fehlgeschlagene"),
            sel!(ideTestsFailedOnly:),
        );
        failed.setButtonType(objc2_app_kit::NSButtonType::PushOnPushOff);
        let stop = button("stop.fill", t("Testlauf stoppen"), sel!(ideTestsStop:));
        let [coverage, shown] = self.coverage_buttons();
        let header = ide_ui_common::panel::header_of(mtm, &[&run, &coverage, &find, &failed, &shown, &stop]);
        let (table, scroll) = ide_ui_common::panel::tree_list(self, Nesting::Indented, "tests", t("Tests"));
        // A single click only selects; the double action reveals.
        set_double_action(&table, self, sel!(ideTestsDoubleClicked:));
        let (status_row, status, spinner) = status_row(mtm);
        let target: &AnyObject = self;
        let empty = ide_ui_common::panel::empty_state(
            mtm,
            ide_ui_common::panel::EmptyState {
                symbol: "checklist",
                title: t("Noch keine Tests ausgeführt"),
                detail: t("Führe die Tests aus, um ihre Ergebnisse hier zu sehen."),
                width: ide_ui_common::style::EXPLANATION_WIDTH,
                semibold: false,
                button: Some(ide_ui_common::panel::EmptyButton::Link {
                    title: t("Alle Tests ausführen"),
                    target: Some(target),
                    action: sel!(ideTestsRunAll:),
                }),
            },
        );
        let tools: Vec<&str> = Tool::ALL.iter().map(|tool| tool.name()).collect();
        let none_found = ide_ui_common::panel::empty_state(
            mtm,
            ide_ui_common::panel::EmptyState {
                symbol: "checklist",
                title: t("Keine Tests gefunden"),
                detail: &tf("Unterstützte Testwerkzeuge: {}", &[&tools.join(", ")]),
                width: ide_ui_common::style::EXPLANATION_WIDTH,
                semibold: false,
                button: Some(ide_ui_common::panel::EmptyButton::Link {
                    title: t("Tests suchen"),
                    target: Some(target),
                    action: sel!(ideTestsList:),
                }),
            },
        );
        let page = ide_ui_common::panel::panel_page(mtm);
        scroll.setHidden(true);
        none_found.setHidden(true);
        page.addView_inGravity(&status_row, NSStackViewGravity::Top);
        page.addView_inGravity(&scroll, NSStackViewGravity::Top);
        let covered = self.ivars().coverage.list.build();
        page.addView_inGravity(&covered, NSStackViewGravity::Top);
        page.addView_inGravity(&empty, NSStackViewGravity::Center);
        page.addView_inGravity(&none_found, NSStackViewGravity::Center);
        for row in [&status_row, &covered] {
            row.widthAnchor()
                .constraintEqualToAnchor(&page.widthAnchor())
                .setActive(true);
        }
        *self.ivars().views.borrow_mut() = Some(Views {
            table,
            scroll: scroll.into_super(),
            empty: empty.into_super(),
            none_found: none_found.into_super(),
            spinner,
            status,
            status_row,
        });
        (Retained::into_super(page), header)
    }

    /// Draws the tree as the board is now: row by row in place where the tree kept its shape, handing back the cells
    /// of the rows that did not change.
    pub(crate) fn show(&self) {
        let rows = self.board().rows();
        let change = self.ivars().listing.borrow_mut().show(rows);
        self.show_state();
        let Some(Views { table, .. }) = self.views() else {
            return;
        };
        let tree = &self.ivars().tree;
        match change {
            Change::Nothing => tree.drop_hidden_cells(),
            Change::Looks => {
                tree.drop_hidden_cells();
                let span = |count: isize| NSIndexSet::indexSetWithIndexesInRange(NSRange::new(0, count.unsigned_abs()));
                table
                    .reloadDataForRowIndexes_columnIndexes(&span(table.numberOfRows()), &span(table.numberOfColumns()));
            }
            Change::Shape => {
                tree.reload(&table);
                let listing = self.ivars().listing.borrow();
                tree.keep(|node| listing.row(node).is_some());
            }
        }
        let failed_only = self.board().failed_only;
        let switched = self.ivars().unfolded_failed_only.replace(failed_only) != failed_only;
        if change == Change::Shape || switched {
            self.unfold(&table, None);
        }
    }

    /// Shows the tree or the hint before the first run, and the spinner while tests run.
    fn show_state(&self) {
        let Some(views) = self.views() else { return };
        let (known, found_none, busy) = {
            let flow = self.flow();
            (flow.is_known(), flow.found_none(), flow.is_running())
        };
        let none = !known && found_none;
        views.scroll.setHidden(!known);
        views.empty.setHidden(known || none);
        views.none_found.setHidden(!none);
        views.spinner.setHidden(!busy);
        build::spin(&views.spinner, busy);
        views.show_status_row();
    }

    pub(crate) fn say(&self, text: &str) {
        if let Some(views) = self.views() {
            views.status.setStringValue(&ns(text));
            views.show_status_row();
        }
    }

    fn clicked_row(&self) -> Option<Row> {
        let Views { table, .. } = self.views()?;
        let node = KeyedTree::<Node>::chosen(&table)?;
        self.ivars().listing.borrow().row(&node).cloned()
    }

    fn on_row(&self, _sender: Option<&AnyObject>, debug: bool) {
        let Some(row) = self.clicked_row() else { return };
        let Some((tool, scope)) = scope_of(&self.board(), &row.node) else {
            return;
        };
        match (debug, scope) {
            (true, Scope::Test(id)) => self.debug(tool, &id),
            (_, scope) => self.tell(Event::Run(tool, scope)),
        }
    }

    /// Debugs the test `id` of `tool` in the panel's window, as the Debug panel does a program.
    pub(crate) fn debug(&self, tool: Tool, id: &TestId) {
        let Some((name, program)) = self.program(tool, id) else {
            let text = tf("Tests von {} lassen sich nicht debuggen", &[tool.name()]);
            ide_ui_common::alert::warn(self.mtm(), &text, "");
            return;
        };
        let workspace = Workspace::new(ide_ui_common::workbench::workspace_of(self.window()));
        if let Some(debugger) = self.debugger() {
            ide_ui_debug::debug_test(&debugger, workspace, name, program);
        }
    }

    pub(crate) fn debugger(&self) -> Option<Rc<ide_ui_debug::State>> {
        self.ivars().debugger.upgrade()
    }

    /// The name of the test `id` in the debugger and what runs it there; `None` where `tool` cannot be debugged.
    pub(crate) fn program(&self, tool: Tool, id: &TestId) -> Option<(String, ide_dap::TestProgram)> {
        let target = tool.debug(&self.flow().folder(tool), id)?;
        let program = match target {
            DebugTarget::Native { build, target, args } => ide_dap::TestProgram::Native {
                build: build.args,
                cwd: build.cwd,
                target,
                args,
            },
            DebugTarget::Go { package, args } => ide_dap::TestProgram::Go { package, args },
            DebugTarget::PythonModule { module, args, cwd } => ide_dap::TestProgram::PythonModule { module, args, cwd },
            DebugTarget::Node { program, args, cwd } => ide_dap::TestProgram::Node { program, args, cwd },
        };
        let name = id.name.rsplit("::").next().unwrap_or(&id.name).to_string();
        Some((name, program))
    }

    fn reveal_clicked(&self) {
        let Some(Row {
            node: Node::Test(index),
            ..
        }) = self.clicked_row()
        else {
            return;
        };
        let place = {
            let board = self.board();
            let entry = board.entries().get(index);
            entry.and_then(|e| e.failure.clone().or_else(|| e.test.location.clone()))
        };
        if let (Some(place), Some(window)) = (place, self.workspace()) {
            ide_ui_editor::reveal_position(self.editor(), &window, &place.path, place.line as usize, 1);
        }
    }

    fn fill_menu(&self, menu: &NSMenu) {
        menu.removeAllItems();
        let Some(row) = self.clicked_row() else { return };
        let mtm = self.mtm();
        let me: &AnyObject = self.as_ref();
        let item = |title: &str, action: objc2::runtime::Sel| {
            let entry = ide_ui_common::util::item(mtm, title, Some(action), "");
            ide_ui_common::util::set_target(&entry, me);
            entry
        };
        for command in row_commands(&row.node) {
            menu.addItem(&item(command.title(), action(command)));
        }
    }

    fn output_sheet(&self) {
        let text = self.flow().output().to_string();
        let message = match self.clicked_row().and_then(|row| match row.node {
            Node::Test(index) => self.board().entries().get(index).and_then(|e| e.message.clone()),
            _ => None,
        }) {
            Some(message) => format!("{message}\n\n{text}"),
            None => text,
        };
        ide_ui_editor::show_text(self.mtm(), t("Ausgabe des Testlaufs"), &message);
    }
}

impl Views {
    fn show_status_row(&self) {
        let said = self.status.stringValue().length() > 0;
        self.status_row.setHidden(!said && self.spinner.isHidden());
    }
}

impl TreeOwner for TestsPanel {
    type Key = Node;

    fn tree(&self) -> &KeyedTree<Node> {
        &self.ivars().tree
    }

    fn with_children<R>(&self, parent: Option<&Node>, read: impl FnOnce(&[Node]) -> R) -> R {
        read(self.ivars().listing.borrow().children(parent))
    }

    fn cell(&self, node: &Node) -> Option<Retained<NSView>> {
        let listing = self.ivars().listing.borrow();
        let row = listing.row(node)?;
        self.ivars()
            .tree
            .cell(node, &(&row.label, row.state), || Some(row_view(self.mtm(), row)))
    }

    fn fold(&self, node: &Node, _place: usize) -> Fold {
        if self.board().is_open(node) {
            Fold::Open
        } else {
            Fold::Kept
        }
    }

    fn user_toggled(&self, node: Node, open: bool) {
        self.board_mut().set_open(node, open);
    }
}

impl WorkspacePart for TestsPanel {
    fn workspace(&self) -> Option<Workspace> {
        self.ivars().folder.workspace()
    }

    fn root(&self) -> &Path {
        TestsPanel::root(self)
    }
}

/// The login shell's PATH.
pub(crate) fn login_path() -> Option<String> {
    let env = ide_ui_common::workspace_host::try_environment(Duration::ZERO).unwrap_or_default();
    ide_process::tool::var(&env, "PATH").map(str::to_string)
}

fn is_on(sender: Option<&AnyObject>) -> bool {
    sender
        .and_then(|s| s.downcast_ref::<NSButton>())
        .is_some_and(|button| button.state() == NSControlStateValueOn)
}

fn action(command: RowCommand) -> objc2::runtime::Sel {
    match command {
        RowCommand::Run => sel!(ideTestsRunRow:),
        RowCommand::Debug => sel!(ideTestsDebugRow:),
        RowCommand::ShowOutput => sel!(ideTestsShowOutput:),
    }
}

/// The symbol and its description for `state`; the shapes differ, so the state reads without colour.
pub fn state_symbol(state: State) -> (&'static str, &'static str, Retained<NSColor>) {
    match state {
        State::NotRun => ("circle", t("Nicht gelaufen"), paint::text_faint()),
        State::Running => ("clock", t("Läuft"), paint::blue()),
        State::Passed => ("checkmark.circle.fill", t("Bestanden"), paint::green()),
        State::Failed => ("xmark.octagon.fill", t("Fehlgeschlagen"), paint::red()),
        State::Skipped => ("minus.circle", t("Übersprungen"), paint::text_muted()),
    }
}

/// The line between the header and the list: a spinner while tests run, then what the panel last said, wrapped to
/// the sidebar's width so it never holds the sidebar wider.
fn status_row(
    mtm: MainThreadMarker,
) -> (
    Retained<NSStackView>,
    Retained<NSTextField>,
    Retained<NSProgressIndicator>,
) {
    let status = ide_ui_common::panel::note_line(mtm, ide_ui_common::style::SMALL);
    status.setContentHuggingPriority_forOrientation(
        objc2_app_kit::NSLayoutPriorityDefaultLow,
        objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
    );
    let spinner = build::spinner(mtm, objc2_app_kit::NSControlSize::Small);
    // A spinning indicator draws to fit its frame, which AppKit's control sizes would only change in steps.
    for side in [spinner.widthAnchor(), spinner.heightAnchor()] {
        let constraint = side.constraintEqualToConstant(SPINNER_SIDE);
        ui_size::follow_length(&constraint, SPINNER_SIDE);
        constraint.setActive(true);
    }
    spinner.setHidden(true);
    let row = ide_ui_common::panel::padded(mtm, &status);
    ui_size::follow_spacing(&row, ide_ui_common::style::space::S);
    row.insertArrangedSubview_atIndex(&spinner, 0);
    row.setHuggingPriority_forOrientation(
        objc2_app_kit::NSLayoutPriorityDefaultHigh,
        objc2_app_kit::NSLayoutConstraintOrientation::Vertical,
    );
    row.setHidden(true);
    (row, status, spinner)
}

fn row_view(mtm: MainThreadMarker, row: &Row) -> Retained<NSView> {
    let (name, description, color) = state_symbol(row.state);
    let spoken = format!("{}, {description}", row.label);
    // The outline indents by level itself.
    let (view, _) = ide_ui_common::panel::icon_row(mtm, (name, description, &color), &row.label, 0, &spoken);
    view.into_super()
}

#[cfg(feature = "selftest")]
mod selftest_probe;
