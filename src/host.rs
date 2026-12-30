//! The app as the `ide-ui-*` crates see it: each crate's `Host`, answered from the app context (E99).

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use ide_ui_common::workbench::{self, Panel, workspace_of};
use ide_ui_common::workspace_host::{self, AgentStatus, TabId, TabKind, WorkspaceId};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{NSColor, NSView, NSWindow};

use crate::app_host::AppHost;
use crate::window::WindowController;

mod central;
mod companion;
mod containers;
mod debug;
mod documents;
mod editor;
mod files;
mod folders;
mod git;
mod language_servers;
mod leitstand;
mod parts;
mod preview;
mod remote;
mod server;
mod sessions;
mod terminal;
mod window;

pub(crate) use editor::{EditorHost, settings_changed as editor_settings_changed};
pub(crate) use files::FilesHost;
pub(crate) use preview::PreviewHost;
pub(crate) use remote::RemoteHost;
pub(crate) use server::OnServer;
pub(crate) use sessions::tab_sessions;
pub(crate) use terminal::TerminalHost;
pub(crate) use window::BEYOND;

/// Installs the host of the UI crates once the app context exists, before any window opens.
pub(crate) fn install(back: crate::window::Back) {
    let host: &'static AppHost = Box::leak(Box::new(AppHost::new(back)));
    workspace_host::install(host);
    workbench::install(host);
    ide_ui_debug::install(host);
    ide_ui_extensions::install(host);
    ide_ui_git::install(host);
    ide_ui_activity::install(host);
    ide_ui_agent::install(host);
    ide_ui_browser::install(host);
    ide_ui_lsp::install(host);
    ide_ui_settings::install(host);
    ide_ui_tests::install(host);
    ide_ui_connectors::install(host);
    ide_ui_central::install(host);
    ide_ui_mac_sources::install(host);
    ide_ui_mac_control::install(host);
    ide_ui_containers::install(host);
    ide_ui_automation::install(host);
    ide_ui_ci::install(host);
    ide_ui_companion::install(host);
    #[cfg(feature = "dictation")]
    ide_ui_dictation::install(host);
}

#[cfg(feature = "dictation")]
impl ide_ui_dictation::Host for AppHost {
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
    fn sections(&self, workspace: Option<WorkspaceId>) -> Vec<ide_ui_activity::model::Section> {
        workspace
            .and_then(|workspace| self.window(workspace))
            .map_or_else(Vec::new, |c| crate::activity::sections(&c))
    }

    fn count(&self, workspace: WorkspaceId) -> usize {
        self.window(workspace).map_or(0, |c| crate::activity::count(&c))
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

    fn shows_trusted(&self, window: WorkspaceId) -> bool {
        self.window(window).is_some_and(|c| c.folder().shows_trusted())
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
        Some(self.window(window)?.tabs().add(kind, key, title, view))
    }

    fn add_preview_tab(
        &self,
        window: WorkspaceId,
        kind: TabKind,
        key: Option<String>,
        title: &str,
        view: Retained<NSView>,
    ) -> Option<TabId> {
        Some(self.window(window)?.tabs().add_preview(kind, key, title, view))
    }

    fn keep_tab(&self, window: WorkspaceId, tab: TabId) {
        if let Some(c) = self.window(window) {
            c.tabs().keep(tab);
        }
    }

    fn select_tab_with_key(&self, window: WorkspaceId, key: &str) -> bool {
        self.window(window).is_some_and(|c| {
            let found = c.tabs().select_key(key);
            // A tab of a workspace off screen comes forward with its workspace.
            if found && c.workspace().is_away() {
                c.bring_to_front();
            }
            found
        })
    }

    fn set_tab_title(&self, window: WorkspaceId, tab: TabId, title: &str) {
        if let Some(c) = self.window(window) {
            c.tabs().set_title(tab, title);
        }
    }

    fn select_tab(&self, window: WorkspaceId, tab: TabId) {
        if let Some(c) = self.window(window) {
            c.tabs().select(tab);
            if c.workspace().is_away() {
                c.bring_to_front();
            }
        }
    }

    fn close_tab(&self, window: WorkspaceId, tab: TabId) {
        if let Some(c) = self.window(window) {
            c.tabs().close(tab);
        }
    }

    fn tab_closes_itself(&self, window: WorkspaceId, tab: TabId) {
        if let Some(c) = self.window(window) {
            c.tabs().close_unasked(tab);
        }
    }

    fn selected_tab(&self, window: WorkspaceId) -> Option<TabId> {
        self.window(window)?.tabs().selected()
    }

    fn tab_with_key(&self, window: WorkspaceId, key: &str) -> Option<TabId> {
        self.window(window)?.tabs().with_key(key)
    }

    fn rekey_tab(&self, window: WorkspaceId, tab: TabId, key: Option<String>) {
        if let Some(c) = self.window(window) {
            c.tabs().rekey(tab, key);
        }
    }

    fn holds_tab(&self, window: WorkspaceId, tab: TabId) -> bool {
        self.window(window).is_some_and(|c| c.tabs().holds(tab))
    }
}

impl workspace_host::TabDecorHost for AppHost {
    fn set_tab_status(&self, window: WorkspaceId, tab: TabId, status: AgentStatus) {
        if let Some(c) = self.window(window) {
            c.tabs().set_status(tab, status);
        }
    }

    fn set_tab_tint(&self, window: WorkspaceId, tab: TabId, color: &NSColor) {
        if let Some(c) = self.window(window) {
            c.tabs().set_tint(tab, color);
        }
    }

    fn set_tab_four_colours(&self, window: WorkspaceId, tab: TabId, colors: [Retained<NSColor>; 4]) {
        if let Some(c) = self.window(window) {
            c.tabs().set_four_colours(tab, colors);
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
            crate::remote::open_via_copy(&c, path, |c, path| c.tabs().open_file(path));
        }
    }
}

impl workspace_host::AppEnvHost for AppHost {
    fn environment(&self, wait: Duration) -> Option<Vec<(String, String)>> {
        crate::environment::wait(wait).map(<[_]>::to_vec)
    }

    fn environment_in(
        &self,
        folder: &Path,
        wait: Duration,
        cancel: Option<&ide_core::Cancel>,
    ) -> Option<Vec<(String, String)>> {
        crate::environment::in_folder_until(folder, wait, cancel)
    }
}

impl workbench::WorkbenchHost for AppHost {
    fn for_project(&self, root: &Path) -> Option<WorkspaceId> {
        crate::window::for_project(root).map(|c| workspace_of(c.id()))
    }

    fn tab_windows(&self, window: WorkspaceId) -> Vec<Retained<NSWindow>> {
        self.window(window).map(|c| c.tabs().windows()).unwrap_or_default()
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
        crate::editor::unsaved_below(self.context().editor(), root)
    }

    fn save_below(&self, root: &Path, then: Box<dyn FnOnce(bool)>) {
        crate::editor::save_below(self.context().editor(), root, then);
    }

    fn check_disk_below(&self, root: &Path) {
        crate::editor::check_disk_below(self.context().editor(), root);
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
        crate::editor::git_changed(self.context().editor(), root);
    }

    fn resolve_conflicts(&self, window: WorkspaceId, path: &Path) {
        if let Some(c) = self.window(window) {
            editor::resolve_conflicts(&c, path);
        }
    }

    fn front_file(&self, window: WorkspaceId) -> Option<PathBuf> {
        crate::window::active_file(&*self.window(window)?)
    }

    fn askpass_program(&self) -> Option<PathBuf> {
        std::env::current_exe().ok()
    }

    fn kept_password(&self, account: &str, then: Box<dyn FnOnce(Option<String>) + Send>) {
        git::read(self.context().secrets().store(), account, then);
    }

    fn keep_password(&self, account: &str, password: Option<String>) {
        git::write(self.context().secrets().store(), account, password);
    }

    fn web_link(&self, url: &str, commit: &str, lines: Option<(&str, usize, usize)>) -> Option<String> {
        git::web_link(url, commit, lines)
    }

    fn show_panel(&self, window: WorkspaceId) {
        if let Some(c) = self.window(window) {
            c.sidebar().reveal_panel(Panel::Git);
        }
    }

    fn set_change_count(&self, window: WorkspaceId, count: usize) {
        workbench::PanelsHost::set_symbol_count(self, window, Panel::Git, count);
        // The iPhone shows the branch, changes and ahead/behind of the last read, which only this call reports.
        if self.window(window).is_some() {
            ide_ui_companion::changed(self.context().companion());
        }
    }

    fn open_workspace(&self, path: &Path) {
        if let Some(mtm) = ide_core::main_thread::marker() {
            crate::window::open_project(&self.context(), mtm, path.to_path_buf());
        }
    }

    fn select_thread_in(&self, folder: &Path) -> bool {
        let Some(tab) = ide_ui_agent::all(self.context().agent())
            .into_iter()
            .find(|tab| tab.cwd() == folder)
        else {
            return false;
        };
        tab.select();
        true
    }

    fn thread_works_in(&self, window: WorkspaceId, folder: &Path) -> bool {
        ide_ui_agent::working_in(self.context().agent(), folder)
            || self
                .window(window)
                .is_some_and(|c| crate::leitstand::factory(c.context(), folder).working_in())
    }

    fn open_thread(&self, window: WorkspaceId, tree: &ide_git::ThreadTree) {
        if let Some(c) = self.window(window) {
            crate::worktrees::open_thread(&c, tree);
        }
    }

    fn set_up_tree(&self, window: WorkspaceId, root: &Path, tree: &ide_git::ThreadTree) {
        if let Some(c) = self.window(window) {
            crate::worktrees::setup::begin(&c, root, tree);
        }
    }

    fn show_order(&self, window: WorkspaceId, order: &str) {
        let order = ide_factory::OrderId(order.to_string());
        ide_ui_factory::open_order(
            workspace_host::Workspace::new(window),
            self.context().factory_ui(),
            &order,
        );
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

    fn is_quitting(&self) -> bool {
        self.context().session().is_quitting()
    }

    fn defer(&self, key: ide_ui_common::defer::Key, job: Box<dyn FnOnce()>) {
        crate::defer::hand_in(self.back(), key, job);
    }
}

impl ide_ui_agent::ContextHost for AppHost {
    fn recent_output(&self, window: WorkspaceId) -> Option<(String, String)> {
        crate::terminal::recent_output(&*self.window(window)?)
    }

    fn editor_selection(&self, window: WorkspaceId) -> Option<(PathBuf, (u32, u32), String)> {
        use crate::window::EditorWindow as _;
        let controller = self.window(window)?;
        let open = controller.context().editors().live();
        let mut editors: Vec<_> = open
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
            None => {
                self.back().with(|cx| crate::trust::grant(cx, folder, |_| ()));
            }
        }
    }

    fn starts_untrusted(&self) -> bool {
        false
    }

    fn refuses_trust(&self, folder: &Path) -> bool {
        crate::trust::refuses(folder)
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

    fn tool_server(&self, _cwd: &Path, thread: &ide_thread::ThreadId) -> Option<ide_session::ToolServer> {
        crate::mcp::for_thread(thread.as_str())
    }

    fn is_led(&self, thread: &ide_thread::ThreadId) -> bool {
        let local = ide_server_sessions::tabs::Local::Agent(thread.to_string());
        self.context().server_tabs().bindings.is_led(&local)
    }

    fn remember_claude_rules(&self, cwd: &Path) {
        ide_ui_settings::remember_claude_rules(cwd);
    }

    fn agent_account(&self, harness: ide_session::accounts::Harness) -> Option<ide_session::accounts::Chosen> {
        crate::agent_accounts::chosen(&*self.context().secrets().store(), harness)
    }

    fn limit_reached(&self, reached: &ide_ui_agent::LimitReached) -> Option<String> {
        let name = crate::agent_accounts::limit_reached(reached)?;
        crate::window::account_menu::refresh_items(&self.context());
        Some(name)
    }

    fn account_usage_changed(&self) {
        crate::window::account_menu::refresh_items(&self.context());
    }
}

impl ide_ui_agent::SessionEventsHost for AppHost {
    fn turn_ended(&self, window: WorkspaceId, cwd: &Path) {
        if let Some(c) = self.window(window) {
            crate::window::remote::sync(&c, ide_ui_remote::Trigger::AgentTool);
            crate::worktrees::turn_ended(c.context().git(), &c, cwd);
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
        if !self.context().central().keeps_quiet() {
            ide_ui_common::notify::post(key, &message);
        }
    }

    fn handed_over(
        &self,
        workspace: WorkspaceId,
        from: &ide_thread::ThreadId,
        to: &ide_thread::ThreadId,
        then: ide_ui_agent::PassedOn,
    ) {
        crate::connectors::handed_over(self, workspace, (from.as_str(), to.as_str()), then);
    }

    fn thread_changed(&self, _tab: &ide_ui_agent::AgentTab) {
        if let Some(cx) = self.try_context() {
            ide_ui_companion::thread_changed(cx.companion());
        }
    }

    fn reread_file(&self, path: &Path) {
        crate::editor::check_disk_below(self.context().editor(), path);
    }
}

impl ide_ui_agent::ViewsHost for AppHost {
    fn open_terminal(&self, window: WorkspaceId, cwd: &Path) {
        if let Some(c) = self.window(window) {
            crate::terminal::open_tab(&c, Some(cwd));
        }
    }

    fn show_changes(&self, window: WorkspaceId) {
        if let Some(c) = self.window(window) {
            c.sidebar().reveal_panel(Panel::Git);
        }
    }

    fn show_agents_panel(&self, window: WorkspaceId, page: &NSView, accessory: &NSView) {
        <Self as workbench::PanelsHost>::set_panel_page(self, window, Panel::Agents, page);
        <Self as workbench::PanelsHost>::set_panel_accessory(self, window, Panel::Agents, accessory);
    }

    fn show_agents_settings(&self, mtm: MainThreadMarker) {
        ide_ui_settings::show_agents(self.context().settings(), mtm);
    }

    fn make_there(&self, folder: &Path, path: &Path, done: ide_ui_agent::Made) {
        crate::remote::make_there(folder, path, done);
    }
}

impl ide_ui_agent::DictationHost for AppHost {
    #[cfg(feature = "dictation")]
    fn dictation(&self, mtm: MainThreadMarker) -> Option<ide_ui_agent::Dictation> {
        Some(crate::agent_tab::dictation::mic(self.context().dictation(), mtm))
    }

    #[cfg(feature = "dictation")]
    fn dictate_into(
        &self,
        dictation: &ide_ui_agent::Dictation,
        text: &objc2_app_kit::NSTextView,
        field: Rc<dyn ide_ui_agent::DictatedField>,
    ) {
        crate::agent_tab::dictation::into(self.context().dictation(), dictation, text, field);
    }

    #[cfg(feature = "dictation")]
    fn is_dictating(&self, text: &objc2_app_kit::NSTextView) -> bool {
        ide_ui_dictation::is_dictating_in(self.context().dictation(), text)
    }

    #[cfg(feature = "dictation")]
    fn send_dictation(&self, text: &objc2_app_kit::NSTextView) -> bool {
        ide_ui_dictation::send_in(self.context().dictation(), text)
    }

    #[cfg(feature = "dictation")]
    fn cancel_dictation(&self, text: &objc2_app_kit::NSTextView) -> bool {
        ide_ui_dictation::cancel_in(self.context().dictation(), text)
    }
}

impl ide_ui_agent::OwnAgentHost for AppHost {
    fn agent_diagnostics(&self, root: &Path) -> std::sync::Arc<dyn ide_agent::Diagnostics> {
        ide_ui_lsp::agent_diagnostics(self.context().lsp(), root)
    }

    fn agent_language(
        &self,
        root: &Path,
        _mtm: MainThreadMarker,
    ) -> Option<std::sync::Arc<dyn ide_agent::LanguageTools>> {
        Some(ide_ui_lsp::agent_language(self.context().lsp(), root))
    }

    fn app_tools(&self, root: &Path, thread: &str) -> Option<ide_agent::AppTools> {
        crate::mcp::for_own_agent(root, thread)
    }

    fn show_agent_settings(&self, mtm: MainThreadMarker) {
        ide_ui_settings::show_agent(self.context().settings(), mtm);
    }

    fn unsaved_documents(&self) -> Vec<PathBuf> {
        crate::editor::unsaved_below(self.context().editor(), Path::new("/"))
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
        crate::editor::unsaved_buffers(self.context().editor(), root)
            .into_iter()
            .map(|(path, text)| (path, text.into_bytes()))
            .collect()
    }

    fn take_back_buffers(&self, window: WorkspaceId, buffers: Vec<(PathBuf, Vec<u8>)>) {
        if let Some(c) = self.window(window) {
            crate::editor::take_back_buffers(c.context().editor(), &c, buffers);
        }
    }

    fn excerpt(
        &self,
        window: WorkspaceId,
        path: &Path,
        lines: std::ops::Range<usize>,
    ) -> Option<(Retained<NSView>, f64)> {
        crate::editor::excerpt_in(self.context().editor(), window, path, lines)
    }

    fn excerpt_closing(&self, view: &NSView, then: Box<dyn FnOnce(bool)>) {
        crate::editor::excerpt_closing(view, then);
    }

    fn excerpt_closed(&self, view: &NSView) {
        crate::editor::excerpt_closed(view);
    }
}

impl ide_ui_lsp::EditorsHost for AppHost {
    fn find_editor(&self, serial: ide_ui_lsp::EditorSerial) -> Option<Box<dyn ide_ui_lsp::editor::Editor>> {
        crate::editor::find_editor(self.context().editor(), serial).map(crate::editor::lsp_editor)
    }

    fn all_editors(&self) -> Vec<Box<dyn ide_ui_lsp::editor::Editor>> {
        let open = self.context().editors().live();
        open.into_iter().map(crate::editor::lsp_editor).collect()
    }

    fn editor_in(&self, window: WorkspaceId, path: &Path) -> Option<Box<dyn ide_ui_lsp::editor::Editor>> {
        let controller = self.window(window)?;
        crate::editor::editor_for(self.context().editor(), &controller, path).map(crate::editor::lsp_editor)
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

    fn is_copy(&self, folder: &Path) -> bool {
        ide_remote::registry::bin_for(folder).is_some()
    }

    fn prettier_there(&self, root: &Path) -> Option<std::sync::Arc<dyn ide_ui_lsp::FormatThere>> {
        crate::remote::prettier_there(root)
    }
}

impl ide_ui_lsp::Host for AppHost {
    fn show_hierarchy(&self, window: WorkspaceId, hierarchy: ide_ui_lsp::Hierarchy) {
        if let Some(controller) = self.window(window) {
            controller.folder().show_hierarchy(hierarchy);
        }
    }

    fn license_dialog(&self) -> Option<ide_ui_lsp::LicenseDialog> {
        Some(|_, tool| MainThreadMarker::new().is_some_and(|mtm| ide_ui_settings::ask_license(mtm, tool)))
    }

    fn tools_changed(&self) {
        ide_ui_settings::tools_changed(self.context().settings());
    }

    fn extensions_changed(&self) {
        ide_ui_extensions::changed();
    }

    fn is_trusted(&self, folder: &Path) -> bool {
        crate::trust::is_trusted_from(self.back(), folder)
    }

    fn secrets(&self) -> Option<std::sync::Arc<dyn ide_secrets::SecretStore>> {
        Some(self.context().secrets().store())
    }

    fn tell_server(&self, folder: &Path, runs: bool) -> Box<dyn FnOnce() + Send> {
        language_servers::tell(&self.context(), folder.to_path_buf(), runs)
    }

    fn show_tools_page(&self) {
        if let Some(mtm) = MainThreadMarker::new() {
            ide_ui_settings::show_languages(self.context().settings(), mtm);
        }
    }

    fn defer(&self, key: ide_ui_common::defer::Key, job: Box<dyn FnOnce()>) {
        crate::defer::hand_in(self.back(), key, job);
    }
}
