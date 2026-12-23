//! What the kit keeps in the running app, as plain types; `figures` and `enlarge` fill them.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::{NSResponder, NSView};
use splat_render::Viewer;
use splat_render::js::{Key, Owner};

/// The state of the kit in the running app: the picture shown large and the figures the answers asked for.
#[derive(Default)]
pub struct State {
    pub(crate) enlarged_picture: EnlargedPicture,
    pub(crate) figures: Rc<Figures>,
}

impl State {
    /// The figures the answers asked for, which a timeline shares.
    pub fn figures(&self) -> Rc<Figures> {
        self.figures.clone()
    }
}

/// The picture shown large.
#[derive(Default)]
pub struct EnlargedPicture {
    pub(crate) shown: RefCell<Option<Enlarged>>,
}

/// The layer over a tab that shows its picture large.
pub(crate) struct Enlarged {
    pub(crate) shade: Retained<NSView>,
    /// What had the keyboard before.
    pub(crate) before: Option<Retained<NSResponder>>,
}

/// The figures asked for, with the document the renderer answers and those of them that are drawn.
pub(crate) struct Asked {
    pub(crate) viewer: Rc<dyn Viewer>,
    pub(crate) owner: Option<Owner>,
    pub(crate) keys: Vec<Key>,
    pub(crate) ready: HashSet<Key>,
}

/// The figures the AI tabs asked the renderer for.
#[derive(Default)]
pub struct Figures {
    pub(crate) asked: RefCell<Option<Asked>>,
    pub(crate) asking: Cell<bool>,
    pub(crate) collect: RefCell<Option<Vec<Key>>>,
}
