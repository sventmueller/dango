use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use ide_core::lane::READS;
use ide_core::settings::{State, remembered};
use ide_process::Supervisor;
use ide_workspaces::windows::{Front, Route, route};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationDelegate, NSApplicationTerminateReply, NSMenu, NSMenuDelegate, NSMenuItem,
    NSMenuItemValidation, NSModalResponseOK, NSOpenPanel,
};
use objc2_foundation::{
    NSArray, NSBundle, NSData, NSDictionary, NSError, NSNotification, NSObjectProtocol, NSString, NSURL,
};

use crate::context::AppContext;
use crate::editor::Answer;
use crate::feedback::Page;
use crate::util::{guarded, item, main_soon, ns, set_target};
use crate::window::{self, WindowController};
use ide_ui_common::disk;
use splat_i18n::t;

/// How long the processes the app started get to end, per step, when it quits.
const QUIT_GRACE: Duration = Duration::from_millis(700);

/// How long a quit waits for the copies of unsaved text to be removed.
const RECOVERY_GRACE: Duration = Duration::from_secs(2);

/// How long a quit waits for what the app wrote down to reach the disk; it ends without it after that.
const WRITE_LIMIT: Duration = Duration::from_secs(5);

/// How long quitting waits for the prompts that did not go out yet, which nothing else keeps.
const PROMPTS_LIMIT: Duration = Duration::from_secs(30);

/// The interface texts in the language macOS picks for the app, as a `.strings` file; empty outside a bundle.
pub(crate) fn localized_strings() -> String {
    NSBundle::mainBundle()
        .pathForResource_ofType(Some(&ns("Localizable")), Some(&ns("strings")))
        .and_then(|p| std::fs::read_to_string(p.to_string()).ok())
        .unwrap_or_default()
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `AppDelegate` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAppDelegate"]
    #[ivars = Rc<AppContext>]
    pub(crate) struct AppDelegate;

    unsafe impl NSObjectProtocol for AppDelegate {}

    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _notification: &NSNotification) {
            guarded((), || {
                let mtm = self.mtm();
                let leitstand = self.context().leitstand().back();
                let back = self.context().back();
                ide_core::settings::on_change(move |_, names| {
                    leitstand.settings_changed(names);
                    let names = names.to_vec();
                    let back = back.clone();
                    crate::util::main_soon(move || {
                        settings_changed(&back, &names);
                        if let Some(mtm) = MainThreadMarker::new() {
                            crate::settings_sync::request(mtm);
                        }
                    });
                });
                self.follow_unwritten_settings();
                let cx = self.context();
                crate::data_watch::start(&cx);
                crate::settings_sync::launched(&cx, mtm);
                let settings = ide_core::settings::Settings::load_user();
                ide_ui_agent::set_text_size(settings.get(&crate::agent_tab::CHAT_FONT_SIZE));
                ide_ui_common::ui_size::set(settings.get(&ide_ui_common::ui_size::INTERFACE_FONT_SIZE));
                crate::terminal::follow_clicks(&cx);
                crate::server_workspaces::load(&cx);
                open_initial_windows(&cx, mtm);
                cx.early_opens().launched.set(true);
                let early = std::mem::take(&mut *cx.early_opens().paths.borrow_mut());
                open_paths(&cx, mtm, early);
                crate::companion::launched(mtm);
                crate::server_link::launched(&cx);
                crate::servers::launched(&cx);
                crate::health::launched(&cx);
                let traffic = ide_core::logs_dir().join(ide_claude::record::FOLDER);
                let _ = ide_core::lane::UPKEEP.try_run(move || ide_claude::record::prune(&traffic));
                // Loading Sparkle takes longer than the first frame may wait.
                crate::util::after_frame(move || crate::updates::start(mtm));
                #[cfg(feature = "dictation")]
                ide_ui_dictation::launched();
                #[cfg(feature = "selftest")]
                crate::selftest::after_launch(mtm);
            });
        }

        #[unsafe(method(applicationShouldTerminate:))]
        fn should_terminate(&self, _app: &NSApplication) -> NSApplicationTerminateReply {
            guarded(NSApplicationTerminateReply::TerminateNow, || {
                let cx = self.context();
                if !crate::quit::agents_may_stop(&cx, self.mtm()) {
                    return NSApplicationTerminateReply::TerminateCancel;
                }
                match crate::editor::confirm_quit(self.mtm(), &quit_again(&cx)) {
                    Answer::Yes => quit(&cx),
                    Answer::No => NSApplicationTerminateReply::TerminateCancel,
                    Answer::Later => NSApplicationTerminateReply::TerminateLater,
                }
            })
        }

        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn should_reopen(&self, _app: &NSApplication, visible: bool) -> bool {
            guarded(true, || {
                let cx = self.context();
                if crate::session::is_quitting(&cx) {
                    return false;
                }
                if !visible {
                    WindowController::open(&cx, self.mtm(), None);
                }
                true
            })
        }

        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _app: &NSApplication, urls: &NSArray<NSURL>) {
            guarded((), || {
                if urls.iter().any(|url| is_server_settings(&url)) {
                    ide_ui_settings::show_server(self.context().settings(), self.mtm());
                    return;
                }
                let paths: Vec<PathBuf> = urls
                    .iter()
                    .filter_map(|url| url.path())
                    .map(|path| PathBuf::from(path.to_string()))
                    .collect();
                let cx = self.context();
                // A Dock click or `open` right after ⌘Q reaches the instance that still writes, which would show a
                // window only to take it away with it.
                if crate::session::is_quitting(&cx) {
                    return;
                }
                // macOS hands over what a launch opens before the launch is done; the session comes back first.
                if !cx.early_opens().launched.get() {
                    cx.early_opens().paths.borrow_mut().extend(paths);
                    return;
                }
                open_paths(&cx, self.mtm(), paths);
            });
        }

        #[unsafe(method(application:didRegisterForRemoteNotificationsWithDeviceToken:))]
        fn registered_for_pushes(&self, _app: &NSApplication, _token: &NSData) {
            ide_ui_companion::latency("registered for pushes");
        }

        #[unsafe(method(application:didFailToRegisterForRemoteNotificationsWithError:))]
        fn failed_to_register_for_pushes(&self, _app: &NSApplication, error: &NSError) {
            guarded((), || {
                ide_ui_companion::latency(&format!("push registration failed {}", error.localizedDescription()));
                ide_core::diag::report("registering for the iPhone's pushes", error.localizedDescription());
            });
        }

        #[unsafe(method(application:didReceiveRemoteNotification:))]
        fn received_push(&self, _app: &NSApplication, user_info: &NSDictionary<NSString, AnyObject>) {
            guarded((), || ide_ui_companion::received_push(user_info));
        }

        #[unsafe(method(applicationSupportsSecureRestorableState:))]
        fn supports_secure_restorable_state(&self, _app: &NSApplication) -> bool {
            true
        }
    }

    unsafe impl NSMenuDelegate for AppDelegate {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            guarded((), || {
                if crate::menu::own_merge(menu) {
                    return;
                }
                let terminal = crate::terminal::show_shortcuts(&self.context(), menu, true);
                if !crate::menu::hide_tab_bar_toggle(menu) && !terminal {
                    fill_recent_menu(self, menu);
                }
            });
        }

        #[unsafe(method(menuDidClose:))]
        fn menu_did_close(&self, menu: &NSMenu) {
            guarded((), || {
                crate::terminal::show_shortcuts(&self.context(), menu, false);
            });
        }
    }

    unsafe impl NSMenuItemValidation for AppDelegate {
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            guarded(true, || {
                crate::terminal::tick_secure_entry(item);
                let closes = [sel!(ideCloseTab:), sel!(ideCloseWindow:)];
                !item.action().is_some_and(|action| closes.contains(&action))
                    || window::closable_key_window(self.mtm()).is_some()
            })
        }
    }

    impl AppDelegate {
        #[unsafe(method(ideSecureKeyboardEntry:))]
        fn secure_keyboard_entry(&self, _sender: Option<&AnyObject>) {
            guarded((), crate::terminal::toggle_secure_entry);
        }

        #[unsafe(method(ideShowAbout:))]
        fn show_about(&self, _sender: Option<&AnyObject>) {
            guarded((), || crate::about::show(self.mtm()));
        }

        #[unsafe(method(ideReportProblem:))]
        fn report_problem(&self, _sender: Option<&AnyObject>) {
            guarded((), || crate::feedback::open(&self.context(), Page::Problem));
        }

        #[unsafe(method(ideSuggestFeature:))]
        fn suggest_feature(&self, _sender: Option<&AnyObject>) {
            guarded((), || crate::feedback::open(&self.context(), Page::Idea));
        }

        #[unsafe(method(ideOpenRepository:))]
        fn open_repository(&self, _sender: Option<&AnyObject>) {
            guarded((), || crate::feedback::open(&self.context(), Page::Repository));
        }

        #[unsafe(method(ideOpenFolder:))]
        fn open_folder(&self, _sender: Option<&AnyObject>) {
            guarded((), || ask_for_folder(&self.context(), self.mtm()));
        }

        #[unsafe(method(ideAddServer:))]
        fn add_server(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let cx = self.context();
                let front = window::frontmost_in(&cx, self.mtm())
                    .unwrap_or_else(|| WindowController::open(&cx, self.mtm(), None));
                crate::servers::ask_to_add(&front);
            });
        }

        #[unsafe(method(ideOpenRemoteFolder:))]
        fn open_remote_folder(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let cx = self.context();
                let front = window::frontmost_in(&cx, self.mtm())
                    .unwrap_or_else(|| WindowController::open(&cx, self.mtm(), None));
                window::workspaces::ask_for_machine(&front);
            });
        }

        #[unsafe(method(ideNewWindow:))]
        fn new_window(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                WindowController::open(&self.context(), self.mtm(), None);
            });
        }

        #[unsafe(method(ideOpenRecent:))]
        fn open_recent(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let Some(item) = sender.and_then(|s| s.downcast_ref::<NSMenuItem>()) else { return };
                let Some(path) = item.representedObject().and_then(|o| o.downcast::<NSString>().ok()) else {
                    return;
                };
                open_project(&self.context(), self.mtm(), PathBuf::from(path.to_string()));
            });
        }

        #[unsafe(method(ideClearRecent:))]
        fn clear_recent(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let cleared = State::load_user().set(&remembered::RECENT_PROJECTS, &Vec::<PathBuf>::new());
                ide_ui_common::unsaved::kept("clearing the recent folders", cleared);
            });
        }

        #[unsafe(method(ideInstallCommand:))]
        fn install_command(&self, _sender: Option<&AnyObject>) {
            guarded((), || crate::command_line::install(self.mtm()));
        }

        /// Reached when no folder's window is the main one, as while the settings are.
        #[unsafe(method(ideCloseTab:))]
        fn close_tab(&self, _sender: Option<&AnyObject>) {
            guarded((), || close_key_window(self.mtm()));
        }

        #[unsafe(method(ideCloseWindow:))]
        fn close_window(&self, _sender: Option<&AnyObject>) {
            guarded((), || close_key_window(self.mtm()));
        }

        #[unsafe(method(ideShowSettings:))]
        fn show_settings(&self, _sender: Option<&AnyObject>) {
            guarded((), || ide_ui_settings::show(self.context().settings(), self.mtm()));
        }
    }
);

fn close_key_window(mtm: MainThreadMarker) {
    if let Some(key) = window::closable_key_window(mtm) {
        key.performClose(None);
    }
}

impl AppDelegate {
    /// Tells the user when changed settings did not reach the disk after all, and shows what is stored again (E508).
    fn follow_unwritten_settings(&self) {
        let back = self.context().back();
        ide_core::settings::on_unwritten(move |path, names, error| {
            if path.file_name().is_none_or(|name| name != "settings.json") {
                return;
            }
            ide_ui_common::unsaved::warn(error);
            let (back, names) = (back.clone(), names.to_vec());
            crate::util::main_soon(move || {
                settings_changed(&back, &names);
                back.with(|cx| ide_ui_settings::settings_unwritten(cx.settings()));
            });
        });
    }

    pub(crate) fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let context = Rc::new(AppContext::default());
        crate::leitstand::bind(&context, mtm);
        crate::host::AppHost::install(context.back());
        context
            .agent()
            .install_sessions(crate::server_agents::tab_sessions(&context));
        crate::leitstand_ui::Orders::install(context.back());
        crate::host::TerminalHost::install(context.back());
        crate::window::FilesHost::install(context.back());
        crate::preview::PreviewHost::install(context.back());
        crate::editor::EditorHost::install(context.back());
        crate::terminal::keys::watch(&context);
        crate::memory::start(&context);
        let views = context.factory_ui().clone();
        context
            .leitstand()
            .listen(move |root| ide_ui_factory::changed(&views, root));
        let welcome = Rc::downgrade(&context);
        context.leitstand().listen(move |root| {
            if let Some(cx) = welcome.upgrade() {
                crate::window::welcome_orders_changed(&cx, root);
            }
        });
        ide_ui_agent::own_agent::use_secrets(context.secrets().store());
        crate::ci_panel::use_secrets(context.secrets().store());
        crate::remote::RemoteHost::install(&context, context.back(), context.secrets().store());
        let this = Self::alloc(mtm).set_ivars(context);
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    pub(crate) fn context(&self) -> Rc<AppContext> {
        self.ivars().clone()
    }
}

/// Has every part of the app follow the settings called `names`.
fn settings_changed(back: &crate::leitstand::Back, names: &[String]) {
    back.with(|cx| crate::terminal::settings_changed(cx, names));
    if names
        .iter()
        .any(|name| name == ide_ui_settings::keys::HIDDEN_PANELS.declared().name)
    {
        back.with(|cx| crate::window::workspaces::symbols_changed(cx));
    }
    back.with(|cx| crate::editor::settings_changed(cx, names));
    back.with(|cx| ide_ui_settings::settings_changed(cx.settings()));
    interface_size_changed(names);
    crate::agent_tab::settings_changed(names);
    crate::companion::settings_changed(names);
    back.with(|cx| crate::ci_rules::settings_changed(cx, names));
    if names
        .iter()
        .any(|name| name == crate::agent_accounts::ENABLED.declared().name)
    {
        back.with(|cx| crate::window::account_menu::sync_toolbars(cx));
    }
}

/// Takes the interface size from the settings when the settings `names` that changed include it.
pub(crate) fn interface_size_changed(names: &[String]) {
    let key = &ide_ui_common::ui_size::INTERFACE_FONT_SIZE;
    if names.iter().any(|name| name == key.declared().name) {
        ide_ui_common::ui_size::set(ide_core::settings::Settings::load_user().get(key));
    }
}

fn open_initial_windows(cx: &Rc<AppContext>, mtm: MainThreadMarker) {
    if crate::session::restore(cx, mtm) == 0 {
        WindowController::open(cx, mtm, None);
    }
}

/// Ends the app once what runs has stopped and the writes are done, on a thread of its own when one starts.
fn quit(cx: &Rc<AppContext>) -> NSApplicationTerminateReply {
    let mut slow = Slow::default();
    let quit = Quit::begin(cx);
    slow.mark("writing down the session");
    let waiting = ide_ui_common::util::spawn_with("ide-quit", quit, |quit| {
        quit.finish();
        main_soon(|| reply_to_quit(true));
    });
    match waiting {
        Ok(()) => NSApplicationTerminateReply::TerminateLater,
        Err((quit, _)) => {
            quit.finish();
            NSApplicationTerminateReply::TerminateNow
        }
    }
}

/// What a quit that answered `TerminateLater` for the saves the user asked for does once they are written: it asks
/// about what is still unsaved and ends the app, or stays when a save failed or the user cancels.
fn quit_again(cx: &Rc<AppContext>) -> crate::editor::Again {
    let cx = Rc::clone(cx);
    Rc::new(move |written| {
        let Some(mtm) = ide_core::main_thread::marker() else {
            return;
        };
        if !written {
            crate::editor::keep_copies();
            return reply_to_quit(false);
        }
        match crate::editor::confirm_quit(mtm, &quit_again(&cx)) {
            Answer::Yes => {
                if quit(&cx) == NSApplicationTerminateReply::TerminateNow {
                    reply_to_quit(true);
                }
            }
            Answer::No => reply_to_quit(false),
            Answer::Later => {}
        }
    })
}

fn reply_to_quit(quits: bool) {
    if let Some(mtm) = MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).replyToApplicationShouldTerminate(quits);
    }
}

/// What a quit waits for before the app ends, on a thread of its own, so the main thread keeps drawing meanwhile.
struct Quit {
    copies: crate::editor::QuitCopies,
    orders: Box<dyn FnOnce() + Send>,
    /// Answers once the disk lane reached every write queued before the quit; `None` if the lane took no job.
    written: Option<mpsc::Receiver<()>>,
    /// Answers once the record of the windows and the layouts given before the quit are written.
    remembered: mpsc::Receiver<()>,
    prompts: ide_ui_agent::LastWrites,
    /// Whether processes the app started still run.
    stops: bool,
    server: Box<dyn FnOnce() + Send>,
}

impl Quit {
    /// Writes down what the next launch puts back and asks everything that runs to end.
    fn begin(cx: &Rc<AppContext>) -> Quit {
        remember_open_projects(cx);
        let copies = crate::editor::quit();
        // Running orders pause with "app ended" before the supervisor ends their builders and gates (E167).
        let orders = cx.leitstand().quit(&**cx);
        let (done, written) = mpsc::channel();
        let queued = ide_core::lane::DISK.try_run(move || {
            let _ = done.send(());
        });
        Quit {
            copies,
            orders: Box::new(move || orders.wait()),
            written: queued.is_ok().then_some(written),
            remembered: cx.session().all_written(),
            prompts: ide_ui_agent::keep_for_next_start(cx.agent()),
            stops: Supervisor::global().has_managed_processes(),
            server: crate::server_link::ending_with_app(cx),
        }
    }

    /// Waits for the copies, the orders, the processes and the writes, each within its bound.
    fn finish(self) {
        let began = Instant::now();
        let until = began + WRITE_LIMIT;
        let mut slow = Slow::default();
        self.copies.finish(RECOVERY_GRACE);
        slow.mark("recovery copies");
        (self.orders)();
        slow.mark("orders");
        (self.server)();
        slow.mark("server");
        if self.stops {
            // Launched programs end and attached ones are let go before the supervisor ends the adapters; the app
            // quits even if that fails, since macOS waits for the reply.
            ide_core::lane::contained(|| {
                ide_dap::stop_all(QUIT_GRACE);
                Supervisor::global().shutdown(QUIT_GRACE);
            });
            slow.mark("processes");
        }
        if let Some(written) = self.written {
            let _ = written.recv_timeout(until.saturating_duration_since(Instant::now()));
            slow.mark("disk writes");
        }
        let _ = self
            .remembered
            .recv_timeout(until.saturating_duration_since(Instant::now()));
        slow.mark("windows' record");
        while !ide_core::settings::all_written() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        slow.mark("settings");
        if !self.prompts.wait(until, began + PROMPTS_LIMIT) {
            ide_core::diag::report("quit", "prompts that had not gone out were not written in time");
        }
        slow.mark("prompts");
        crate::health::quit();
    }
}

/// The steps of a quit that took longer than a second, for the log.
struct Slow(Instant);

impl Default for Slow {
    fn default() -> Self {
        Slow(Instant::now())
    }
}

impl Slow {
    fn mark(&mut self, step: &str) {
        let took = self.0.elapsed();
        if took > Duration::from_secs(1) {
            ide_core::diag::report("quit", format!("{step} took {took:?}"));
        }
        self.0 = Instant::now();
    }
}

fn remember_open_projects(cx: &AppContext) {
    let open: Vec<PathBuf> = window::open_projects(cx);
    let _ = State::load_user().set(&remembered::OPEN_PROJECTS, &open);
    crate::session::remember(cx);
    crate::session::quitting(cx);
    // Hands the changes the agent panel holds back to the disk lane, which the quit's thread waits for.
    ide_ui_agent::agent_panel::wait_for_writes(Duration::ZERO);
}

/// Shows `folder` in its window if one has it open, else as a workspace of the window in front while workspaces are on
/// (E202) or in place of its folder (E56), else in an empty window or a new one.
pub(crate) fn open_project(cx: &Rc<AppContext>, mtm: MainThreadMarker, folder: PathBuf) {
    open_project_from(cx, folder, window::frontmost(mtm));
}

/// `open_project` with `target` in place of the window in front, such as the window whose welcome tab was clicked.
/// A folder the server does not list yet becomes a workspace there first, and its window opens once it is one (E378).
pub(crate) fn open_project_from(cx: &Rc<AppContext>, folder: PathBuf, target: Option<Retained<WindowController>>) {
    let (back, target) = (cx.back(), target.map(|target| target.id().get()));
    disk::asked(
        &READS,
        "opening a folder",
        move || real_folder(folder),
        move |folder| {
            back.with(|cx| {
                if let (Some(folder), Some(mtm)) = (folder, MainThreadMarker::new()) {
                    open_folder(cx, mtm, folder, target.and_then(|id| cx.windows().get(id)));
                }
            });
        },
    );
}

/// `folder` with its links resolved, if there is one.
fn real_folder(folder: PathBuf) -> Option<PathBuf> {
    ide_core::main_guard::blocking("opening a folder");
    folder.is_dir().then(|| folder.canonicalize().unwrap_or(folder))
}

/// `open_project_from` for `folder`, which is there, its links resolved.
fn open_folder(
    cx: &Rc<AppContext>,
    mtm: MainThreadMarker,
    folder: PathBuf,
    target: Option<Retained<WindowController>>,
) {
    let _ = State::load_user().note_recent(&folder);
    if window::open_projects(cx).contains(&folder) {
        show_project(cx, mtm, folder, target);
        return;
    }
    let listed = folder.clone();
    crate::server_workspaces::ensure(cx, &listed, move |cx| show_project(cx, mtm, folder, target));
}

/// Shows `folder`, a listed workspace's, as `open_project_from` decided.
fn show_project(
    cx: &Rc<AppContext>,
    mtm: MainThreadMarker,
    folder: PathBuf,
    target: Option<Retained<WindowController>>,
) {
    let target = target.filter(|target| !target.is_closed());
    let shown = window::open_projects(cx).contains(&folder);
    let front = match &target {
        None => Front::None,
        Some(target) if target.folder().project().is_none() => Front::Empty,
        Some(target) if target.window().is_some_and(|w| w.attachedSheet().is_some()) => Front::Asking,
        Some(_) => Front::Folder,
    };
    match (route(window::workspaces::enabled(), front, shown), target) {
        (Route::Replace, Some(target)) => target.folder().open_in_place(folder),
        (Route::Join, Some(target)) => {
            window::workspaces::join(&target, folder);
        }
        (Route::Window, _) if front == Front::Asking => {
            WindowController::open_new(cx, mtm, Some(folder))
                .restoring()
                .open_layout();
        }
        _ => {
            WindowController::open(cx, mtm, Some(folder));
        }
    }
}

/// What macOS handed over to open before the launch was done, opened once the session is back.
#[derive(Default)]
pub(crate) struct EarlyOpens {
    launched: Cell<bool>,
    paths: RefCell<Vec<PathBuf>>,
}

/// What the app was handed to open, as the disk knows it.
enum Handed {
    /// A file, and the folder its window opens unless one shows it: its repository's or, outside one, its own.
    File { file: PathBuf, folder: PathBuf },
    /// A folder, or nothing that is there.
    Folder(PathBuf),
}

impl Handed {
    fn of(path: PathBuf) -> Handed {
        ide_core::main_guard::blocking("looking at what the app was handed");
        if !path.is_file() {
            return Handed::Folder(path);
        }
        let file = path.canonicalize().unwrap_or(path);
        let home = ide_core::paths::home();
        let folder = splat_git::find(&file)
            .map(|repository| repository.work_tree().to_path_buf())
            .filter(|root| *root != home)
            .or_else(|| file.parent().map(std::path::Path::to_path_buf))
            .unwrap_or(home);
        Handed::File { file, folder }
    }
}

/// Opens `paths` handed to the app: a file where its folder shows or in a window of its own, the first folder in place
/// of the one in front and the others in windows of their own.
fn open_paths(cx: &Rc<AppContext>, mtm: MainThreadMarker, paths: Vec<PathBuf>) {
    if paths.is_empty() {
        return;
    }
    let (back, front) = (cx.back(), window::frontmost(mtm).map(|front| front.id().get()));
    let look = move || paths.into_iter().map(Handed::of).collect();
    disk::asked(
        &READS,
        "opening what the app was handed",
        look,
        move |handed: Vec<Handed>| {
            back.with(|cx| {
                let Some(mtm) = MainThreadMarker::new() else { return };
                let mut target = front.and_then(|id| cx.windows().get(id));
                for handed in handed {
                    match handed {
                        Handed::File { file, folder } => open_file_from(cx, mtm, file, folder),
                        Handed::Folder(path) => open_project_from(cx, path, target.take()),
                    }
                }
            });
        },
    );
}

/// Opens the file `file` handed to the app, as by Finder or `open`: in the window whose folder holds it, else in a new
/// window of `folder`.
fn open_file_from(cx: &Rc<AppContext>, mtm: MainThreadMarker, file: PathBuf, folder: PathBuf) {
    let shown = cx.windows().find(|w| {
        let shown = w.folder().project_root().or_else(|| w.folder().project());
        shown.is_some_and(|root| file.starts_with(root))
    });
    if let Some(controller) = shown {
        controller
            .folder()
            .when_ready(move |controller| show_file(controller, &file));
        return;
    }
    let _ = State::load_user().note_recent(&folder);
    let listed = folder.clone();
    crate::server_workspaces::ensure(cx, &listed, move |cx| {
        WindowController::open(cx, mtm, Some(folder))
            .folder()
            .when_ready(move |controller| show_file(controller, &file));
    });
}

/// Opens `file` in `controller` and gives it the keyboard.
fn show_file(controller: &WindowController, file: &std::path::Path) {
    controller.tabs().open_file(file);
    controller.bring_to_front();
    // A file opened at launch may be a restored tab whose editor comes later; typing goes to it once it is there.
    crate::editor::with_opened(controller, file, |view| {
        if let Some(window) = view.window() {
            window.makeFirstResponder(Some(view));
        }
    });
}

/// Lets the user pick a folder in an open panel and opens it.
fn ask_for_folder(cx: &Rc<AppContext>, mtm: MainThreadMarker) {
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseDirectories(true);
    panel.setCanChooseFiles(false);
    panel.setAllowsMultipleSelection(false);
    panel.setPrompt(Some(&ns(t("Öffnen"))));
    if panel.runModal() != NSModalResponseOK {
        return;
    }
    if let Some(path) = panel.URL().and_then(|url| url.path()) {
        open_project(cx, mtm, PathBuf::from(path.to_string()));
    }
}

/// The recent folders, latest first, then the item that clears them.
fn fill_recent_menu(delegate: &AppDelegate, menu: &NSMenu) {
    let mtm = delegate.mtm();
    menu.removeAllItems();
    let recent = State::load_user().get(&remembered::RECENT_PROJECTS);
    let clear = item(mtm, t("Liste löschen"), Some(sel!(ideClearRecent:)), "");
    clear.setEnabled(!recent.is_empty());
    ide_ui_common::recent::add_folders(mtm, menu, recent, sel!(ideOpenRecent:), delegate);
    set_target(&clear, delegate);
    menu.addItem(&clear);
}

pub(crate) use ide_ui_common::panel::display_path;

/// Whether `url` is the server app's way to open the settings at the server page: `<scheme>://settings/server`, where a
/// debug build's scheme carries its variant.
fn is_server_settings(url: &NSURL) -> bool {
    let scheme = url.scheme().map(|scheme| scheme.to_string()).unwrap_or_default();
    let host = url.host().map(|host| host.to_string());
    scheme.starts_with(&ide_core::identity::identity().url_scheme)
        && host.as_deref() == Some("settings")
        && url.path().is_some_and(|path| path.to_string() == "/server")
}
