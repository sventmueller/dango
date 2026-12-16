//! The Problems panel of one window (E369): a row of filters above the problems of the folder by file, and a note in
//! their place while there are none. A click on a problem shows it in its editor, a double click also moves the
//! keyboard focus there.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ide_ui_common::panel::{EmptyState, Nesting, PanelOutline, RowItem, RowItems, empty_state};
use ide_ui_common::ui_size;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSControlSize, NSControlTextEditingDelegate, NSLayoutConstraintOrientation,
    NSOutlineView, NSOutlineViewDataSource, NSOutlineViewDelegate, NSPopUpButton, NSScrollView,
    NSSegmentSwitchTracking, NSSegmentedControl, NSStackView, NSTableColumn, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSEdgeInsets, NSNotification, NSObjectProtocol, NSPoint, NSRect, NSSize};
use splat_i18n::t;

use super::model::{Filter, Group, Level, Problem, Problems, Severity, Source};
use super::rows;
use crate::util::{activate, guarded, ns, set_action, set_double_action, set_label, set_outline_source};
use crate::window::WindowController;

/// What a row of the list stands for; a problem by its content, so a row keeps its object while it stays.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Row {
    File(PathBuf),
    Problem(PathBuf, Problem),
}

struct Views {
    page: Retained<NSView>,
    levels: Retained<NSSegmentedControl>,
    sources: Retained<NSPopUpButton>,
    scroll: Retained<NSScrollView>,
    outline: Retained<NSOutlineView>,
    /// Shown while the folder has no problems.
    none: Retained<NSStackView>,
    /// Shown while the filter hides every problem.
    hidden: Retained<NSStackView>,
}

pub(crate) struct PanelIvars {
    controller: Weak<WindowController>,
    root: PathBuf,
    views: OnceCell<Views>,
    problems: RefCell<Problems>,
    filter: RefCell<Filter>,
    groups: RefCell<Vec<Group>>,
    /// The sources the popup lists after its first item, which shows every source.
    sources: RefCell<Vec<Source>>,
    /// The files the user closed, which stay closed when the list is read anew.
    collapsed: RefCell<BTreeSet<PathBuf>>,
    items: RowItems<Row>,
    /// Whether what the list shows may be out of date, as it was hidden when the problems changed.
    stale: Cell<bool>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `ProblemsPanel` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEProblemsPanel"]
    #[ivars = PanelIvars]
    pub(crate) struct ProblemsPanel;

    unsafe impl NSObjectProtocol for ProblemsPanel {}

    unsafe impl NSControlTextEditingDelegate for ProblemsPanel {}

    unsafe impl NSOutlineViewDataSource for ProblemsPanel {
        #[unsafe(method(outlineView:numberOfChildrenOfItem:))]
        fn children_count(&self, _view: &NSOutlineView, item: Option<&AnyObject>) -> isize {
            guarded(0, || isize::try_from(self.children(item).len()).unwrap_or(0))
        }

        #[unsafe(method_id(outlineView:child:ofItem:))]
        fn child(&self, _view: &NSOutlineView, index: isize, item: Option<&AnyObject>) -> Retained<AnyObject> {
            let found = guarded(None, || {
                let row = self.children(item).into_iter().nth(usize::try_from(index).ok()?)?;
                Some(self.ivars().items.item(self.mtm(), &row))
            });
            found.map_or_else(|| objc2_foundation::NSString::new().into(), Into::into)
        }

        #[unsafe(method(outlineView:isItemExpandable:))]
        fn expandable(&self, _view: &NSOutlineView, item: &AnyObject) -> bool {
            guarded(false, || matches!(RowItems::<Row>::key_of(item), Some(Row::File(_))))
        }
    }

    unsafe impl NSOutlineViewDelegate for ProblemsPanel {
        #[unsafe(method_id(outlineView:viewForTableColumn:item:))]
        fn view_for(
            &self,
            _view: &NSOutlineView,
            _column: Option<&NSTableColumn>,
            item: &AnyObject,
        ) -> Option<Retained<NSView>> {
            guarded(None, || self.row_view(item))
        }

        #[unsafe(method(outlineViewItemDidCollapse:))]
        fn did_collapse(&self, notification: &NSNotification) {
            guarded((), || self.folded(notification, true));
        }

        #[unsafe(method(outlineViewItemDidExpand:))]
        fn did_expand(&self, notification: &NSNotification) {
            guarded((), || self.folded(notification, false));
        }
    }

    impl ProblemsPanel {
        #[unsafe(method(ideProblemsRowClicked:))]
        fn row_clicked(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open_clicked(false));
        }

        #[unsafe(method(ideProblemsRowDoubleClicked:))]
        fn row_double_clicked(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open_clicked(true));
        }

        #[unsafe(method(ideProblemsLevels:))]
        fn levels_changed(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let Some(views) = self.ivars().views.get() else { return };
                let levels = Level::ALL
                    .into_iter()
                    .zip(0..)
                    .filter(|(_, segment)| views.levels.isSelectedForSegment(*segment))
                    .map(|(level, _)| level)
                    .collect();
                self.ivars().filter.borrow_mut().levels = levels;
                self.show();
            });
        }

        #[unsafe(method(ideProblemsSource:))]
        fn source_changed(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let Some(views) = self.ivars().views.get() else { return };
                let chosen = usize::try_from(views.sources.indexOfSelectedItem()).ok();
                let source = chosen
                    .and_then(|index| index.checked_sub(1))
                    .and_then(|index| self.ivars().sources.borrow().get(index).cloned());
                self.ivars().filter.borrow_mut().source = source;
                self.show();
            });
        }
    }
);

impl ProblemsPanel {
    /// The panel of `controller`'s window, which shows `root`.
    pub(super) fn new(controller: &WindowController, root: PathBuf) -> Retained<ProblemsPanel> {
        let mtm = controller.mtm();
        let this = ProblemsPanel::alloc(mtm).set_ivars(PanelIvars {
            controller: Weak::from(controller),
            root,
            views: OnceCell::new(),
            problems: RefCell::default(),
            filter: RefCell::default(),
            groups: RefCell::default(),
            sources: RefCell::default(),
            collapsed: RefCell::default(),
            items: RowItems::default(),
            stale: Cell::new(true),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let panel: Retained<ProblemsPanel> = unsafe { msg_send![super(this), init] };
        let _ = panel.ivars().views.set(build(mtm, &panel));
        panel.show();
        panel
    }

    pub(super) fn root(&self) -> &Path {
        &self.ivars().root
    }

    pub(super) fn page(&self) -> Option<&NSView> {
        self.ivars().views.get().map(|views| &*views.page)
    }

    /// Whether the panel is on screen, where a change shows at once.
    pub(super) fn on_screen(&self) -> bool {
        self.page()
            .is_some_and(|page| page.window().is_some() && !page.isHiddenOrHasHiddenAncestor())
    }

    pub(super) fn mark_stale(&self) {
        self.ivars().stale.set(true);
    }

    pub(super) fn is_stale(&self) -> bool {
        self.ivars().stale.get()
    }

    /// Shows `problems` in place of what the panel listed.
    pub(super) fn set_problems(&self, problems: Problems) {
        self.ivars().stale.set(false);
        if *self.ivars().problems.borrow() == problems {
            return;
        }
        *self.ivars().problems.borrow_mut() = problems;
        self.fill_sources();
        self.show();
    }

    /// Lists the sources that report anything, keeping the chosen one while it still does.
    fn fill_sources(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        let sources = self.ivars().problems.borrow().sources();
        let mut filter = self.ivars().filter.borrow_mut();
        if filter.source.as_ref().is_some_and(|chosen| !sources.contains(chosen)) {
            filter.source = None;
        }
        views.sources.removeAllItems();
        views.sources.addItemWithTitle(&ns(t("Alle Quellen")));
        for source in &sources {
            views.sources.addItemWithTitle(&ns(&rows::source_name(source)));
        }
        let chosen = filter
            .source
            .as_ref()
            .and_then(|chosen| sources.iter().position(|source| source == chosen))
            .map_or(0, |index| index + 1);
        views.sources.selectItemAtIndex(isize::try_from(chosen).unwrap_or(0));
        views.sources.setEnabled(sources.len() > 1);
        *self.ivars().sources.borrow_mut() = sources;
    }

    /// Groups the problems through the filter and reads the list anew.
    fn show(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        let problems = self.ivars().problems.borrow();
        let filter = self.ivars().filter.borrow().clone();
        let counts = problems.counts(&filter);
        for (count, segment) in counts.iter().zip(0..) {
            views.levels.setLabel_forSegment(&ns(&count.to_string()), segment);
        }
        let groups = problems.groups(&self.ivars().root, &filter);
        views.none.setHidden(!problems.is_empty());
        views.hidden.setHidden(problems.is_empty() || !groups.is_empty());
        views.scroll.setHidden(groups.is_empty());
        drop(problems);
        let live: BTreeSet<Row> = groups
            .iter()
            .flat_map(|group| {
                std::iter::once(Row::File(group.path.clone())).chain(
                    group
                        .problems
                        .iter()
                        .map(|problem| Row::Problem(group.path.clone(), problem.clone())),
                )
            })
            .collect();
        *self.ivars().groups.borrow_mut() = groups;
        views.outline.reloadData();
        self.ivars().items.keep(|row| live.contains(row));
        self.open_files(&views.outline);
    }

    /// Opens the files' rows the user did not close.
    fn open_files(&self, outline: &NSOutlineView) {
        let paths: Vec<PathBuf> = self.ivars().groups.borrow().iter().map(|g| g.path.clone()).collect();
        let collapsed = self.ivars().collapsed.borrow().clone();
        for path in paths.into_iter().filter(|path| !collapsed.contains(path)) {
            if let Some(item) = self.ivars().items.get(&Row::File(path)) {
                // SAFETY: The item is one the data source hands out, kept alive in `items`.
                unsafe { outline.expandItem(Some(&item)) };
            }
        }
    }

    fn children(&self, item: Option<&AnyObject>) -> Vec<Row> {
        let groups = self.ivars().groups.borrow();
        match item.map(RowItems::<Row>::key_of) {
            None => groups.iter().map(|g| Row::File(g.path.clone())).collect(),
            Some(Some(Row::File(path))) => groups
                .iter()
                .find(|g| g.path == path)
                .map(|g| {
                    g.problems
                        .iter()
                        .map(|problem| Row::Problem(path.clone(), problem.clone()))
                        .collect()
                })
                .unwrap_or_default(),
            Some(_) => Vec::new(),
        }
    }

    fn row_view(&self, item: &AnyObject) -> Option<Retained<NSView>> {
        let row = item.downcast_ref::<RowItem>()?.ivars().downcast_ref::<Row>()?;
        match row {
            Row::File(path) => {
                let groups = self.ivars().groups.borrow();
                let group = groups.iter().find(|g| g.path == *path)?;
                Some(rows::file_row(self.mtm(), group))
            }
            Row::Problem(_, problem) => Some(rows::problem_row(self.mtm(), problem)),
        }
    }

    fn folded(&self, notification: &NSNotification, collapsed: bool) {
        let item = notification
            .userInfo()
            .and_then(|info| info.objectForKey(&ns("NSObject")));
        if let Some(Row::File(path)) = item.and_then(|item| RowItems::<Row>::key_of(&item)) {
            let mut all = self.ivars().collapsed.borrow_mut();
            if collapsed {
                all.insert(path);
            } else {
                all.remove(&path);
            }
        }
    }

    /// Shows the problem of the clicked row in its editor; `focus` also gives the editor the keyboard focus. A double
    /// click on a file opens or closes its row.
    fn open_clicked(&self, focus: bool) {
        let Some(views) = self.ivars().views.get() else { return };
        let row = views.outline.clickedRow();
        let Some(item) = views.outline.itemAtRow(row) else {
            return;
        };
        match RowItems::<Row>::key_of(&item) {
            Some(Row::Problem(path, problem)) => {
                let Some(controller) = self.ivars().controller.load() else {
                    return;
                };
                let column = problem.column.map_or(0, |c| c.saturating_sub(1) as usize);
                let line = problem.line;
                crate::editor::reveal(&*controller, &path, u64::from(line), column..column, focus);
                if problem.source == Source::Terminal && column > 0 {
                    // A terminal counts characters; the editor's columns count UTF-16 units.
                    let shown = path.clone();
                    ide_ui_editor::with_opened(&*controller.clone(), &path, move |editor| {
                        let at = {
                            let document = editor.document();
                            let text = document.text().line(line.saturating_sub(1) as usize);
                            utf16_column(text.as_deref().unwrap_or_default(), column)
                        };
                        if at != column {
                            crate::editor::reveal(&*controller, &shown, u64::from(line), at..at, focus);
                        }
                    });
                }
                if !focus && let Some(window) = views.page.window() {
                    window.makeFirstResponder(Some(&views.outline));
                }
            }
            Some(Row::File(_)) if focus => {
                // SAFETY: The item is the clicked row's, which the data source handed out and `items` keeps alive.
                unsafe {
                    if views.outline.isItemExpanded(Some(&item)) {
                        views.outline.collapseItem(Some(&item));
                    } else {
                        views.outline.expandItem(Some(&item));
                    }
                }
            }
            _ => {}
        }
    }
}

/// The UTF-16 column of the character at `column`, counted from 0, in `line`.
fn utf16_column(line: &str, column: usize) -> usize {
    line.chars().take(column).map(char::len_utf16).sum()
}

fn build(mtm: MainThreadMarker, panel: &ProblemsPanel) -> Views {
    let page = NSView::new(mtm);
    let levels = levels_control(mtm, panel);
    let sources = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(120.0, 22.0)),
        false,
    );
    ui_size::follow_control_size(&sources, NSControlSize::Small);
    ui_size::set_system_font(&sources, ide_ui_common::style::SMALL);
    set_label(&sources, Some(t("Quelle")));
    set_action(&sources, panel, sel!(ideProblemsSource:));
    sources.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
    let bar = NSStackView::new(mtm);
    bar.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    ui_size::follow_spacing(&bar, ide_ui_common::style::space::S);
    ui_size::follow_insets(
        &bar,
        NSEdgeInsets {
            top: 0.0,
            left: 8.0,
            bottom: 0.0,
            right: 8.0,
        },
    );
    bar.addArrangedSubview(&levels);
    bar.addArrangedSubview(&sources);
    let outline: Retained<NSOutlineView> = PanelOutline::new(mtm, Nesting::Indented).into_super();
    let scroll = ide_ui_common::panel::source_list_outline(mtm, &outline, "problem", t("Probleme"));
    ui_size::follow_rows(&outline, ide_ui_common::style::ROW_HEIGHT);
    set_outline_source(&outline, panel);
    set_action(&outline, panel, sel!(ideProblemsRowClicked:));
    set_double_action(&outline, panel, sel!(ideProblemsRowDoubleClicked:));
    outline.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    let none = note(
        mtm,
        "checkmark.circle",
        t("Keine Probleme"),
        t("Fehler und Warnungen der Sprachserver und fehlgeschlagener Befehle im Terminal erscheinen hier."),
    );
    let hidden = note(
        mtm,
        "line.3.horizontal.decrease.circle",
        t("Keine passenden Probleme"),
        t("Der Filter blendet alle Probleme aus."),
    );
    layout(&page, &bar, &scroll, [&none, &hidden]);
    Views {
        page,
        levels,
        sources,
        scroll,
        outline,
        none,
        hidden,
    }
}

/// Three segments that each show or hide one level, with its symbol and count.
fn levels_control(mtm: MainThreadMarker, panel: &ProblemsPanel) -> Retained<NSSegmentedControl> {
    let levels = NSSegmentedControl::new(mtm);
    levels.setSegmentCount(3);
    levels.setTrackingMode(NSSegmentSwitchTracking::SelectAny);
    ui_size::follow_control_size(&levels, NSControlSize::Small);
    ui_size::set_font(&levels, &ide_ui_common::style::small_system());
    for ((level, severity, name), segment) in [
        (Level::Error, Severity::Error, t("Fehler")),
        (Level::Warning, Severity::Warning, t("Warnungen")),
        (Level::Note, Severity::Info, t("Hinweise")),
    ]
    .into_iter()
    .zip(0..)
    {
        debug_assert_eq!(Level::ALL.get(usize::try_from(segment).unwrap_or(0)), Some(&level));
        let (symbol, _, _) = rows::look(severity);
        levels.setImage_forSegment(crate::util::symbol(symbol, name).as_deref(), segment);
        levels.setLabel_forSegment(&ns("0"), segment);
        levels.setToolTip_forSegment(Some(&ns(name)), segment);
        levels.setSelected_forSegment(true, segment);
    }
    set_label(&levels, Some(t("Schweregrade")));
    set_action(&levels, panel, sel!(ideProblemsLevels:));
    levels.setContentCompressionResistancePriority_forOrientation(750.0, NSLayoutConstraintOrientation::Horizontal);
    levels
}

fn note(mtm: MainThreadMarker, symbol: &str, title: &str, detail: &str) -> Retained<NSStackView> {
    empty_state(
        mtm,
        EmptyState {
            symbol,
            title,
            detail,
            width: ide_ui_common::style::EXPLANATION_WIDTH,
            semibold: false,
            button: None,
        },
    )
}

/// The filters at the top, the list below them to the page's bottom, and the notes centred in the list's place.
fn layout(page: &NSView, bar: &NSView, scroll: &NSView, notes: [&NSView; 2]) {
    for view in [bar, scroll].into_iter().chain(notes) {
        page.addSubview(view);
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
    }
    activate([
        bar.topAnchor().constraintEqualToAnchor(&page.topAnchor()),
        bar.leadingAnchor().constraintEqualToAnchor(&page.leadingAnchor()),
        bar.trailingAnchor()
            .constraintLessThanOrEqualToAnchor(&page.trailingAnchor()),
        scroll
            .topAnchor()
            .constraintEqualToAnchor_constant(&bar.bottomAnchor(), 6.0),
        scroll.leadingAnchor().constraintEqualToAnchor(&page.leadingAnchor()),
        scroll.trailingAnchor().constraintEqualToAnchor(&page.trailingAnchor()),
        scroll.bottomAnchor().constraintEqualToAnchor(&page.bottomAnchor()),
    ]);
    for note in notes {
        activate([
            note.centerXAnchor().constraintEqualToAnchor(&page.centerXAnchor()),
            note.centerYAnchor()
                .constraintEqualToAnchor_constant(&page.centerYAnchor(), -40.0),
            note.leadingAnchor()
                .constraintGreaterThanOrEqualToAnchor_constant(&page.leadingAnchor(), 16.0),
            note.trailingAnchor()
                .constraintLessThanOrEqualToAnchor_constant(&page.trailingAnchor(), -16.0),
        ]);
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;

#[cfg(test)]
mod tests {
    use super::utf16_column;

    #[test]
    fn a_terminal_column_of_characters_becomes_utf16_units() {
        assert_eq!(utf16_column("let x = 1;", 4), 4);
        assert_eq!(utf16_column("😀 = ä;", 2), 3, "the emoji takes two units");
        assert_eq!(utf16_column("short", 40), 5, "past the end of the line");
    }
}
