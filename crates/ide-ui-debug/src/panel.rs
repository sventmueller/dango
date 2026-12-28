//! The debugger of one window: its model, the views of the panel and the inspector with their two lists (`list`), and
//! the actions of its controls, which hand their events to the model (E98); `controller.rs` carries out what it
//! returns.

use std::cell::{OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSControl, NSControlTextEditingDelegate, NSMenu, NSMenuDelegate, NSTextField, NSTextFieldDelegate, NSTextView,
};
use objc2_foundation::NSObjectProtocol;

use super::agents::Agents;
use super::configurations::Configurations;
use super::consoles::Consoles;
use super::model::Model;
use super::picking::Picking;
use super::redraw::Redraw;
use super::running::Running;
use super::start::Start;
use super::ui::Ui;
use ide_ui_common::registry::{Handle, Registry, WorkspacePart};
use ide_ui_common::util::guarded;
use ide_ui_common::workspace_host::Workspace;

mod list;

pub(crate) use list::{DebugList, Lists, rows};

/// The way back to a window's debugger from an answer that arrives later or on another thread.
pub(crate) type PanelHandle = Handle<Retained<DebugPanel>>;

pub struct PanelIvars {
    handle: PanelHandle,
    window: Workspace,
    root: PathBuf,
    ui: OnceCell<Ui>,
    lists: OnceCell<Lists>,
    model: RefCell<Model>,
    pub(crate) redraw: Redraw,
    pub(crate) running: Running,
    start: Start,
    pub(crate) consoles: Consoles,
    pub(crate) configurations: Configurations,
    pub(crate) picking: Picking<DebugPanel>,
    pub(crate) agents: Agents<DebugPanel>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `DebugPanel` does not implement Drop.
    /// The debugger panel of one window.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEDebugPanel"]
    #[ivars = PanelIvars]
    pub struct DebugPanel;

    unsafe impl NSObjectProtocol for DebugPanel {}

    unsafe impl NSControlTextEditingDelegate for DebugPanel {
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn do_command(&self, control: &NSControl, text: &NSTextView, selector: Sel) -> bool {
            guarded(false, || {
                let Some(field) = control.downcast_ref::<NSTextField>() else {
                    return false;
                };
                if selector == sel!(moveUp:) {
                    self.console_key(field, true)
                } else if selector == sel!(moveDown:) {
                    self.console_key(field, false)
                } else if selector == sel!(insertTab:) || selector == sel!(complete:) {
                    self.console_complete(field, text)
                } else {
                    false
                }
            })
        }
    }

    unsafe impl NSTextFieldDelegate for DebugPanel {}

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
            guarded((), || self.start_chosen());
        }

        #[unsafe(method(ideDebugChoose:))]
        fn choose_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.chosen());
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
            guarded((), || self.edit_clicked_value());
        }

        #[unsafe(method(ideDebugCompletion:))]
        fn completion_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.completion_chosen(sender));
        }

        #[unsafe(method(ideDebugEvaluate:))]
        fn evaluate_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.console_typed(sender));
        }

        #[unsafe(method(ideDebugTrust:))]
        fn trust_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.ask_to_allow());
        }
    }
);

impl WorkspacePart for DebugPanel {
    fn workspace(&self) -> Option<Workspace> {
        self.controller()
    }

    fn root(&self) -> &Path {
        DebugPanel::root(self)
    }
}

impl DebugPanel {
    /// The debugger of `controller` for the folder `root`, one of `panels` from now on.
    pub(crate) fn new(
        mtm: MainThreadMarker,
        panels: &Rc<Registry<Retained<DebugPanel>>>,
        controller: &Workspace,
        root: PathBuf,
    ) -> Retained<DebugPanel> {
        let mut model = Model::new(ide_dap::persisted::load(&root));
        model.fit_filters(ide_dap::Languages::of(&root));
        let ivars = PanelIvars {
            handle: Handle::new(panels, panels.next_id(), mtm),
            window: *controller,
            root,
            ui: OnceCell::new(),
            lists: OnceCell::new(),
            model: RefCell::new(model),
            redraw: Redraw::default(),
            running: Running::default(),
            start: Start::default(),
            consoles: Consoles::default(),
            configurations: Configurations::default(),
            picking: Picking::default(),
            agents: Agents::default(),
        };
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let panel: Retained<DebugPanel> = unsafe { msg_send![super(DebugPanel::alloc(mtm).set_ivars(ivars)), init] };
        let (ui, lists) = panel.build_ui(mtm);
        let _ = panel.ivars().ui.set(ui);
        let _ = panel.ivars().lists.set(lists);
        panels.insert(panel.handle().id(), panel.clone());
        panel
    }

    pub(crate) fn handle(&self) -> PanelHandle {
        self.ivars().handle.clone()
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

    /// What both lists show.
    #[expect(clippy::expect_used, reason = "as in `ui`")]
    pub(crate) fn lists(&self) -> &Lists {
        self.ivars().lists.get().expect("the panel builds its lists in `new`")
    }

    /// The panel's model, to change; the lists ask for their rows anew.
    pub(crate) fn model(&self) -> std::cell::RefMut<'_, Model> {
        for list in self.lists().both() {
            list.model_changes();
        }
        self.ivars().model.borrow_mut()
    }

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
}
