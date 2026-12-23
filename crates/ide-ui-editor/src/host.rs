//! The app as the editors reach it: their state and settings, the copies of unsaved text, the unsaved mark of a tab and
//! what else follows an editor; the rest of a workspace they reach through `ide_ui_common::workspace_host`. What an app
//! with a debugger, tests and a navigation history adds is in [`Tools`].

use std::path::Path;
use std::rc::Rc;

use ide_document::Change;
use ide_document::recovery::Recovery;
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workspace_host::{TabId, TabKind, Tabs, Workspace, WorkspaceId};
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSMenu, NSMenuItem, NSView, NSWindow};
use objc2_foundation::NSRect;

use crate::followers::{Follower, Turn};
use crate::view::EditorTextView;
use crate::{State, display_name};

/// The settings every app's editors read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// The size of the code font in points.
    pub font_size: f64,
    /// Whether editors take Vim's keys (E105).
    pub vim_mode: bool,
    /// Whether Vim's unnamed register is the system pasteboard.
    pub vim_clipboard: bool,
    /// Whether spaces, tabs and line ends show.
    pub show_whitespace: bool,
    /// Whether long lines wrap at the editor's width in a new editor; Markdown wraps always.
    pub wrap: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            font_size: 13.0,
            vim_mode: false,
            vim_clipboard: false,
            show_whitespace: false,
            wrap: false,
        }
    }
}

/// How an app's editor tabs look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// The kind of the editors' tabs.
    pub tab: TabKind,
    /// The kind of the tabs that compare a file with its editor.
    pub comparison: TabKind,
    /// A file opens in one tab whatever path led to it: its tab's key is its canonical path, else the path as given.
    pub canonical_paths: bool,
    /// Every Markdown editor has the format bar above its text and room for a view beside it; else the app's window
    /// holds one bar and shows the preview in a pane of its own.
    pub own_format_bar: bool,
    /// The text view takes no inset from the window's bars, which an editor below them would keep as an offset.
    pub fixed_insets: bool,
    /// The context menu of a Markdown document builds its Format menu anew and offers Splat; else it copies the menu
    /// bar's, with its shortcuts.
    pub splat_in_context_menu: bool,
    /// Lines whose colours are painted after TextKit drew them are marked for drawing again, as a change of rendering
    /// attributes alone leaves their drawing as it was; it costs a redraw of those lines on every keystroke.
    pub redraw_painted_lines: bool,
}

/// Why no copy of unsaved text can be written now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoCopies {
    /// The key they are sealed with has not come yet; it is asked for again later.
    Waiting,
    /// There is none for the session, for this reason.
    Never(String),
}

/// What wants the editor of a file that is still being read.
pub type Then = Box<dyn FnOnce(&EditorTextView)>;

/// The editors' state, which the app keeps.
pub trait StateHost {
    /// The editors' state in the running app.
    fn state(&self) -> Rc<State>;
}

/// How editors look and behave in this app.
pub trait SettingsHost {
    /// How the app's editor tabs look.
    fn style(&self) -> Style;
    /// The editors' settings as the user chose them.
    fn settings(&self) -> Settings;
    /// Keeps the user's choice of Vim's keys.
    fn set_vim_mode(&self, on: bool);
    /// Keeps the user's choice of showing whitespace.
    fn set_show_whitespace(&self, on: bool);
    /// Whether brackets take colours by their depth, and red without a partner (E351).
    fn bracket_colors(&self) -> bool {
        true
    }
}

/// What the app keeps of texts beside their files: the copies of unsaved ones and the local history.
pub trait CopiesHost {
    /// Where the copies of unsaved text against a crash go and how they are sealed, without waiting for a key; asked
    /// once for the session, unless the answer is [`NoCopies::Waiting`].
    fn copies(&self) -> Result<Recovery, NoCopies>;
    /// Runs `then` with the editor of `path` once the app restored it, if it is restoring that tab; gives it back
    /// otherwise.
    fn when_restored(&self, _workspace: WorkspaceId, _path: &Path, then: Then) -> Result<(), Then> {
        Err(then)
    }
    /// Where the local history of files goes (E347), the same for the whole session so that every save shares its
    /// order of writes (see [`State::local_history`]); `None` for an app without one.
    fn history(&self) -> Option<ide_document::history::History> {
        None
    }
}

/// How the app reads and writes a file whose folder or encoding is not the usual one.
pub trait DiskHost {
    /// What writes `path` on the server of the remote workspace whose copy it is in (E211); `None` for a file of this
    /// Mac.
    fn store(&self, _path: &Path) -> Option<std::sync::Arc<dyn ide_document::Store>> {
        None
    }
    /// The encoding the user chose for `path`, which it opens in from then on (E346).
    fn charset(&self, _path: &Path) -> Option<ide_document::Charset> {
        None
    }
    /// Keeps `charset` as the user's choice for `path`, or forgets it for `None`.
    fn set_charset(&self, _path: &Path, _charset: Option<ide_document::Charset>) {}
}

/// What the app hears of an editor and shows of it in its tab.
pub trait EventsHost {
    /// Shows on `tab` whether its text has unsaved changes.
    fn set_tab_dirty(&self, workspace: WorkspaceId, tab: TabId, dirty: bool);
    /// An editor wrote `path`, as the file list and the Git panel follow; `renamed` when it is the document's new name.
    fn saved(&self, workspace: WorkspaceId, path: &Path, renamed: bool);
    /// The user opened `path` in `editor`, as a Markdown file's preview beside it follows when the user wants that.
    fn opened(&self, _workspace: WorkspaceId, _editor: EditorSerial, _path: &Path) {}
    /// The text of `editor`, whose file is `path`, changed, which a preview beside it follows.
    fn edited(&self, _editor: EditorSerial, _path: Option<&Path>) {}
    /// The editor `editor` is about to close, as its preview goes with it.
    fn closing(&self, _editor: EditorSerial) {}
    /// The user settled the git conflicts of `path` in `workspace` (E345): the Git panel stages `content`, the bytes
    /// the bar checked, whatever the file holds by now, or for `None` the file as its own "resolved" does; nothing in
    /// an app without one.
    fn stage_resolved(&self, _workspace: WorkspaceId, _path: &Path, _content: Option<Vec<u8>>) {}
    fn tab_title(&self, path: &Path) -> String {
        display_name(path)
    }
}

/// The previews the app shows for an editor.
pub trait PreviewsHost {
    /// "Vorschau daneben ein-/ausblenden" in the document of `editor`.
    fn toggle_preview(&self, _workspace: WorkspaceId, _editor: EditorSerial) {}
    fn preview_shown(&self, _editor: EditorSerial) -> bool {
        false
    }
    /// Adds `view` as the workspace's preview tab, which the next one replaces unless the user edits or keeps it.
    fn add_preview_tab(
        &self,
        workspace: WorkspaceId,
        key: Option<String>,
        title: &str,
        view: Retained<NSView>,
    ) -> Option<TabId> {
        let workspace = Workspace::new(workspace);
        let cx = state();
        let replaced = crate::opening::take_preview(&cx, &workspace);
        let added = workspace.add_tab(style().tab, key.clone(), title, view);
        if let Some(old) = replaced {
            workspace.close_tab(old);
        }
        if let (Some(added), Some(key)) = (added, key) {
            cx.previews.borrow_mut().insert(workspace.id(), (added, key));
        }
        added
    }
}

/// What an app with a debugger, tests and a navigation history adds.
pub trait ToolsHost {
    /// What the app's debugger, tests and history do in an editor.
    fn tools(&self) -> &dyn Tools {
        &NoTools
    }
}

/// What the editors need of the app beyond the workspace they are a tab of.
pub trait Host: StateHost + SettingsHost + CopiesHost + DiskHost + EventsHost + PreviewsHost + ToolsHost {}

impl<T: StateHost + SettingsHost + CopiesHost + DiskHost + EventsHost + PreviewsHost + ToolsHost> Host for T {}

/// How the debugger marks the lines of one editor, gathered once per drawing; lines count from 0.
pub trait LineMarks {
    /// Whether the program is paused at `line`.
    fn is_paused(&self, line: usize) -> bool;
    /// Draws the breakpoint of `line` in `rect`; whether there is one that fills it.
    fn draw(&self, line: usize, rect: NSRect) -> bool;
    /// Draws the arrow of the paused line in `rect`.
    fn draw_paused_arrow(&self, rect: NSRect);
}

/// What the last test run with coverage says of the lines of one editor, gathered once per drawing; lines count from 0.
pub trait LineCoverage {
    /// Whether a test ran `line`; `None` for a line the report does not count.
    fn at(&self, line: usize) -> Option<bool>;
    /// Whether the file changed since the run, which shows its marks grey.
    fn stale(&self) -> bool;
}

/// The symbol of a test beside its line.
pub struct TestMark {
    /// The SF Symbol.
    pub symbol: &'static str,
    pub description: &'static str,
    pub color: Retained<NSColor>,
}

/// What a debugger, a test panel, a navigation history and other tools of an app do in an editor; lines count from 0.
pub trait Tools {
    /// The cursor of `view` moved, or with `focus` the view took the keyboard.
    fn moved(&self, _view: &EditorTextView, _focus: bool) {}
    /// `change` was made in the text of `view`, as the breakpoints of its file follow.
    fn changed(&self, _view: &EditorTextView, _change: &Change) {}
    /// How the debugger marks the lines of `view`.
    fn line_marks(&self, _view: &EditorTextView) -> Option<Box<dyn LineMarks>> {
        None
    }
    /// The debugger's menu for the number of `line`.
    fn gutter_menu(&self, _view: &EditorTextView, _line: usize) -> Option<Retained<NSMenu>> {
        None
    }
    /// The entries of the test at `line` for that menu.
    fn test_items(&self, _view: &EditorTextView, _line: usize) -> Vec<Retained<NSMenuItem>> {
        Vec::new()
    }
    /// Runs the test at `line`, or debugs it; whether there is one.
    fn run_test(&self, _view: &EditorTextView, _line: usize, _debugging: bool) -> bool {
        false
    }
    /// The mark of the test at `line`.
    fn test_mark(&self, _view: &EditorTextView, _line: usize) -> Option<TestMark> {
        None
    }
    /// The lines of `view` the last test run with coverage ran, unless the user hid them (E350).
    fn coverage(&self, _view: &EditorTextView) -> Option<Box<dyn LineCoverage>> {
        None
    }
    /// Whether the gutter of `view` shows a test's symbol at any line, which then needs the room for it.
    fn has_tests(&self, _view: &EditorTextView) -> bool {
        false
    }
    /// Sets or clears the breakpoint of `line`; whether it did.
    fn toggle_breakpoint(&self, _view: &EditorTextView, _line: usize) -> bool {
        false
    }
    fn paused_line(&self, _view: &EditorTextView) -> Option<usize> {
        None
    }
    /// Draws the band of the paused line.
    fn draw_paused_line(&self, _view: &EditorTextView) {}
    /// Whether execution stopped in the file of `view`.
    fn is_paused(&self, _view: &EditorTextView) -> bool {
        false
    }
    /// Shows the debugger's value at UTF-16 offset `index`; whether a value was shown.
    fn hover(&self, _view: &EditorTextView, _index: usize) -> bool {
        false
    }
    /// The new editor `view` is complete, as its debugger's VoiceOver rotor follows.
    fn attached(&self, _view: &EditorTextView) {}
    /// Whether the app's menu item `item` applies to `view`; `None` for items that are not the app's.
    fn validate(&self, _view: &EditorTextView, _item: &NSMenuItem) -> Option<bool> {
        None
    }
    /// Opens the page that `view` edits in the app's browser.
    fn open_page(&self, _view: &EditorTextView) {}
    /// Whether the user trusts the folder `root`.
    fn is_trusted(&self, _root: &Path) -> bool {
        false
    }
    /// The settings of edit prediction changed, or the account they show.
    fn prediction_changed(&self) {}
    /// Shows the settings of edit prediction.
    fn show_prediction_settings(&self) {}
    /// The settings window, for a sheet.
    fn settings_window(&self) -> Option<Retained<NSWindow>> {
        None
    }
}

/// An app without such tools.
struct NoTools;

impl Tools for NoTools {}

ide_ui_common::host_slot! {
    /// Makes `host` the app the editors belong to; once, before the first editor opens.
    pub fn install(Host);
    fn host() expects "the app installs its editor host before the first editor";
}

pub(crate) fn settings_host() -> &'static dyn SettingsHost {
    host()
}

pub(crate) fn copies_host() -> &'static dyn CopiesHost {
    host()
}

pub(crate) fn disk_host() -> &'static dyn DiskHost {
    host()
}

pub(crate) fn events_host() -> &'static dyn EventsHost {
    host()
}

pub(crate) fn previews_host() -> &'static dyn PreviewsHost {
    host()
}

pub(crate) fn tools() -> &'static dyn Tools {
    host().tools()
}

pub(crate) fn style() -> Style {
    host().style()
}

/// "Vorschau daneben ein-/ausblenden" in the document of `view`.
pub(crate) fn toggle_preview(view: &EditorTextView) {
    if let Some(workspace) = view.workspace() {
        host().toggle_preview(workspace.id(), view.serial());
    }
}

/// The editors' state in the running app.
pub(crate) fn state() -> Rc<State> {
    host().state()
}

/// The local history of the app's session; `None` without one or while no app installed a host, as in the crate's
/// tests.
pub(crate) fn local_history() -> Option<ide_document::history::History> {
    HOST.get()?.history()
}

/// The editors' settings, or the defaults while no app installed a host, as in the crate's tests.
pub(crate) fn settings() -> Settings {
    HOST.get().map(|host| host.settings()).unwrap_or_default()
}

/// Whether brackets take colours by their depth; so while no app installed a host.
pub(crate) fn bracket_colors() -> bool {
    HOST.get().is_none_or(|host| host.bracket_colors())
}

/// The language servers take each edit, and the whole text after a restart.
pub(crate) const SERVERS: Follower = Follower::each(
    ide_core::signpost::name!("edit: notify"),
    Turn::Announce,
    |view, change| {
        crate::lsp::changed(view, change);
    },
)
.restarting(|view| {
    crate::lsp::opened(view);
});

/// The app's tools beside the editor, such as the debugger's breakpoints, take each edit.
pub(crate) const TOOLS: Follower = Follower::each(
    ide_core::signpost::name!("edit: tools"),
    Turn::Announce,
    |view, change| tools().changed(view, change),
);

/// A preview and a project search that show unsaved text hear of it.
pub(crate) const READERS: Follower =
    Follower::once(ide_core::signpost::name!("edit: readers"), Turn::Announce, |view, _| {
        edited(view)
    })
    .restarting(edited);

pub(crate) fn edited(view: &EditorTextView) {
    host().edited(view.serial(), view.document().path());
}
