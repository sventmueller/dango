//! What the parts of the agent tab draw with (E99): the sizes and fonts of `style` at the text size the user chose,
//! formatting of ages and amounts, attributed text, Markdown with its formulas and diagrams, which Splat's hidden
//! renderer draws, pictures shown large over their tab, a watch for views coming into view, where a link goes, files
//! and terminal blocks from outside the project, the button that sends and stops, and stopping a turn only on purpose. The agent tabs hand its
//! [`State`] along.

pub mod attrs;
mod decoded;
pub mod enlarge;
pub mod figures;
pub mod format;
pub mod in_view;
pub mod links;
pub mod markdown;
mod noted;
pub mod outside;
#[cfg(feature = "selftest")]
pub mod probe;
pub mod rescale;
pub mod send;
mod state;
pub mod stop;
pub mod style;
pub mod text_size;
pub mod ui;

pub use state::{State, Timelines};
