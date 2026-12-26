//! The settings of the editors in the user's settings file.

use ide_core::settings::{Declared, Key, Sharing};
pub use ide_document::auto_save::AutoSave;

/// The settings this module declares, for the app's registry of every setting.
pub const SETTINGS: &[Declared] = &[
    SHOW_WHITESPACE.declared(),
    MINIMAP.declared(),
    BRACKET_COLORS.declared(),
    VIM_MODE.declared(),
    VIM_CLIPBOARD.declared(),
    DIAGNOSTICS_AT_LINE_END.declared(),
    STICKY_SCROLL_LINES.declared(),
    BLAME_AT_LINE_END.declared(),
    WRAP_LINES.declared(),
    AUTO_SAVE.declared(),
];

/// Shows spaces, tabs and whitespace at the end of lines in editors.
pub const SHOW_WHITESPACE: Key<bool> = Key::user("showWhitespace", Sharing::Shared, || false);

/// Whether editors show the minimap beside the text (E107).
pub const MINIMAP: Key<bool> = Key::user("minimap", Sharing::Shared, || false);

/// Whether editors colour brackets by their depth, and red where one certainly has no partner (E351).
pub const BRACKET_COLORS: Key<bool> = Key::user("bracketColors", Sharing::Shared, || true);

/// Whether editors use Vim's modes and keys (E106).
pub const VIM_MODE: Key<bool> = Key::user("vimMode", Sharing::Shared, || false);

/// Whether Vim's unnamed register is the clipboard too (E106).
pub const VIM_CLIPBOARD: Key<bool> = Key::user("vimClipboard", Sharing::Shared, || false);

/// Whether a line's most serious diagnostic shows at its end (E130).
pub const DIAGNOSTICS_AT_LINE_END: Key<bool> = Key::user("diagnosticsAtLineEnd", Sharing::Shared, || false);

/// How many header lines Sticky Scroll holds at the top of an editor, 0 for none (E108).
pub const STICKY_SCROLL_LINES: Key<usize> = Key::user("stickyScrollLines", Sharing::Shared, || 5);

/// Shows who changed the cursor's line last at its end, after the cursor rests there (E86).
pub const BLAME_AT_LINE_END: Key<bool> = Key::user("blameAtLineEnd", Sharing::Shared, || false);

/// Whether long lines wrap at the editor's width; Markdown wraps always.
pub const WRAP_LINES: Key<bool> = Key::user("wrapLines", Sharing::Shared, || false);

/// When editors save without being asked to (E562).
pub const AUTO_SAVE: Key<AutoSave> = Key::user("autoSave", Sharing::Shared, AutoSave::default);
