//! What each part of the editor keeps, in the view or for all editors, as plain types that know no editor; what a part
//! does with them is in the module of its name.

#[cfg(feature = "blame")]
pub(crate) mod blame;
pub(crate) mod carets;
pub(crate) mod changes;
pub(crate) mod conflict;
#[cfg(feature = "lsp")]
pub(crate) mod diagnostics;
pub(crate) mod excerpt;
pub(crate) mod folds;
pub(crate) mod format_bar;
pub(crate) mod indent;
pub(crate) mod indents;
#[cfg(feature = "lsp")]
pub(crate) mod lenses;
pub(crate) mod order;
pub(crate) mod outcome;
pub(crate) mod paint;
pub(crate) mod recovery;
#[cfg(feature = "rewrite")]
pub(crate) mod rewrite;
pub(crate) mod shared;
#[cfg(feature = "syntax")]
pub(crate) mod structure;
pub(crate) mod viewport;
pub(crate) mod vim;
pub(crate) mod writes;
