//! The app as the editors' host: it answers from the app context and adds the debugger, the tests, the navigation
//! history and the previews (E204).

use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;

use ide_core::settings::{Key, Settings as Stored, State as Remembered, StateKey, keys};
use ide_document::Change;
use ide_document::recovery::Recovery;
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workbench::window_of;
use ide_ui_common::workspace_host::{Workspace, WorkspaceId};
use ide_ui_debug::model::breakpoints::Look;
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::sel;
use objc2_app_kit::{NSMenu, NSMenuItem, NSView, NSWindow};
use objc2_foundation::NSRect;
use splat_i18n::tf;

use ide_ui_editor::keys::AutoSave;
use ide_ui_editor::{
    EditorTextView, LineMarks, NoCopies, Settings, State, Style, TestMark, Then, Tools, display_name, find_editor_in,
    with_opened,
};

use crate::window::Back;
use crate::window::{AppContext, EditorWindow};
use crate::window::{TabId, TabKind, WindowController};

/// Follows the settings `names` in every editor of `cx` and, with the size of their text, in its previews.
pub(crate) fn settings_changed(cx: &AppContext, names: &[String]) {
    ide_ui_editor::settings_changed(cx.editor(), names);
    if names
        .iter()
        .any(|name| name == ide_ui_lsp::keys::CODE_LENS.declared().name)
    {
        ide_ui_lsp::lens::settings_changed(cx.lsp());
    }
    if names.iter().any(|name| name == keys::FONT_SIZE.declared().name) {
        crate::preview::font_size_changed(cx, Stored::load_user().get(&keys::FONT_SIZE));
        ide_ui_git::diff_font_size_changed();
    }
    ide_ui_git::settings_changed(names);
}

/// The encoding the user chose for each file by its path (E346); a file without an entry opens as UTF-8 or UTF-16.
const FILE_ENCODINGS: StateKey<BTreeMap<String, String>> = StateKey::new("fileEncodings", BTreeMap::new);

/// The editors' host, which holds the way back to the app context, so the editors look nothing up (E143).
pub(crate) struct EditorHost(Back);

impl EditorHost {
    /// Installs the host once the app context exists, before any window opens.
    pub(crate) fn install(back: Back) {
        ide_ui_editor::install(Box::leak(Box::new(EditorHost(back))));
    }

    fn window(&self, workspace: WorkspaceId) -> Option<Retained<WindowController>> {
        self.0.with(|cx| cx.windows().get(window_of(workspace).get()))?
    }

    fn editor(&self, serial: EditorSerial) -> Option<Retained<EditorTextView>> {
        self.0.with(|cx| find_editor_in(cx.editor(), serial))?
    }

    /// Tells the user when `written`, the outcome of changing `key`, was not kept, and has the editors, which took the
    /// change already, follow the setting again.
    fn stored(&self, what: &str, key: &Key<bool>, written: std::io::Result<()>) {
        if ide_ui_common::unsaved::kept(what, written) {
            return;
        }
        let (back, names) = (self.0.clone(), [key.declared().name.to_string()]);
        crate::util::main_soon(move || {
            back.with(|cx| settings_changed(cx, &names));
        });
    }
}

impl ide_ui_editor::StateHost for EditorHost {
    fn state(&self) -> Rc<State> {
        self.0.with(|cx| cx.editor().clone()).unwrap_or_default()
    }
}

impl ide_ui_editor::SettingsHost for EditorHost {
    fn style(&self) -> Style {
        Style {
            tab: TabKind::Editor,
            comparison: TabKind::Diff,
            canonical_paths: false,
            own_format_bar: false,
            fixed_insets: false,
            splat_in_context_menu: false,
            redraw_painted_lines: true,
        }
    }

    fn settings(&self) -> Settings {
        let stored = Stored::load_user();
        Settings {
            font_size: stored.get(&keys::FONT_SIZE),
            vim_mode: stored.get(&ide_ui_editor::keys::VIM_MODE),
            vim_clipboard: stored.get(&ide_ui_editor::keys::VIM_CLIPBOARD),
            show_whitespace: stored.get(&ide_ui_editor::keys::SHOW_WHITESPACE),
            wrap: stored.get(&ide_ui_editor::keys::WRAP_LINES),
            sticky_lines: stored.get(&ide_ui_editor::keys::STICKY_SCROLL_LINES),
        }
    }

    fn set_vim_mode(&self, on: bool) {
        let written = Stored::load_user().set(&ide_ui_editor::keys::VIM_MODE, &on);
        self.stored("saving the Vim mode", &ide_ui_editor::keys::VIM_MODE, written);
    }

    fn set_show_whitespace(&self, on: bool) {
        let written = Stored::load_user().set(&ide_ui_editor::keys::SHOW_WHITESPACE, &on);
        self.stored(
            "saving the whitespace setting",
            &ide_ui_editor::keys::SHOW_WHITESPACE,
            written,
        );
    }

    fn bracket_colors(&self) -> bool {
        Stored::load_user().get(&ide_ui_editor::keys::BRACKET_COLORS)
    }

    fn auto_save(&self) -> AutoSave {
        Stored::load_user().get(&ide_ui_editor::keys::AUTO_SAVE)
    }
}

impl ide_ui_editor::CopiesHost for EditorHost {
    fn copies(&self) -> Result<Recovery, NoCopies> {
        Ok(Recovery::in_data_dir())
    }

    fn when_restored(&self, workspace: WorkspaceId, path: &Path, then: Then) -> Result<(), Then> {
        match self.window(workspace) {
            Some(controller) => controller.restoring().when_restored_editor(path, then),
            None => Err(then),
        }
    }

    fn history(&self) -> Option<ide_document::history::History> {
        self.0
            .with(|cx| cx.editor().local_history(ide_document::history::History::in_data_dir))
    }
}

impl ide_ui_editor::DiskHost for EditorHost {
    fn store(&self, path: &Path) -> Option<std::sync::Arc<dyn ide_document::Store>> {
        ide_ui_remote::store_of(path)
    }

    fn charset(&self, path: &Path) -> Option<ide_document::Charset> {
        let chosen = Remembered::load_user().get(&FILE_ENCODINGS);
        chosen
            .get(path.to_string_lossy().as_ref())
            .and_then(|name| ide_document::Charset::named(name))
    }

    fn set_charset(&self, path: &Path, charset: Option<ide_document::Charset>) {
        let mut state = Remembered::load_user();
        let mut chosen = state.get(&FILE_ENCODINGS);
        let key = path.to_string_lossy().into_owned();
        match charset {
            Some(charset) => chosen.insert(key, charset.name().to_string()),
            None => chosen.remove(&key),
        };
        if let Err(error) = state.set(&FILE_ENCODINGS, &chosen) {
            crate::diag::report("keeping the encoding of a file", error);
        }
    }
}

impl ide_ui_editor::EventsHost for EditorHost {
    fn set_tab_dirty(&self, workspace: WorkspaceId, tab: TabId, dirty: bool) {
        if let Some(controller) = self.window(workspace) {
            controller.tabs().set_dirty(tab, dirty);
        }
    }

    fn saved(&self, workspace: WorkspaceId, path: &Path, renamed: bool) {
        if renamed {
            crate::window::record::changed();
        }
        if let Some(controller) = self.window(workspace) {
            crate::worktrees::file_saved(&controller, path);
        }
    }

    fn opened(&self, _workspace: WorkspaceId, editor: EditorSerial, _path: &Path) {
        if let Some(view) = self.editor(editor) {
            crate::window::markdown::opened(&view);
            self.0.with(|cx| crate::terminal::editor_opened(cx, &view));
        }
    }

    fn edited(&self, editor: EditorSerial, path: Option<&Path>) {
        self.0.with(|cx| crate::preview::edited(cx, editor));
        if let Some(path) = path {
            crate::window::buffer_edited(path);
        }
    }

    fn closing(&self, editor: EditorSerial) {
        if let Some(view) = self.editor(editor) {
            crate::preview::close_beside(&view, true);
        }
    }

    fn stage_resolved(&self, workspace: WorkspaceId, path: &Path, content: Option<Vec<u8>>) {
        if let Some(controller) = self.window(workspace) {
            self.0
                .with(|cx| ide_ui_git::stage_resolved(cx.git(), &*controller, path, content));
        }
    }

    fn offers_file_history(&self, workspace: WorkspaceId, path: &Path) -> bool {
        let git = self.0.with(|cx| cx.git().clone());
        git.is_some_and(|git| ide_ui_git::offers_file_history(&git, &Workspace::new(workspace), path))
    }

    fn show_file_history(&self, workspace: WorkspaceId, path: &Path) {
        if let Some(git) = self.0.with(|cx| cx.git().clone()) {
            ide_ui_git::show_file_history(&git, &Workspace::new(workspace), path);
        }
    }

    fn tab_title(&self, path: &Path) -> String {
        let name = display_name(path);
        match crate::worktrees::tree_of(path) {
            Some(tree) => {
                let short = tree.branch.strip_prefix("thread/").unwrap_or(&tree.branch).to_string();
                tf("{} · Worktree {}", &[&name, &short])
            }
            None => name,
        }
    }
}

impl ide_ui_editor::PreviewsHost for EditorHost {
    fn toggle_preview(&self, _workspace: WorkspaceId, editor: EditorSerial) {
        if let Some(view) = self.editor(editor) {
            crate::preview::toggle_beside(&view);
        }
    }

    fn preview_shown(&self, editor: EditorSerial) -> bool {
        self.editor(editor).is_some_and(|view| {
            view.controller()
                .is_some_and(|controller| crate::preview::is_beside(&controller, &view))
        })
    }

    fn add_preview_tab(
        &self,
        workspace: WorkspaceId,
        key: Option<String>,
        title: &str,
        view: Retained<NSView>,
    ) -> Option<TabId> {
        Some(
            self.window(workspace)?
                .tabs()
                .add_preview(TabKind::Editor, key, title, view),
        )
    }
}

impl ide_ui_editor::ToolsHost for EditorHost {
    fn tools(&self) -> &dyn Tools {
        self
    }
}

/// Opens `path`, a file with git conflicts, in `controller`'s window with the bar that resolves them (E345).
pub(crate) fn resolve_conflicts(controller: &WindowController, path: &Path) {
    controller.tabs().open_file(path);
    with_opened(controller, path, ide_ui_editor::resolve_git_conflicts);
}

/// The breakpoints and the paused line of one editor.
struct Marks(crate::debug::GutterMarks);

impl LineMarks for Marks {
    fn is_paused(&self, line: usize) -> bool {
        self.0.at(line).1
    }

    fn draw(&self, line: usize, rect: NSRect) -> bool {
        let look: Option<Look> = self.0.at(line).0;
        crate::debug::draw_gutter_mark(look, rect)
    }

    fn draw_paused_arrow(&self, rect: NSRect) {
        crate::debug::draw_paused_arrow(rect);
    }
}

impl Tools for EditorHost {
    fn moved(&self, view: &EditorTextView, focus: bool) {
        crate::navigation::moved(view, focus);
    }

    fn changed(&self, view: &EditorTextView, change: &Change) {
        crate::debug::edited(view, change);
    }

    fn line_marks(&self, view: &EditorTextView) -> Option<Box<dyn LineMarks>> {
        Some(Box::new(Marks(crate::debug::gutter_marks(view))))
    }

    fn gutter_menu(&self, view: &EditorTextView, line: usize) -> Option<Retained<NSMenu>> {
        crate::debug::gutter_menu(view, line)
    }

    fn test_items(&self, view: &EditorTextView, line: usize) -> Vec<Retained<NSMenuItem>> {
        crate::tests_panel::gutter_items(view, line)
    }

    fn run_test(&self, view: &EditorTextView, line: usize, debugging: bool) -> bool {
        crate::tests_panel::gutter_click(view, line, debugging)
    }

    fn test_mark(&self, view: &EditorTextView, line: usize) -> Option<TestMark> {
        let state = crate::tests_panel::gutter_mark(view, line)?;
        let (name, description, color) = crate::tests_panel::state_symbol(state);
        let symbol = if state == ide_test::State::NotRun {
            "play.circle"
        } else {
            name
        };
        Some(TestMark {
            symbol,
            description,
            color,
        })
    }

    fn coverage(&self, view: &EditorTextView) -> Option<Box<dyn ide_ui_editor::LineCoverage>> {
        crate::tests_panel::coverage(view)
    }

    fn has_tests(&self, view: &EditorTextView) -> bool {
        crate::tests_panel::has_marks(view)
    }

    fn toggle_breakpoint(&self, view: &EditorTextView, line: usize) -> bool {
        crate::debug::gutter_click(view, line)
    }

    fn paused_line(&self, view: &EditorTextView) -> Option<usize> {
        crate::debug::paused_line(view)
    }

    fn draw_paused_line(&self, view: &EditorTextView) {
        crate::debug::draw_paused_line(view);
    }

    fn is_paused(&self, view: &EditorTextView) -> bool {
        crate::debug::paused_in(view)
    }

    fn hover(&self, view: &EditorTextView, index: usize) -> bool {
        crate::debug::hover(view, index)
    }

    fn attached(&self, view: &EditorTextView) {
        self.0.with(|cx| crate::debug::attach_rotor(view, cx.debug_rotors()));
    }

    fn validate(&self, view: &EditorTextView, item: &NSMenuItem) -> Option<bool> {
        page_item(view, item.action()).or_else(|| crate::preview::validate(view, item.action()))
    }

    fn open_page(&self, view: &EditorTextView) {
        let page = view.document().path().map(Path::to_path_buf);
        if let (Some(controller), Some(page)) = (view.controller(), page) {
            crate::site_preview::open(&controller, &page);
        }
    }

    fn is_trusted(&self, root: &Path) -> bool {
        crate::trust::is_trusted_from(&self.0, root)
    }

    fn prediction_changed(&self) {
        self.0.with(|cx| ide_ui_settings::prediction_changed(cx.settings()));
    }

    fn show_prediction_settings(&self) {
        if let Some(mtm) = objc2::MainThreadMarker::new() {
            self.0.with(|cx| ide_ui_settings::show_prediction(cx.settings(), mtm));
        }
    }

    fn settings_window(&self) -> Option<Retained<NSWindow>> {
        self.0.with(|cx| ide_ui_settings::window(cx.settings()))?
    }
}

fn page_item(view: &EditorTextView, action: Option<Sel>) -> Option<bool> {
    (action == Some(sel!(ideOpenPageInBrowserTab:)))
        .then(|| view.document().path().is_some_and(crate::site_preview::is_page))
}
