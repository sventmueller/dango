//! Tree-sitter's parse of a document, for its structure (E233) and the colours of its code (E552): the folds by syntax
//! nodes, the selection grown to the node around it and shrunk back, the outline of its symbols, the text objects of
//! the Vim mode (E373), and what each stretch of a line is, in the languages of [`Grammar`] and those embedded in them.
//!
//! A [`Syntax`] keeps one document's tree and the edits since; the parse runs elsewhere as a [`Job`], from the last tree
//! edited along with the document, and its [`Answer`] is tagged with the revision it parsed, so that an answer the
//! document has moved past brings no structure. Its [`Painted`] colours are tagged the same way; the lines a parse does
//! not colour follow as [`PaintJob`]s.

#![forbid(unsafe_code)]

mod colouring;
mod colours;
mod folds;
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzzing;
mod given;
mod grammar;
mod highlight;
mod objects;
mod outline;
mod parse;
mod position;
mod selection;
mod state;
mod structure;
#[cfg(test)]
mod tests;

pub use colouring::PaintJob;
pub use given::{GivenColours, GivenLines};
pub use grammar::Grammar;
pub use highlight::{Painted, Span};
pub use objects::{ObjectKind, Place, TextObject};
pub use outline::{Kind, Symbol};
pub use parse::{Answer, Job};
pub use state::{Discarded, Syntax};
pub use structure::Structure;
