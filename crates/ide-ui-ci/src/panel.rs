//! The CI panel of one window: what it read, when it reads again, and the AppKit callbacks of its views.

use std::cell::{Cell, OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_ci::State as RunState;
use ide_ui_common::workspace_host::{Trust, Workspace, WorkspaceId};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSMenu, NSMenuDelegate, NSView};
use objc2_foundation::{NSObjectProtocol, NSPoint};

use super::clock::Clock;
use super::log_tab::LogTab;
use super::model::{Key, PanelState, Tab};
use super::sign_in::SignIn;
use super::ui::Ui;
use ide_ui_common::panel::{HeldReload, KeyedTree};
use ide_ui_common::reading::Reading;
use ide_ui_common::registry::{Handle, Registry, Serial, WorkspacePart};
use ide_ui_common::util::guarded;

/// What a read of the service is of: whether the panel may read at all, and the server its git runs on, none for this
/// Mac.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Source {
    pub(crate) allowed: bool,
    pub(crate) server: Option<String>,
}

/// What the panel keeps of its list beside the state's rows.
#[derive(Default)]
pub(crate) struct RunList {
    pub(crate) tree: KeyedTree<Key>,
    pub(crate) held: HeldReload,
    /// The revision of the rows the list last reloaded with.
    pub(crate) shown_revision: Cell<Option<u64>>,
    pub(crate) clock: Clock,
}

/// The CI panels and log tabs of every window.
#[derive(Default)]
pub struct State {
    pub(crate) panels: Rc<Registry<Retained<CiPanel>>>,
    pub(crate) log_tabs: Rc<Registry<Weak<LogTab>>>,
    /// What the self-test would have opened in the browser or put on the pasteboard, which belong to the user.
    #[cfg(feature = "selftest")]
    pub(crate) noted: RefCell<Vec<String>>,
    pub(crate) logins: Serial,
}

/// The way back to a window's CI panel from an answer that arrives later or on another thread.
pub(crate) type PanelHandle = Handle<Retained<CiPanel>>;

pub(crate) struct PanelIvars {
    handle: PanelHandle,
    app: std::rc::Weak<State>,
    window: WorkspaceId,
    root: PathBuf,
    /// The remote workspace whose copy `root` is; its service is read with git on its server.
    remote: Option<Rc<ide_ui_remote::Remote>>,
    ui: OnceCell<Ui>,
    state: RefCell<PanelState>,
    pub(crate) reading: RefCell<Reading<Source>>,
    list: RunList,
    sign_in: SignIn,
    /// Whether the panel reads nothing until it shows, as its symbol is hidden and the state of the runs, which its
    /// tooltip names, is seen nowhere else.
    pub(crate) idle: Cell<bool>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `CiPanel` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECiPanel"]
    #[ivars = PanelIvars]
    pub(crate) struct CiPanel;

    unsafe impl NSObjectProtocol for CiPanel {}

    unsafe impl NSMenuDelegate for CiPanel {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            guarded((), || self.fill_menu(menu));
        }
    }

    impl CiPanel {
        #[unsafe(method(ideCiRefresh:))]
        fn refresh_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.refresh(true));
        }

        #[unsafe(method(ideCiRerun:))]
        fn rerun_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.rerun(self.run_for(sender, RunState::Failed)));
        }

        #[unsafe(method(ideCiRerunAll:))]
        fn rerun_all_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.rerun_all(self.run_for(sender, RunState::Neutral)));
        }

        #[unsafe(method(ideCiRetryJob:))]
        fn retry_job_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.retry_job(self.job_for(sender)));
        }

        #[unsafe(method(ideCiStartJob:))]
        fn start_job_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.start_job(self.job_for(sender)));
        }

        #[unsafe(method(ideCiStartRun:))]
        fn start_run_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.start_run());
        }

        #[unsafe(method(ideCiNewItem:))]
        fn new_item_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.new_item());
        }

        #[unsafe(method(ideCiTakeAsOrder:))]
        fn take_as_order_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.take_as_order(sender));
        }

        #[unsafe(method(ideCiCopyLink:))]
        fn copy_link_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.copy_link(sender));
        }

        #[unsafe(method(ideCiTab:))]
        fn tab_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let segment = sender
                    .and_then(|s| s.downcast_ref::<objc2_app_kit::NSSegmentedControl>())
                    .map_or(0, objc2_app_kit::NSSegmentedControl::selectedSegment);
                let tab = usize::try_from(segment).ok().and_then(|i| Tab::ALL.get(i).copied());
                self.choose_tab(tab.unwrap_or_default());
            });
        }

        #[unsafe(method(ideCiCancel:))]
        fn cancel_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.cancel(self.run_for(sender, RunState::Running)));
        }

        #[unsafe(method(ideCiOpenLog:))]
        fn open_log_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.open_log(self.job_for(sender)));
        }

        #[unsafe(method(ideCiSendToAgent:))]
        fn agent_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.send_to_agent(self.job_for(sender)));
        }

        #[unsafe(method(ideCiOpenWeb:))]
        fn web_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.open_web(sender));
        }

        #[unsafe(method(ideCiDoubleClicked:))]
        fn double_clicked(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let row = self.ui().outline.clickedRow();
                self.activate_row(row);
            });
        }

        #[unsafe(method(ideCiAccount:))]
        fn account_action(&self, sender: Option<&NSView>) {
            guarded((), || {
                if let Some(view) = sender {
                    let below = NSPoint::new(0.0, view.frame().size.height + 4.0);
                    self.account_menu()
                        .popUpMenuPositioningItem_atLocation_inView(None, below, Some(view));
                }
            });
        }

        #[unsafe(method(ideCiSignIn:))]
        fn sign_in_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.sign_in());
        }

        #[unsafe(method(ideCiBrowserLogin:))]
        fn browser_login_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.browser_login());
        }

        #[unsafe(method(ideCiCancelLogin:))]
        fn cancel_login_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.cancel_login());
        }

        #[unsafe(method(ideCiOpenSettings:))]
        fn open_settings_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open_settings());
        }

        #[unsafe(method(ideCiSignOut:))]
        fn sign_out_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.sign_out());
        }

        #[unsafe(method(ideCiTrust:))]
        fn trust_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(window) = self.workspace() {
                    window.ask_trust_again();
                }
            });
        }

        #[unsafe(method(ideCiDismissProblem:))]
        fn dismiss_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.set_problem(None));
        }
    }
);

impl WorkspacePart for CiPanel {
    fn workspace(&self) -> Option<Workspace> {
        CiPanel::workspace(self)
    }

    fn root(&self) -> &Path {
        CiPanel::root(self)
    }
}

impl CiPanel {
    pub(super) fn new(
        mtm: MainThreadMarker,
        app: &Rc<State>,
        window: WorkspaceId,
        root: PathBuf,
        remote: Option<Rc<ide_ui_remote::Remote>>,
    ) -> Retained<CiPanel> {
        let ivars = PanelIvars {
            handle: Handle::new(&app.panels, app.panels.next_id(), mtm),
            app: Rc::downgrade(app),
            window,
            root,
            remote,
            ui: OnceCell::new(),
            state: RefCell::new(PanelState::new()),
            reading: RefCell::default(),
            list: RunList::default(),
            sign_in: SignIn::default(),
            idle: Cell::new(false),
        };
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let panel: Retained<CiPanel> = unsafe { msg_send![super(CiPanel::alloc(mtm).set_ivars(ivars)), init] };
        let (scroll, outline) = panel.build_list();
        let _ = panel.ivars().ui.set(Ui::new(mtm, &panel, &scroll, outline));
        panel
    }

    pub(crate) fn handle(&self) -> PanelHandle {
        self.ivars().handle.clone()
    }

    /// The panels and log tabs of every window, while the app runs.
    pub(crate) fn app(&self) -> Option<Rc<State>> {
        self.ivars().app.upgrade()
    }

    pub(crate) fn root(&self) -> &Path {
        &self.ivars().root
    }

    pub(crate) fn account_menu(&self) -> Retained<NSMenu> {
        self.ui()
            .account_menu(self, &self.read(), self.sign_in_waiting().is_waiting())
    }

    #[expect(
        clippy::expect_used,
        reason = "the view builds its parts when it is made, before anything calls this"
    )]
    pub(crate) fn ui(&self) -> &Ui {
        self.ivars().ui.get().expect("the panel builds its views in `new`")
    }

    pub(crate) fn state(&self) -> std::cell::RefMut<'_, PanelState> {
        self.ivars().state.borrow_mut()
    }

    pub(crate) fn read(&self) -> std::cell::Ref<'_, PanelState> {
        self.ivars().state.borrow()
    }

    /// The panel's window while it is open.
    pub(crate) fn workspace(&self) -> Option<Workspace> {
        Workspace::open(self.ivars().window)
    }

    pub(crate) fn remote(&self) -> Option<&Rc<ide_ui_remote::Remote>> {
        self.ivars().remote.as_ref()
    }

    pub(crate) fn list(&self) -> &RunList {
        &self.ivars().list
    }

    /// The sign-in through the browser, while one waits.
    pub(crate) fn sign_in_waiting(&self) -> &SignIn {
        &self.ivars().sign_in
    }
}
