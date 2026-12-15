//! The app as the `ide-ui-*` crates see it: each crate's `Host`, answered from the app context (E99).

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use ide_ui_common::workbench::{self, Panel, window_of, workspace_of};
use ide_ui_common::workspace_host::{self, AgentStatus, TabId, TabKind, WindowId, WorkspaceId};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{NSColor, NSView, NSWindow};

use crate::window::WindowController;

mod companion;
mod leitstand;

pub(crate) use leitstand::LeitstandServices;

/// The running app, as the crates' hooks reach it: it holds the way back to the app context, so the hooks look
/// nothing up (E143).
pub(crate) struct AppHost(crate::leitstand::Back);

impl AppHost {
    /// Installs the host of the UI crates once the app context exists, before any window opens.
    pub(crate) fn install(back: crate::leitstand::Back) {
        let host: &'static AppHost = Box::leak(Box::new(AppHost(back)));
        workspace_host::install(host);
        workbench::install(host);
        ide_ui_debug::install(host);
        ide_ui_export::install(host);
        ide_ui_git::install(host);
        ide_ui_activity::install(host);
        ide_ui_agent::install(host);
        ide_ui_browser::install(host);
        ide_ui_lsp::install(host);
        ide_ui_settings::install(host);
        ide_ui_tests::install(host);
        ide_ui_containers::install(host);
        ide_ui_ci::install(host);
        ide_ui_companion::install(host);
        #[cfg(feature = "dictation")]
        ide_ui_dictation::install(host);
    }

    #[expect(
        clippy::expect_used,
        reason = "the app delegate exists from launch on, before anything asks for the app context"
    )]
    pub(crate) fn context(&self) -> Rc<crate::context::AppContext> {
        self.try_context()
            .expect("the app delegate exists before anything asks for the app context")
    }

    pub(crate) fn try_context(&self) -> Option<Rc<crate::context::AppContext>> {
        self.0.with(Rc::clone)
    }

    /// The window controller of `workspace`, as [`window`] finds it.
    pub(crate) fn window(&self, workspace: WorkspaceId) -> Option<Retained<WindowController>> {
        self.0.with(|cx| cx.windows().get(window_of(workspace).get())).flatten()
    }
}

impl ide_ui_export::Host for AppHost {
    fn state(&self) -> Rc<ide_ui_export::State> {
        self.context().exports().clone()
    }
}

/// The terminal views' host (E99, E199): it holds the way back to the app context, so the views look nothing up
/// (E143).
pub(crate) struct TerminalHost(crate::leitstand::Back);

impl TerminalHost {
    /// Installs the terminal views' host once the app context exists, before any window opens.
    pub(crate) fn install(back: crate::leitstand::Back) {
        ide_ui_terminal::install(Box::leak(Box::new(TerminalHost(back))));
    }
}

impl ide_ui_terminal::Host for TerminalHost {
    fn state(&self) -> Rc<ide_ui_terminal::State> {
        self.try_state().unwrap_or_default()
    }

    fn try_state(&self) -> Option<Rc<ide_ui_terminal::State>> {
        self.0.with(|cx| cx.terminals().views().clone())
    }

    fn opened(&self, window: ide_ui_common::workspace_host::WindowId, what: ide_ui_terminal::Opened) {
        self.0.with(|cx| crate::terminal::opened(cx, window, what));
    }

    fn spawner(&self) -> std::sync::Arc<dyn ide_core::Spawner> {
        std::sync::Arc::new(ide_process::Supervisor::global().clone())
    }

    fn relay(
        &self,
        options: &ide_terminal::Options,
        env: &[(String, String)],
        known: Option<u64>,
    ) -> Option<ide_ui_terminal::Relay> {
        self.0
            .with(|cx| crate::server_terminal::relay(cx, options, env, known))
            .flatten()
    }

    fn config(&self) -> Rc<ide_terminal_config::Config> {
        self.0.with(|cx| cx.terminals().config()).unwrap_or_default()
    }

    fn image_budget(&self) -> Option<ide_terminal::graphics::ImageBudget> {
        self.0.with(|cx| cx.terminals().views().image_budget().clone())
    }

    fn themes(&self) -> Rc<ide_terminal_config::theme::Themes> {
        self.0.with(|cx| cx.terminals().themes()).unwrap_or_default()
    }

    fn changed(&self, view: u64, change: ide_ui_terminal::Change) {
        self.0.with(|cx| crate::terminal::changed(cx, view, change));
    }

    fn suggest(&self, view: u64, prefix: &str) -> Option<String> {
        self.0.with(|cx| cx.terminals().suggest(view, prefix)).flatten()
    }

    fn defer(&self, key: ide_core::defer::Key, job: Box<dyn FnOnce()>) {
        crate::defer::hand_in(&self.0, key, job);
    }

    fn context(&self, view: u64) -> Option<ide_suggest::Context> {
        self.0.with(|cx| cx.terminals().context(view)).flatten()
    }

    fn switch_off(&self, path: &[&str]) {
        crate::terminal::switch_off(path);
    }

    fn context_items(&self, _view: u64) -> Vec<ide_ui_terminal::ContextItem> {
        crate::terminal::context_items()
    }

    fn command_finished(&self, view: u64, finished: ide_ui_terminal::Finished) {
        self.0.with(|cx| crate::terminal::command_finished(cx, view, finished));
    }

    fn port_holder(&self, port: u16, answer: Box<dyn FnOnce(Option<ide_ui_terminal::PortHolder>)>) {
        crate::terminal::port_holder(port, answer);
    }
}

#[cfg(feature = "dictation")]
impl ide_ui_dictation::Host for AppHost {
    fn state(&self) -> Rc<ide_ui_dictation::State> {
        self.context().dictation().clone()
    }

    fn choices(&self) -> lowspeak::dictation::Choices {
        crate::dictation::current()
    }

    fn with_fn(&self) -> bool {
        ide_core::settings::Settings::load_user().get(&crate::dictation::DICTATE_WITH_FN)
    }

    fn permission_asked(&self) -> bool {
        crate::dictation::permission_asked()
    }

    fn remember_permission_asked(&self) {
        crate::dictation::remember_permission_asked();
    }

    fn shortcut(&self) -> String {
        crate::dictation::shortcut()
    }

    fn secrets(&self) -> std::sync::Arc<dyn ide_ui_dictation::Secrets> {
        crate::dictation::secrets()
    }

    fn selftest(&self) -> bool {
        crate::dictation::selftest()
    }
}

impl ide_ui_activity::Host for AppHost {
    fn state(&self) -> Rc<ide_ui_activity::State> {
        self.context().activity().clone()
    }

    fn sections(&self, workspace: Option<WorkspaceId>) -> Vec<ide_ui_activity::model::Section> {
        workspace
            .and_then(|workspace| self.window(workspace))
            .map_or_else(Vec::new, |c| crate::activity::sections(&c))
    }

    fn count(&self, workspace: WorkspaceId) -> usize {
        self.window(workspace).map_or(0, |c| crate::activity::count(&c))
    }
}

/// The window controller with `id` until it is dropped from the open windows, which happens once AppKit is done
/// closing its window, as a weak reference to it would load until then.
pub(crate) fn window(id: WindowId) -> Option<Retained<WindowController>> {
    crate::context::try_app()?.windows().get(id.get())
}

/// The colour of the dot a tab shows for `status`: green while it runs, red while it waits for the user or failed;
/// Dango tells of a turn that ended elsewhere with a notification, not a dot.
pub(crate) fn status_colour(status: AgentStatus) -> Option<Retained<NSColor>> {
    match status {
        AgentStatus::Running => Some(NSColor::systemGreenColor()),
        AgentStatus::Waiting | AgentStatus::Failed => Some(NSColor::systemRedColor()),
        AgentStatus::Idle | AgentStatus::Attention => None,
    }
}

impl workspace_host::IdentityHost for AppHost {
    fn is_open(&self, window: WorkspaceId) -> bool {
        self.window(window).is_some()
    }

    fn frontmost(&self) -> Option<WorkspaceId> {
        crate::window::frontmost(MainThreadMarker::new()?).map(|c| workspace_of(c.id()))
    }

    fn ns_window(&self, window: WorkspaceId) -> Option<Retained<NSWindow>> {
        self.window(window)?.window()
    }

    fn project_root(&self, window: WorkspaceId) -> Option<PathBuf> {
        self.window(window)?.folder().project_root()
    }

    fn project(&self, window: WorkspaceId) -> Option<PathBuf> {
        self.window(window)?.folder().project()
    }
}

impl workspace_host::TrustHost for AppHost {
    fn is_trusted(&self, window: WorkspaceId) -> bool {
        self.window(window).is_some_and(|c| c.folder().is_trusted())
    }

    fn ask_trust_again(&self, window: WorkspaceId) {
        if let Some(c) = self.window(window) {
            c.folder().ask_trust_again();
        }
    }
}

impl workspace_host::TabsHost for AppHost {
    fn add_tab(
        &self,
        window: WorkspaceId,
        kind: TabKind,
        key: Option<String>,
        title: &str,
        view: Retained<NSView>,
    ) -> Option<TabId> {
        Some(self.window(window)?.add_tab(kind, key, title, view))
    }

    fn select_tab_with_key(&self, window: WorkspaceId, key: &str) -> bool {
        self.window(window).is_some_and(|c| {
            let found = c.select_tab(key);
            // A tab of a workspace off screen comes forward with its workspace (E202).
            if found && c.workspace().is_away() {
                c.bring_to_front();
            }
            found
        })
    }

    fn set_tab_title(&self, window: WorkspaceId, tab: TabId, title: &str) {
        if let Some(c) = self.window(window) {
            c.set_tab_title(tab, title);
        }
    }

    fn select_tab(&self, window: WorkspaceId, tab: TabId) {
        if let Some(c) = self.window(window) {
            c.select_tab_by_id(tab);
            if c.workspace().is_away() {
                c.bring_to_front();
            }
        }
    }

    fn close_tab(&self, window: WorkspaceId, tab: TabId) {
        if let Some(c) = self.window(window) {
            c.close_tab(tab);
        }
    }

    fn selected_tab(&self, window: WorkspaceId) -> Option<TabId> {
        self.window(window)?.selected_tab()
    }

    fn tab_with_key(&self, window: WorkspaceId, key: &str) -> Option<TabId> {
        self.window(window)?.tab_with_key(key)
    }

    fn rekey_tab(&self, window: WorkspaceId, tab: TabId, key: Option<String>) {
        if let Some(c) = self.window(window) {
            crate::window::rekey_tab(&c, tab, key);
        }
    }

    fn holds_tab(&self, window: WorkspaceId, tab: TabId) -> bool {
        self.window(window).is_some_and(|c| crate::window::holds_tab(&c, tab))
    }
}

impl workspace_host::TabDecorHost for AppHost {
    fn set_tab_status(&self, window: WorkspaceId, tab: TabId, status: AgentStatus) {
        if let Some(c) = self.window(window) {
            c.set_tab_status(tab, status_colour(status).as_deref());
        }
    }

    fn set_tab_tint(&self, window: WorkspaceId, tab: TabId, color: &NSColor) {
        if let Some(c) = self.window(window) {
            c.set_tab_tint(tab, color);
        }
    }

    fn set_tab_four_colours(&self, window: WorkspaceId, tab: TabId, colors: [Retained<NSColor>; 4]) {
        if let Some(c) = self.window(window) {
            c.set_tab_four_colours(tab, colors);
        }
    }
}

impl workbench::PanelsHost for AppHost {
    fn activate_panel(&self, window: WorkspaceId, panel: Panel) {
        if let Some(c) = self.window(window) {
            c.sidebar().activate_panel(panel);
        }
    }

    fn parts_ready(&self, window: WorkspaceId) {
        if let Some(c) = self.window(window) {
            c.folder().attach_waiting_parts();
        }
    }

    fn set_panel_page(&self, window: WorkspaceId, panel: Panel, page: &NSView) {
        if let Some(c) = self.window(window) {
            c.sidebar().set_panel_page(panel, page);
        }
    }

    fn set_symbol_count(&self, window: WorkspaceId, panel: Panel, count: usize) {
        if let Some(c) = self.window(window) {
            c.sidebar().set_symbol_count(panel, count);
        }
    }

    fn set_symbol_status(&self, window: WorkspaceId, panel: Panel, words: Option<&str>) {
        if let Some(c) = self.window(window) {
            c.sidebar().set_symbol_status(panel, words);
        }
    }

    fn set_panel_accessory(&self, window: WorkspaceId, panel: Panel, view: &NSView) {
        if let Some(c) = self.window(window) {
            c.sidebar().set_panel_accessory(panel, view);
        }
    }
}

impl workbench::InspectorHost for AppHost {
    fn set_inspector_content(&self, window: WorkspaceId, view: &NSView) {
        if let Some(c) = self.window(window) {
            c.inspector().set_content(view);
        }
    }

    fn show_inspector(&self, window: WorkspaceId, shown: bool) {
        if let Some(c) = self.window(window) {
            c.inspector().show(shown);
        }
    }
}

impl workspace_host::NoticesHost for AppHost {
    fn show_notice(&self, window: WorkspaceId, text: &str) {
        if let Some(c) = self.window(window) {
            c.show_notice(text);
        }
    }

    fn refresh_activity(&self, window: WorkspaceId) {
        if let Some(c) = self.window(window) {
            crate::activity::refresh(&c);
        }
    }
}

impl workspace_host::FilesHost for AppHost {
    fn open_file(&self, window: WorkspaceId, path: &Path) {
        if let Some(c) = self.window(window) {
            crate::remote::open_via_copy(&c, path, |c, path| c.open_file(path));
        }
    }
}

impl workspace_host::AppEnvHost for AppHost {
    fn environment(&self, wait: Duration) -> Option<Vec<(String, String)>> {
        crate::environment::wait(wait).map(<[_]>::to_vec)
    }
}

impl workbench::WorkbenchHost for AppHost {
    fn for_project(&self, root: &Path) -> Option<WorkspaceId> {
        crate::window::for_project(root).map(|c| workspace_of(c.id()))
    }

    fn tab_windows(&self, window: WorkspaceId) -> Vec<Retained<NSWindow>> {
        self.window(window).map(|c| c.tab_windows()).unwrap_or_default()
    }

    fn add_preview_tab(
        &self,
        window: WorkspaceId,
        kind: TabKind,
        key: Option<String>,
        title: &str,
        view: Retained<NSView>,
    ) -> Option<TabId> {
        Some(self.window(window)?.add_preview_tab(kind, key, title, view))
    }

    fn keep_tab(&self, window: WorkspaceId, tab: TabId) {
        if let Some(c) = self.window(window) {
            c.keep_tab(tab);
        }
    }

    fn keymap(&self) -> ide_keymap::Keymap {
        self.try_context()
            .map(|cx| cx.keymap().borrow().clone())
            .unwrap_or_default()
    }

    fn is_quitting(&self) -> bool {
        self.context().session().is_quitting()
    }
}

impl workspace_host::AsWorkspace for WindowController {
    fn as_workspace(&self) -> workspace_host::Workspace {
        self.handle()
    }
}

impl ide_ui_debug::Host for AppHost {
    fn state(&self) -> Rc<ide_ui_debug::State> {
        self.context().debug().clone()
    }

    fn refresh_editors(&self, window: WorkspaceId) {
        if let Some(c) = self.window(window) {
            crate::debug::refresh_editors(&c);
        }
    }

    fn forget_values(&self, window: WorkspaceId) {
        if let Some(c) = self.window(window) {
            crate::debug::forget_values(&c);
        }
    }

    fn front_editor(&self, window: WorkspaceId) -> Option<(Option<PathBuf>, Option<String>)> {
        let c = self.window(window)?;
        let editor = crate::editor::editor_of_tab(&c, c.selected_tab()?)?;
        let document = editor.document();
        Some((
            document.path().map(Path::to_path_buf),
            document.language().map(|l| l.name().to_string()),
        ))
    }

    fn caret_line(&self, window: WorkspaceId) -> Option<(PathBuf, usize)> {
        let c = self.window(window)?;
        let editor = crate::editor::editor_of_tab(&c, c.selected_tab()?)?;
        let at = editor.selectedRange().location;
        let document = editor.document();
        let text = document.text();
        let line = text.line_of(text.utf16_to_byte(at.min(text.len_utf16())).ok()?);
        Some((document.path()?.to_path_buf(), line))
    }

    fn reveal_line(&self, window: WorkspaceId, path: &Path, line: usize) {
        let Some(c) = self.window(window) else {
            return;
        };
        crate::remote::open_via_copy(&c, path, move |c, path| reveal_line_in(c, path, line));
    }

    fn open_running(&self, window: WorkspaceId, cwd: &Path, line: String, then: Box<dyn FnOnce(Option<u32>) + Send>) {
        match self.window(window) {
            Some(c) => crate::terminal::open_running(&c, cwd, line, then),
            None => then(None),
        }
    }

    fn server(&self, root: &Path) -> Option<std::sync::Arc<dyn ide_dap::There>> {
        crate::debug::server_of(root)
    }

    fn runs_there(&self, root: &Path) -> Option<bool> {
        crate::debug::runs_there(root)
    }

    fn ask_run_there(&self, root: &Path) {
        ide_ui_remote::ask_run_there(root);
    }

    fn ran_there(&self, root: &Path) {
        ide_ui_remote::sync_in(root, ide_ui_remote::Trigger::CommandEnd);
    }
}

/// Opens `path` in `c`'s window with the caret at the start of `line`, counted from 0.
pub(crate) fn reveal_line_in(c: &WindowController, path: &Path, line: usize) {
    c.open_file(path);
    // The keyboard focus stays where it is, such as in the list of frames the user goes through.
    crate::editor::with_opened(c, path, move |editor| {
        let at = {
            let document = editor.document();
            let text = document.text();
            let byte = text.offset(line, 0, ide_document::Unit::Utf16).ok();
            byte.and_then(|byte| text.byte_to_utf16(byte).ok())
        };
        if let Some(at) = at {
            editor.setSelectedRange(objc2_foundation::NSRange::new(at, 0));
            editor.scrollRangeToVisible(objc2_foundation::NSRange::new(at, 0));
        }
    });
}

impl ide_ui_git::Host for AppHost {
    fn state(&self) -> Rc<ide_ui_git::State> {
        self.context().git().clone()
    }

    fn style(&self) -> ide_ui_git::Style {
        ide_ui_git::Style {
            toolbar_id: crate::window::toolbar::BRANCH,
            runs_untrusted: false,
            on_demand: false,
            keeps_views: None,
            untracked: ide_git::Untracked::All,
            header_always: false,
            stacked_commit_row: false,
            explanation_width: ide_ui_common::style::EXPLANATION_WIDTH,
            diff_tab: TabKind::Diff,
            new_worktrees: false,
        }
    }

    fn diff_font_size(&self) -> f64 {
        ide_core::settings::Settings::load_user().get(&ide_core::settings::keys::FONT_SIZE)
    }

    fn unsaved_below(&self, root: &Path) -> Vec<PathBuf> {
        crate::editor::unsaved_below(root)
    }

    fn save_below(&self, root: &Path, then: Box<dyn FnOnce(bool)>) {
        crate::editor::save_below(root, then);
    }

    fn check_disk_below(&self, root: &Path) {
        crate::editor::check_disk_below(root);
    }

    fn panel_ready(&self, window: WorkspaceId) {
        workbench::PanelsHost::parts_ready(self, window);
    }

    fn place(&self, root: &Path) -> ide_git::Where {
        ide_ui_remote::git_place(root)
    }

    fn ask_run_there(&self, root: &Path) {
        ide_ui_remote::ask_run_there(root);
    }

    fn head_moved(&self, root: &Path) {
        crate::editor::git_changed(root);
    }

    fn resolve_conflicts(&self, window: WorkspaceId, path: &Path) {
        if let Some(c) = self.window(window) {
            crate::editor::resolve_conflicts(&c, path);
        }
    }

    fn show_panel(&self, window: WorkspaceId) {
        workbench::PanelsHost::activate_panel(self, window, Panel::Git);
    }

    fn set_change_count(&self, window: WorkspaceId, count: usize) {
        workbench::PanelsHost::set_symbol_count(self, window, Panel::Git, count);
        // The iPhone shows the branch, changes and ahead/behind of the last read, which only this call reports.
        if self.window(window).is_some() {
            ide_ui_companion::changed();
        }
    }

    fn add_preview_tab(&self, window: WorkspaceId, kind: TabKind, key: &str, title: &str, view: Retained<NSView>) {
        workbench::WorkbenchHost::add_preview_tab(self, window, kind, Some(key.to_string()), title, view);
    }

    fn keep_tab(&self, window: WorkspaceId, tab: TabId) {
        workbench::WorkbenchHost::keep_tab(self, window, tab);
    }

    fn select_thread_in(&self, folder: &Path) -> bool {
        let Some(tab) = ide_ui_agent::all().into_iter().find(|tab| tab.cwd() == folder) else {
            return false;
        };
        tab.select();
        true
    }

    fn thread_works_in(&self, window: WorkspaceId, folder: &Path) -> bool {
        ide_ui_agent::working_in(folder)
            || self
                .window(window)
                .is_some_and(|c| crate::leitstand::working_in(c.context(), folder))
    }

    fn open_thread(&self, window: WorkspaceId, tree: &ide_git::ThreadTree) {
        if let Some(c) = self.window(window) {
            crate::worktrees::open_thread(&c, tree);
        }
    }

    fn claude_program(&self, env: &[(String, String)]) -> Option<PathBuf> {
        ide_ui_agent::claude_program(env)
    }

    fn endpoint(&self, id: &str) -> Option<ide_agent::Endpoint> {
        ide_ui_agent::own_agent::endpoint(id)
    }

    fn key(&self, endpoint: &ide_agent::Endpoint) -> Option<ide_agent::ApiKey> {
        ide_ui_agent::own_agent::key(endpoint)
    }

    fn provider_error(&self, error: &ide_agent::ProviderError) -> String {
        ide_ui_agent::own_agent::provider_error(error)
    }
}

impl ide_ui_agent::StateHost for AppHost {
    fn state(&self) -> Rc<ide_ui_agent::State> {
        self.context().agent().clone()
    }
    fn defer(&self, key: ide_core::defer::Key, job: Box<dyn FnOnce()>) {
        crate::defer::hand_in(&self.0, key, job);
    }
}

impl ide_ui_agent::ContextHost for AppHost {
    fn recent_output(&self, window: WorkspaceId) -> Option<(String, String)> {
        crate::terminal::recent_output(&*self.window(window)?)
    }

    fn editor_selection(&self, window: WorkspaceId) -> Option<(PathBuf, (u32, u32), String)> {
        use crate::editor::EditorWindow as _;
        let controller = self.window(window)?;
        let mut editors: Vec<_> = crate::editor::all_editors()
            .into_iter()
            .filter(|e| e.controller().is_some_and(|c| std::ptr::eq(&*c, &*controller)))
            .collect();
        editors.sort_by_key(|e| e.isHiddenOrHasHiddenAncestor());
        editors.into_iter().find_map(|editor| {
            let range = editor.selectedRange();
            if range.length == 0 {
                return None;
            }
            let path = editor.document().path()?.to_path_buf();
            let string = editor.string();
            let text = string.substringWithRange(range).to_string();
            let before = string.substringToIndex(range.location).to_string();
            let first = u32::try_from(before.matches('\n').count() + 1).ok()?;
            let last = first + u32::try_from(text.trim_end_matches('\n').matches('\n').count()).ok()?;
            Some((path, (first, last), text))
        })
    }

    fn query_files(
        &self,
        window: WorkspaceId,
        query: &str,
        limit: usize,
        answer: Box<dyn FnOnce(Vec<ide_ui_agent::Hit>) + Send>,
    ) {
        if let Some(c) = self.window(window) {
            let found = move |hits: Vec<ide_project::Hit>| {
                answer(
                    hits.into_iter()
                        .map(|hit| ide_ui_agent::Hit { path: hit.path })
                        .collect(),
                );
            };
            c.folder().query_files(query, limit, Box::new(found));
        }
    }

    fn tab_windows(&self, window: WorkspaceId) -> Vec<Retained<NSWindow>> {
        <Self as workbench::WorkbenchHost>::tab_windows(self, window)
    }
}

impl ide_ui_agent::TrustPolicyHost for AppHost {
    fn trust(&self, workspace: WorkspaceId, folder: &Path) {
        match self.window(workspace) {
            Some(c) => crate::window::trust_folder(&c, folder),
            None => crate::project::trust(folder),
        }
    }

    fn starts_untrusted(&self) -> bool {
        false
    }

    fn refuses_trust(&self, folder: &Path) -> bool {
        crate::agent_tab::refuses_trust(folder)
    }

    fn runs_there(&self, folder: &Path) -> Option<bool> {
        crate::debug::runs_there(folder)
    }

    fn ask_run_there(&self, folder: &Path) {
        ide_ui_remote::ask_run_there(folder);
    }
}

impl ide_ui_agent::ChoicesHost for AppHost {
    fn agent_choice(&self, agent: &str) -> ide_ui_agent::AgentChoice {
        crate::agent_tab::choice(agent)
    }

    fn remember_choice(&self, agent: &str, choice: ide_ui_agent::AgentChoice) {
        crate::agent_tab::remember_choice(agent, choice);
    }

    fn learned_models(&self, agent: &str, models: &[ide_session::ModelChoice]) {
        crate::agent_tab::learned_models(agent, models);
    }

    fn mcp_store(&self) -> std::sync::Arc<dyn ide_session::manage::McpStore> {
        std::sync::Arc::new(crate::agent_tab::AppMcpStore)
    }

    fn remember_claude_rules(&self, cwd: &Path) {
        ide_ui_settings::remember_claude_rules(cwd);
    }

    fn agent_account(&self, harness: ide_session::accounts::Harness) -> Option<ide_session::accounts::Chosen> {
        crate::agent_accounts::chosen(&*self.context().secrets().store(), harness)
    }

    fn account_usage_changed(&self) {
        crate::window::account_menu::refresh_items(&self.context());
    }
}

impl ide_ui_agent::SessionEventsHost for AppHost {
    fn turn_ended(&self, window: WorkspaceId, cwd: &Path) {
        if let Some(c) = self.window(window) {
            crate::remote::sync(&c, ide_ui_remote::Trigger::AgentTool);
            crate::worktrees::turn_ended(&c, cwd);
        }
    }

    fn tool_ended(&self, _window: WorkspaceId, cwd: &Path) {
        ide_ui_remote::sync_in(cwd, ide_ui_remote::Trigger::AgentTool);
    }

    fn post_notice(&self, workspace: WorkspaceId, key: &str, title: &str, body: &str) {
        let mut message = ide_ui_common::notify::Message {
            title: title.to_string(),
            subtitle: String::new(),
            body: body.to_string(),
        };
        if let Some(c) = self.window(workspace) {
            message.subtitle = std::mem::replace(&mut message.title, crate::window::workspaces::title_of(&c));
            #[cfg(feature = "selftest")]
            c.context().workspaces().note_notice(message.clone());
        }
        ide_ui_common::notify::post(key, &message);
    }

    fn thread_changed(&self, _tab: &ide_ui_agent::AgentTab) {
        if self.try_context().is_some() {
            ide_ui_companion::thread_changed();
        }
    }

    fn reread_file(&self, path: &Path) {
        crate::editor::check_disk_below(path);
    }
}

impl ide_ui_agent::ViewsHost for AppHost {
    fn open_terminal(&self, window: WorkspaceId, cwd: &Path) {
        if let Some(c) = self.window(window) {
            crate::terminal::open_tab(&c, Some(cwd));
        }
    }

    fn show_changes(&self, window: WorkspaceId) {
        <Self as workbench::PanelsHost>::activate_panel(self, window, Panel::Git);
    }

    fn show_agents_panel(&self, window: WorkspaceId, page: &NSView, accessory: &NSView) {
        <Self as workbench::PanelsHost>::set_panel_page(self, window, Panel::Agents, page);
        <Self as workbench::PanelsHost>::set_panel_accessory(self, window, Panel::Agents, accessory);
    }

    fn show_agents_settings(&self, mtm: MainThreadMarker) {
        ide_ui_settings::show_agents(self.context().settings(), mtm);
    }
}

impl ide_ui_agent::DictationHost for AppHost {
    #[cfg(feature = "dictation")]
    fn dictation(&self, mtm: MainThreadMarker) -> Option<ide_ui_agent::Dictation> {
        Some(crate::agent_tab::dictation::mic(mtm))
    }

    #[cfg(feature = "dictation")]
    fn dictate_into(
        &self,
        dictation: &ide_ui_agent::Dictation,
        text: &objc2_app_kit::NSTextView,
        notice: Rc<dyn Fn(&str) -> bool>,
    ) {
        crate::agent_tab::dictation::into(dictation, text, notice);
    }

    #[cfg(feature = "dictation")]
    fn cancel_dictation(&self, text: &objc2_app_kit::NSTextView) -> bool {
        crate::agent_tab::dictation::cancel(text)
    }
}

impl ide_ui_agent::OwnAgentHost for AppHost {
    fn agent_diagnostics(&self, root: &Path) -> std::sync::Arc<dyn ide_agent::Diagnostics> {
        ide_ui_lsp::agent_diagnostics(root)
    }

    fn show_agent_settings(&self, mtm: MainThreadMarker) {
        ide_ui_settings::show_agent(self.context().settings(), mtm);
    }
}

impl ide_ui_agent::CheckpointsHost for AppHost {
    fn git(&self) -> Option<ide_git::Git> {
        ide_ui_git::git()
    }

    fn git_server(&self, folder: &Path) -> Option<std::sync::Arc<dyn ide_git::Server>> {
        ide_ui_remote::git_server_of(folder)
    }

    fn unsaved_buffers(&self, root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        crate::editor::unsaved_buffers(root)
            .into_iter()
            .map(|(path, text)| (path, text.into_bytes()))
            .collect()
    }

    fn take_back_buffers(&self, window: WorkspaceId, buffers: Vec<(PathBuf, Vec<u8>)>) {
        if let Some(c) = self.window(window) {
            crate::editor::take_back_buffers(&c, buffers);
        }
    }
}

impl ide_ui_lsp::EditorsHost for AppHost {
    fn find_editor(&self, serial: ide_ui_lsp::EditorSerial) -> Option<Box<dyn ide_ui_lsp::editor::Editor>> {
        crate::editor::find_editor(serial).map(crate::editor::lsp_editor)
    }

    fn all_editors(&self) -> Vec<Box<dyn ide_ui_lsp::editor::Editor>> {
        crate::editor::all_editors()
            .into_iter()
            .map(crate::editor::lsp_editor)
            .collect()
    }

    fn editor_in(&self, window: WorkspaceId, path: &Path) -> Option<Box<dyn ide_ui_lsp::editor::Editor>> {
        let controller = self.window(window)?;
        crate::editor::editor_for(&controller, path).map(crate::editor::lsp_editor)
    }

    fn when_editor_ready(&self, window: WorkspaceId, path: &Path, ready: ide_ui_lsp::editor::Ready) -> bool {
        self.window(window).is_some_and(|controller| {
            controller
                .restoring()
                .when_restored_editor(path, move |editor| ready(crate::editor::lsp_editor(editor.retain())))
                .is_ok()
        })
    }
}

impl ide_ui_lsp::AppearanceHost for AppHost {
    fn code_font(&self, size: f64) -> Retained<objc2_app_kit::NSFont> {
        crate::editor::code_font(size)
    }

    fn palette_color(&self, token: splat_markdown::highlight::Token) -> Retained<objc2_app_kit::NSColor> {
        crate::editor::palette_color(token)
    }
}

impl ide_ui_lsp::CopyHost for AppHost {
    fn store(&self, path: &Path) -> Option<std::sync::Arc<dyn ide_document::Store>> {
        ide_ui_remote::store_of(path)
    }

    fn copy_of(&self, folder: &Path) -> Option<ide_lsp::InCopy> {
        let (folder, platform) = ide_ui_remote::copy_of(folder)?;
        Some(ide_lsp::InCopy {
            folder,
            system: platform.as_ref().map(|platform| platform.system.clone()),
            machine: platform.map(|platform| platform.machine),
        })
    }

    fn prettier_there(&self, root: &Path) -> Option<std::sync::Arc<dyn ide_ui_lsp::FormatThere>> {
        crate::remote::prettier_there(root)
    }
}

impl ide_ui_lsp::Host for AppHost {
    fn state(&self) -> Rc<ide_ui_lsp::LspState> {
        self.context().lsp().clone()
    }

    fn show_hierarchy(&self, window: WorkspaceId, hierarchy: ide_ui_lsp::Hierarchy) {
        if let Some(controller) = self.window(window) {
            controller.folder().show_hierarchy(hierarchy);
        }
    }

    fn is_trusted(&self, folder: &Path) -> bool {
        crate::project::is_trusted(folder)
    }

    fn defer(&self, key: ide_core::defer::Key, job: Box<dyn FnOnce()>) {
        crate::defer::hand_in(&self.0, key, job);
    }
}
