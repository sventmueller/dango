//! The code lenses above the lines of an editor (E372).

use std::rc::Rc;

pub(crate) struct Part {
    pub(crate) title: String,
    pub(crate) run: Option<Rc<dyn Fn()>>,
    pub(crate) width: f64,
}

pub(crate) struct Row {
    pub(crate) line: usize,
    pub(crate) parts: Vec<Part>,
}

/// The lenses of one editor.
#[derive(Default)]
pub(crate) struct Lenses {
    /// By line.
    pub(crate) rows: Vec<Row>,
    /// The room a row takes above its line.
    pub(crate) band: f64,
    /// The width of the separator between two lenses.
    pub(crate) gap: f64,
}
