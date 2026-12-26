//! The editor tab of a workspace: a TextKit 2 text view over one document of the model in `ide-document`, with syntax
//! colours, folds, further carets, Vim's keys (E105), change marks against the last commit, the bar about a file
//! changed on disk, and Markdown's format commands.
//!
//! The app installs a [`Host`], which holds the editors' [`State`]; the editor reaches the rest of its workspace through
//! `ide_ui_common::workspace_host`. Language servers, edit prediction, rewriting with a model, blame, the minimap,
//! Sticky Scroll, exports and dictation are features. Without `lsp` the crate starts no server and no formatter: the
//! modules below `off` then stand in for the parts left out, so that the rest of the editor calls them all the same.
//!
//! The modules form layers without a cycle, each knowing only those below it:
//!
//! 1. Without an editor: `util`, `keys`, `style`, `followers` and the like, and in `held` and `prediction` the state each
//!    part keeps in an editor.
//! 2. `view`: the text view with that state in its ivars, in step with its document, and the trait `Parts`, through which
//!    the view and the lower parts tell those above them.
//! 3. `host` and `editors`: the app's side and the open editors.
//! 4. The parts, such as `highlight`, `fold`, `insets`, `changes`, `saving`, `vim`, `predict` and `rewrite`: each is
//!    functions over the view.
//! 5. `wiring`, which implements `Parts` and lists what follows the text; `actions` and `wired`, the view's subclasses that
//!    hand AppKit's calls to the parts.
//! 6. `opening`, `excerpt`, `settings_change` and `api`: what makes editors and what the app calls.

mod actions;
#[cfg(feature = "syntax")]
mod answers;
mod api;
mod auto_save;
#[cfg(feature = "blame")]
mod blame;
#[cfg(not(feature = "blame"))]
#[path = "off/blame.rs"]
mod blame;
#[cfg(feature = "blame")]
mod blame_column;
#[cfg(not(feature = "blame"))]
#[path = "off/blame_column.rs"]
mod blame_column;
mod bounds;
mod changes;
mod closing;
mod columns;
mod compare;
mod conflict;
mod container;
mod context_menu;
mod controls;
mod diff_marks;
mod editing;
mod editors;
mod encoding;
mod excerpt;
mod excerpt_scroll;
mod file;
mod file_history;
mod fold;
mod followers;
#[cfg(feature = "lsp")]
mod gaps;
#[cfg(not(feature = "lsp"))]
#[path = "off/gaps.rs"]
mod gaps;
mod held;
mod highlight;
mod host;
mod indent;
#[cfg(feature = "lsp")]
mod inset_fragment;
#[cfg(feature = "lsp")]
pub mod insets;
#[cfg(not(feature = "lsp"))]
#[path = "off/insets.rs"]
mod insets;
pub mod keys;
mod late;
#[cfg(feature = "lsp")]
mod lenses;
mod line_colours;
#[cfg(feature = "lsp")]
mod line_diagnostics;
#[cfg(not(feature = "lsp"))]
#[path = "off/line_diagnostics.rs"]
mod line_diagnostics;
mod lines;
mod local_history;
mod long_lines;
#[cfg(feature = "lsp")]
mod lsp;
#[cfg(not(feature = "lsp"))]
#[path = "off/lsp.rs"]
mod lsp;
#[cfg(feature = "lsp")]
mod lsp_editor;
pub mod markdown;
pub mod memory;
#[cfg(feature = "minimap")]
mod minimap;
#[cfg(not(feature = "minimap"))]
#[path = "off/minimap.rs"]
mod minimap;
mod multi;
mod on_disk;
mod opening;
mod output;
mod overlay;
#[cfg(feature = "syntax")]
mod package_colours;
mod permalink;
mod place;
#[cfg(feature = "prediction")]
pub mod predict;
#[cfg(not(feature = "prediction"))]
#[path = "off/predict.rs"]
mod predict;
#[cfg(feature = "prediction")]
mod prediction;
#[cfg(feature = "selftest")]
pub mod probe;
mod reading;
mod recovery;
mod resync;
#[cfg(feature = "rewrite")]
pub mod rewrite;
#[cfg(not(feature = "rewrite"))]
#[path = "off/rewrite.rs"]
mod rewrite;
mod ruler;
mod saving;
mod scrolling;
mod selection;
#[cfg(feature = "selftest")]
mod selftest_probe;
mod settings_change;
#[cfg(feature = "sticky")]
mod sticky;
#[cfg(not(feature = "sticky"))]
#[path = "off/sticky.rs"]
mod sticky;
#[cfg(feature = "syntax")]
mod structure;
#[cfg(not(feature = "syntax"))]
#[path = "off/structure.rs"]
mod structure;
mod style;
mod unsaved;
mod util;
mod view;
mod viewport;
mod vim;
mod whereabouts;
mod whitespace;
mod wired;
mod wiring;
mod wrapping;

pub use api::{
    Caret, attach_restored, bring_back, caret, check_disk, check_disk_below, check_recovered, closing, discard_changes,
    files_changed, git_changed, has_unsaved, keep_copies, may_close, new_untitled, open_recovered, open_tab,
    pending_copies, quit, resolve_git_conflicts, reveal, reveal_position, set_beside, settled, store_copies,
    tab_document, unsaved_in, with_opened,
};
#[cfg(feature = "blame")]
pub use blame::{at_line_end as blame_at_line_end, set_line_end as set_blame_at_line_end, with_view_items};
pub use closing::{confirm_quit, save_below, save_every, unsaved_below};
pub use columns::redraw_gutter;
pub use compare::Comparison;
pub use editors::{
    all_editors, editor_for, editor_of_tab, find_editor, focused_editor, tab_key, tab_of, tab_title, unsaved_buffers,
    unsaved_texts,
};
pub use excerpt::{Excerpt, excerpt, excerpt_closed, excerpt_closing};
pub use excerpt_scroll::on_excerpt_saved;
pub use fold::hidden_by_fold;
pub use host::{
    CopiesHost, DiskHost, EventsHost, Host, LineCoverage, LineMarks, NoCopies, PreviewsHost, Settings, SettingsHost,
    StateHost, Style, TestMark, Tools, ToolsHost, install,
};
#[cfg(feature = "lsp")]
pub use lsp_editor::lsp_editor;
pub use markdown::{format_menu, open_in_splat_item, open_in_splat_menu_item, paste_plain_item, preview_item};
pub use output::show_text;
pub use overlay::follow as follow_overlay;
pub use place::{byte_y, byte_y_near, laid_out_line_rect, line_rect, top_byte, utf16_in};
pub use reading::{read_of, take_back_buffers};
pub use recovery::QuitCopies;
pub use settings_change::{FONT_MAX, FONT_MIN, apply as settings_changed, apply_all as all_settings_changed};
pub use settings_change::{holds as holds_keyboard, zoom};
pub use style::{code_font, palette_color};
pub use unsaved::{Again, Answer};
pub use util::display_name;
pub use view::{EditorTextView, State, Then, find_editor_in};
pub use whereabouts::{Whereabouts, return_to, whereabouts};
