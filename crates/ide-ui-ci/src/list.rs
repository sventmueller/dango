//! The CI panel's list: the outline with its rows as the state has them, reloaded only when they changed and only in
//! view, with the times in their cells kept current.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSEvent, NSOutlineView, NSScrollView, NSView};
use objc2_foundation::{NSObjectProtocol, NSRect};
use splat_i18n::t;

use super::clock;
use super::host::with_panel;
use super::model::{self, Key, Phase};
use super::panel::{CiPanel, RunList};
use super::rows::{self, rules};
use ide_ui_common::panel::{Fold, KeyedTree, TreeOwner};
use ide_ui_common::source::{OutlineRows, OutlineSource};
use ide_ui_common::ui_size;
use ide_ui_common::util::{context_menu, main_after, set_double_action};

/// Return and the keypad's Enter.
const RETURN_KEYS: [u16; 2] = [36, 76];

/// How far AppKit's source list sets its disclosure triangles in past the panel's title.
const OUTDENT: f64 = 6.0;

define_class!(
    // SAFETY: NSOutlineView has no subclassing requirements and `CiOutlineView` does not implement Drop.
    /// Return opens a job's log or folds a run open, as a double click does.
    #[unsafe(super(NSOutlineView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECiOutlineView"]
    pub(crate) struct CiOutlineView;

    unsafe impl NSObjectProtocol for CiOutlineView {}

    impl CiOutlineView {
        /// The disclosure triangle where the panel's title begins, not in the source list's margin.
        /// AppKit makes no disclosure button, whose observers would keep it for good; the row's own chevron stands
        /// where it would be.
        #[unsafe(method(frameOfOutlineCellAtRow:))]
        fn no_outline_cell(&self, _row: isize) -> NSRect {
            NSRect::ZERO
        }

        #[unsafe(method(didAddRowView:forRow:))]
        fn did_add_row_view(&self, row_view: &objc2_app_kit::NSTableRowView, row: isize) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), didAddRowView: row_view, forRow: row] };
            ide_ui_common::util::guarded((), || {
                // SAFETY: This class's own method, with its signature.
                let frame: NSRect = unsafe { msg_send![self, ideDisclosureFrameAtRow: row] };
                ide_ui_common::panel::chevron::place(self, row_view, frame);
            });
        }

        #[unsafe(method(ideDisclosureFrameAtRow:))]
        fn outline_cell_frame(&self, row: isize) -> NSRect {
            // SAFETY: The superclass's implementation, with this method's signature.
            let frame: NSRect = unsafe { msg_send![super(self), frameOfOutlineCellAtRow: row] };
            ide_ui_common::util::guarded(frame, || ide_ui_common::panel::outdent(self, frame, OUTDENT, false))
        }

        /// The rows moved along with the triangle.
        #[unsafe(method(frameOfCellAtColumn:row:))]
        fn cell_frame(&self, column: isize, row: isize) -> NSRect {
            // SAFETY: The superclass's implementation, with this method's signature.
            let frame: NSRect = unsafe { msg_send![super(self), frameOfCellAtColumn: column, row: row] };
            if column != 0 {
                return frame;
            }
            ide_ui_common::util::guarded(frame, || ide_ui_common::panel::outdent(self, frame, OUTDENT, true))
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let handled = ide_ui_common::util::guarded(false, || {
                let Some(panel) = self.panel().filter(|_| RETURN_KEYS.contains(&event.keyCode())) else {
                    return false;
                };
                panel.activate_row(self.selectedRow());
                true
            });
            if !handled {
                // SAFETY: The superclass's implementation, with this method's signature.
                let _: () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }
    }
);

impl CiOutlineView {
    pub(crate) fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<CiOutlineView> {
        // SAFETY: NSOutlineView's designated initializer, called once on the newly allocated object.
        unsafe { msg_send![CiOutlineView::alloc(mtm), initWithFrame: frame] }
    }

    fn panel(&self) -> Option<Retained<CiPanel>> {
        OutlineSource::owner::<CiPanel>(self)
    }
}

impl CiPanel {
    /// The list's outline in its scroll view, with the panel's rows and context menu.
    pub(crate) fn build_list(&self) -> (Retained<NSScrollView>, Retained<NSOutlineView>) {
        let mtm = self.mtm();
        let view = CiOutlineView::new(mtm, ide_ui_common::panel::LIST_FRAME);
        let scroll = ide_ui_common::panel::source_list_outline(mtm, &view, "ci", t("CI-Läufe"));
        // In place of the source list's own row height: the delegate gives each row its height.
        ui_size::follow_row_heights(&view);
        OutlineSource::attach(&view, self, ci_rows());
        set_double_action(&view, self, sel!(ideCiDoubleClicked:));
        context_menu(mtm, &view, self);
        (scroll, view.into_super())
    }

    /// Brings the list in line with what was read: only the times while the rows are the ones it shows.
    pub(crate) fn show_list(&self) {
        if self.list().shown_revision.get() == Some(self.read().revision()) {
            self.show_empty_note();
            self.retime_shown();
        } else {
            self.reload_list();
        }
        self.start_clock();
    }

    /// The page came into view: the list catches up with what changed while it was away.
    pub(crate) fn came_into_view(&self) {
        if self.list().held.catch_up(&self.ui().page) {
            self.reload_list();
        }
        self.retime_shown();
        self.start_clock();
    }

    /// Reloads the list, keeping the selection and what the user opened or closed; out of view it waits.
    fn reload_list(&self) {
        let list = self.list();
        if list.held.holds(&self.ui().page) {
            return;
        }
        let outline = &self.ui().outline;
        let selected = KeyedTree::selected(outline);
        list.shown_revision.set(Some(self.read().revision()));
        list.clock.forget();
        list.tree.reload(outline);
        self.unfold(outline, None);
        list.tree.select(outline, &selected);
        self.show_empty_note();
    }

    fn show_empty_note(&self) {
        let note = model::empty_note(&self.read());
        self.ui().show_empty_list(note.as_deref());
    }

    /// Keeps the times of the rows on screen advancing while the list is in view, unless that runs already.
    fn start_clock(&self) {
        if self.list().clock.begin() {
            self.plan_tick();
        }
    }

    fn plan_tick(&self) {
        let wait = clock::wait(&self.read());
        let id = self.id();
        main_after(wait, move || with_panel(id, CiPanel::tick));
    }

    fn tick(&self) {
        if ide_ui_common::panel::out_of_view(&self.ui().page) || self.read().phase != Phase::Ready {
            self.list().clock.stop();
            return;
        }
        self.retime_shown();
        self.plan_tick();
    }

    /// Brings the times of the rows on screen up to now; the others catch up when they show again.
    fn retime_shown(&self) {
        let clock = &self.list().clock;
        clock.advance();
        let outline = &self.ui().outline;
        let shown = outline.rowsInRect(outline.visibleRect());
        for row in shown.location..shown.location + shown.length {
            let row = row.cast_signed();
            let Some(key) = KeyedTree::key_at(outline, row) else {
                continue;
            };
            if let Some(cell) = outline.viewAtColumn_row_makeIfNecessary(0, row, false) {
                clock.retime(&key, &cell, || rows::texts(&self.read(), &key));
            }
        }
    }
}

impl TreeOwner for CiPanel {
    type Key = Key;

    fn tree(&self) -> &KeyedTree<Key> {
        &self.list().tree
    }

    /// Runs at the top, then GitLab's stages, then jobs, then steps; or the open merge requests or issues.
    fn with_children<R>(&self, parent: Option<&Key>, read: impl FnOnce(&[Key]) -> R) -> R {
        read(self.read().children(parent.copied()))
    }

    /// The cell of `key`'s row, the one built before while the row shows the same, with its times brought up to now.
    fn cell(&self, key: &Key) -> Option<Retained<NSView>> {
        let look = rules::look(&self.read(), key)?;
        let RunList { tree, clock, .. } = self.list();
        let mut built = false;
        let cell = tree.cell(key, &look, || {
            built = true;
            let texts = rows::texts(&self.read(), key)?;
            Some(rows::styled_cell(self.mtm(), &texts))
        })?;
        if built {
            clock.note(*key);
        } else if clock.is_stale(key) {
            clock.retime(key, &cell, || rows::texts(&self.read(), key));
        }
        Some(cell)
    }

    fn fold(&self, key: &Key, place: usize) -> Fold {
        if rules::stands_open(&self.read(), key, place) {
            Fold::Open
        } else {
            Fold::Closed
        }
    }

    /// A row stays as the user leaves it; what it shows opens as its states ask for.
    fn user_toggled(&self, key: Key, open: bool) {
        self.state().chosen.insert(key, open);
        if open {
            self.unfold(&self.ui().outline, Some(&key));
        }
    }
}

/// The rows of the panel's outline, each as tall as its kind.
fn ci_rows() -> OutlineRows<CiPanel> {
    ide_ui_common::panel::tree_rows::<CiPanel>()
        .heights(|_, _, item| rows::height(KeyedTree::<Key>::key_of(item).as_ref()))
}
