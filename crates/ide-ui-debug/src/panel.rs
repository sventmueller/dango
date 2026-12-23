//! The debugger of one window: its model, the views of the panel and the inspector, and the AppKit callbacks of both
//! lists, which hand their events to the model (E98); `controller.rs` carries out what it returns.

use std::cell::{OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSControl, NSControlTextEditingDelegate, NSMenu, NSMenuDelegate, NSOutlineView, NSOutlineViewDataSource,
    NSOutlineViewDelegate, NSTableColumn, NSTextField, NSTextFieldDelegate, NSTextView, NSView,
};
use objc2_foundation::{NSNotification, NSObjectProtocol};

use super::configurations::Configurations;
use super::consoles::Consoles;
use super::lists::{List, Lists, RowKey, row_key};
use super::model::Model;
use super::model::rows::Key;
use super::model::variables::Row;
use super::redraw::Redraw;
use super::running::Running;
use super::sheets::Picking;
use super::start::Start;
use super::ui::Ui;
use ide_ui_common::panel::RowItem;
use ide_ui_common::registry::WorkspacePart;
use ide_ui_common::ui_size;
use ide_ui_common::util::guarded;
use ide_ui_common::{
    workbench::{Inspector, Panels},
    workspace_host::Workspace,
};

pub struct PanelIvars {
    id: u64,
    window: Workspace,
    root: PathBuf,
    ui: OnceCell<Ui>,
    model: RefCell<Model>,
    pub(crate) lists: Lists,
    pub(crate) redraw: Redraw,
    pub(crate) running: Running,
    start: Start,
    pub(crate) consoles: Consoles,
    pub(crate) configurations: Configurations,
    pub(crate) picking: Picking,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `DebugPanel` does not implement Drop.
    /// The debugger panel of one window, the data source and delegate of its lists and the inspector's.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEDebugPanel"]
    #[ivars = PanelIvars]
    pub struct DebugPanel;

    unsafe impl NSObjectProtocol for DebugPanel {}

    unsafe impl NSOutlineViewDataSource for DebugPanel {
        #[unsafe(method(outlineView:numberOfChildrenOfItem:))]
        fn children_count(&self, view: &NSOutlineView, item: Option<&AnyObject>) -> isize {
            guarded(0, || isize::try_from(self.child_keys(view, item).len()).unwrap_or(0))
        }

        #[unsafe(method_id(outlineView:child:ofItem:))]
        fn child(&self, view: &NSOutlineView, index: isize, item: Option<&AnyObject>) -> Retained<AnyObject> {
            let found = guarded(None, || {
                let children = self.child_keys(view, item);
                let key = children.get(usize::try_from(index).ok()?)?;
                Some(self.item_for(key))
            });
            found.map_or_else(|| objc2_foundation::NSString::new().into(), Into::into)
        }

        #[unsafe(method(outlineView:isItemExpandable:))]
        fn expandable(&self, view: &NSOutlineView, item: &AnyObject) -> bool {
            guarded(false, || {
                let expands = self.expands(view, item);
                self.ivars().lists.told_openable(item, expands);
                expands
            })
        }
    }

    unsafe impl NSControlTextEditingDelegate for DebugPanel {
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn do_command(&self, control: &NSControl, text: &NSTextView, selector: Sel) -> bool {
            guarded(false, || {
                let Some(field) = control.downcast_ref::<NSTextField>() else {
                    return false;
                };
                if selector == sel!(moveUp:) {
                    super::consoles::key(self, field, true)
                } else if selector == sel!(moveDown:) {
                    super::consoles::key(self, field, false)
                } else if selector == sel!(insertTab:) || selector == sel!(complete:) {
                    super::values::console_complete(self, field, text)
                } else {
                    false
                }
            })
        }
    }

    unsafe impl NSTextFieldDelegate for DebugPanel {}

    unsafe impl NSOutlineViewDelegate for DebugPanel {
        #[unsafe(method_id(outlineView:viewForTableColumn:item:))]
        fn view_for(
            &self,
            view: &NSOutlineView,
            _column: Option<&NSTableColumn>,
            item: &AnyObject,
        ) -> Option<Retained<NSView>> {
            guarded(None, || self.row_view(view, item))
        }

        #[unsafe(method(outlineView:heightOfRowByItem:))]
        fn row_height(&self, _view: &NSOutlineView, item: &AnyObject) -> f64 {
            guarded(24.0, || {
                let key = row_key(item);
                ui_size::scaled(if matches!(key, Some(RowKey::Panel(Key::Empty(_)) | RowKey::Inspector(Row::Empty(_)))) {
                    super::ui::NOTE_HEIGHT
                } else if matches!(key, Some(RowKey::Panel(Key::Session(_)))) {
                    super::ui::SESSION_HEIGHT
                } else {
                    24.0
                })
            })
        }

        #[unsafe(method(outlineView:shouldSelectItem:))]
        fn should_select(&self, _view: &NSOutlineView, item: &AnyObject) -> bool {
            guarded(false, || {
                !row_key(item).is_some_and(|key| key.is_section())
            })
        }

        #[unsafe(method(outlineViewSelectionDidChange:))]
        fn selection_changed(&self, notification: &NSNotification) {
            guarded((), || self.selection_changed_in(notification));
        }

        #[unsafe(method(outlineViewItemDidCollapse:))]
        fn did_collapse(&self, notification: &NSNotification) {
            guarded((), || self.note_expansion(notification, false));
        }

        #[unsafe(method(outlineViewItemDidExpand:))]
        fn did_expand(&self, notification: &NSNotification) {
            guarded((), || self.note_expansion(notification, true));
        }
    }

    unsafe impl NSMenuDelegate for DebugPanel {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            guarded((), || self.fill_menu(menu));
        }
    }

    impl DebugPanel {
        #[unsafe(method(ideDebugControl:))]
        fn control_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(command) = super::ui::command_of(sender) {
                    self.run_command(command);
                }
            });
        }

        #[unsafe(method(ideDebugStart:))]
        fn start_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || super::configurations::start_chosen(self));
        }

        #[unsafe(method(ideDebugChoose:))]
        fn choose_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || super::configurations::chosen(self));
        }

        #[unsafe(method(ideDebugFilter:))]
        fn filter_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.filter_switched(sender));
        }

        #[unsafe(method(ideDebugBreakpointSwitch:))]
        fn breakpoint_switch_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.breakpoint_switched(sender));
        }

        #[unsafe(method(ideDebugAddWatch:))]
        fn add_watch_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.watch_typed(sender));
        }

        #[unsafe(method(ideDebugRemoveWatch:))]
        fn remove_watch_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.remove_watch_of(sender));
        }

        #[unsafe(method(ideDebugEditBreakpoint:))]
        fn edit_breakpoint_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.edit_breakpoint_of(sender));
        }

        #[unsafe(method(ideDebugRemoveBreakpoint:))]
        fn remove_breakpoint_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.remove_breakpoint_of(sender));
        }

        #[unsafe(method(ideDebugDoubleClicked:))]
        fn double_clicked(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let row = self.ui().outline.clickedRow();
                self.activate_row(row);
            });
        }

        #[unsafe(method(ideDebugEditValue:))]
        fn edit_value_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || super::values::edit_clicked_value(self));
        }

        #[unsafe(method(ideDebugCompletion:))]
        fn completion_action(&self, sender: Option<&AnyObject>) {
            guarded((), || super::values::completion_chosen(self, sender));
        }

        #[unsafe(method(ideDebugEvaluate:))]
        fn evaluate_action(&self, sender: Option<&AnyObject>) {
            guarded((), || super::consoles::typed(self, sender));
        }

        #[unsafe(method(ideDebugTrust:))]
        fn trust_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || crate::there::Place::of(self).ask_to_allow());
        }
    }
);

/// Runs `f` with the panel `id`, if its window is still open.
pub(crate) fn with_panel(id: u64, f: impl FnOnce(&DebugPanel)) {
    crate::host::state().panels.with(id, f);
}

impl WorkspacePart for DebugPanel {
    fn workspace(&self) -> Option<Workspace> {
        self.controller()
    }

    fn root(&self) -> &Path {
        DebugPanel::root(self)
    }
}

impl DebugPanel {
    /// The debugger of `controller`'s window for the folder `root`, with what the project kept of debugging.
    pub(crate) fn attach(state: &crate::State, controller: &Workspace, root: PathBuf) -> Retained<DebugPanel> {
        let mtm = controller.mtm();
        let panels = &state.panels;
        if let Some(old) = panels.of(*controller) {
            old.end_all();
        }
        panels.detach(*controller);
        let panel = DebugPanel::new(mtm, controller, root, panels.next_id());
        panels.insert(panel.id(), panel.clone());
        controller.set_panel_page(ide_ui_common::workbench::Panel::Debug, &panel.ui().page);
        controller.set_panel_accessory(ide_ui_common::workbench::Panel::Debug, &panel.ui().header);
        controller.set_inspector_content(&panel.ui().inspector.page);
        panel.refresh();
        panel
    }

    fn new(mtm: MainThreadMarker, controller: &Workspace, root: PathBuf, id: u64) -> Retained<DebugPanel> {
        let mut model = Model::new(ide_dap::persisted::load(&root));
        model.fit_filters(ide_dap::Languages::of(&root));
        let ivars = PanelIvars {
            id,
            window: *controller,
            root,
            ui: OnceCell::new(),
            model: RefCell::new(model),
            lists: Lists::default(),
            redraw: Redraw::default(),
            running: Running::default(),
            start: Start::default(),
            consoles: Consoles::default(),
            configurations: Configurations::default(),
            picking: Picking::default(),
        };
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let panel: Retained<DebugPanel> = unsafe { msg_send![super(DebugPanel::alloc(mtm).set_ivars(ivars)), init] };
        let _ = panel.ivars().ui.set(Ui::new(mtm, &panel));
        panel
    }

    pub(crate) fn id(&self) -> u64 {
        self.ivars().id
    }

    /// The languages of the project, which decide the exception filters it offers.
    pub(crate) fn languages(&self) -> ide_dap::Languages {
        ide_dap::Languages::of(self.root())
    }

    pub(crate) fn root(&self) -> &Path {
        &self.ivars().root
    }

    #[expect(
        clippy::expect_used,
        reason = "the view builds its parts when it is made, before anything calls this"
    )]
    pub(crate) fn ui(&self) -> &Ui {
        self.ivars().ui.get().expect("the panel builds its views in `new`")
    }

    /// The panel's model, to change; the lists ask for their rows anew.
    pub(crate) fn model(&self) -> std::cell::RefMut<'_, Model> {
        self.ivars().lists.model_changes();
        self.ivars().model.borrow_mut()
    }

    /// The panel's model, to read.
    pub fn read(&self) -> std::cell::Ref<'_, Model> {
        self.ivars().model.borrow()
    }

    pub(crate) fn controller(&self) -> Option<Workspace> {
        self.ivars().window.is_open().then_some(self.ivars().window)
    }

    /// The start under way, if any, and what starts a session.
    pub(crate) fn starts(&self) -> &Start {
        &self.ivars().start
    }

    /// Whether the views are built; the lists ask their data source already while they are.
    pub(crate) fn is_built(&self) -> bool {
        self.ivars().ui.get().is_some()
    }

    /// Which of the panel's lists `view` is.
    pub(crate) fn list_of(&self, view: &NSOutlineView) -> List {
        let ui = self.ivars().ui.get();
        if ui.is_some_and(|ui| std::ptr::eq(view, &*ui.inspector.outline)) {
            List::Inspector
        } else {
            List::Panel
        }
    }

    /// The rows below `item` in `view`; none while the views are being built.
    fn child_keys(&self, view: &NSOutlineView, item: Option<&AnyObject>) -> Rc<[RowKey]> {
        if !self.is_built() {
            return Rc::from([]);
        }
        self.ivars().lists.below(self.list_of(view), item, || self.read())
    }

    pub(crate) fn expands(&self, view: &NSOutlineView, item: &AnyObject) -> bool {
        row_key(item).is_some_and(|key| key.list() == self.list_of(view) && key.opens(&self.read()))
    }

    /// The object that stands for `key` in its list.
    pub(crate) fn item_for(&self, key: &RowKey) -> Retained<RowItem> {
        self.ivars().lists.tree().item(self.mtm(), key)
    }
}
