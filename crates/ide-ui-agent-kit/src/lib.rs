//! What the parts of the agent tab draw with (E99): the sizes and fonts of `style` at the text size the user chose,
//! formatting of ages and amounts, attributed text, Markdown with its formulas and diagrams, which Splat's hidden
//! renderer draws, pictures shown large over their tab, a watch for views coming into view, where a link goes, files
//! and terminal blocks from outside the project, and stopping a turn only on purpose. The crate reaches its state
//! through its `Host`, which the agent tabs install.

pub mod attrs;
pub mod enlarge;
pub mod figures;
pub mod format;
pub mod host;
pub mod in_view;
pub mod links;
pub mod markdown;
pub mod outside;
#[cfg(feature = "selftest")]
pub mod probe;
pub mod stop;
pub mod style;
pub mod text_size;
pub mod ui;

use std::rc::Rc;

pub use host::install;

/// The state of the kit in the running app: the picture shown large and the figures the answers asked for.
#[derive(Default)]
pub struct State {
    enlarged_picture: enlarge::EnlargedPicture,
    figures: Rc<figures::Figures>,
}

impl State {
    /// The figures the answers asked for, which a timeline shares.
    pub fn figures(&self) -> Rc<figures::Figures> {
        self.figures.clone()
    }
}
