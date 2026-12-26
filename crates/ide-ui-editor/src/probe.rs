//! The crate's one surface for the app's self-test: what it reads of an editor as plain data, and what it does with
//! one through the code the commands run. The hooks behind it live in each file's `selftest_probe` module.

pub use crate::selftest_probe::*;

/// Folds and further carets.
pub mod folds {
    pub use crate::fold::{
        click as click_fold, fold_all, fold_at_cursor, folded, from_server, gutter, laid_out_lines, placeholders,
        toggle as toggle_fold, unfold_all,
    };
    pub use crate::multi::{add_next_occurrence, add_vertical, carets, column, copied, paste_text, set as set_carets};
}

/// Blame beside the line and in its column.
#[cfg(feature = "blame")]
pub mod blame {
    pub use crate::blame::{dismiss, line, popover_texts, show_for_cursor};
    pub use crate::blame_column::shown as column;
}

/// Markdown's commands, pastes, exports and format bar.
pub mod markdown {
    pub use crate::markdown::selftest_probe::*;
}

/// The insets between the lines: inlay hints, lenses and their rotor.
#[cfg(feature = "lsp")]
pub mod insets {
    pub use crate::insets::selftest_probe::*;
}

/// Edit prediction: its providers and the proposals it shows.
#[cfg(feature = "prediction")]
pub mod predict {
    pub use crate::predict::provider::selftest_probe::*;
    pub use crate::predict::provider::{chosen, settings_changed};
    pub use crate::predict::selftest_probe::*;
}

/// Rewriting the selection with a model.
#[cfg(feature = "rewrite")]
pub mod rewrite {
    pub use crate::rewrite::selftest_probe::*;
}
