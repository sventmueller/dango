//! What the kit keeps in the running app, as plain types; `figures` and `enlarge` fill them.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::{Rc, Weak};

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

/// The timelines that show the figures.
pub trait Timelines {
    /// More of the figures the answers asked for are drawn: `changed`, which the timelines build their cards anew for.
    fn figures_arrived(&self, changed: &[Key]);
}

impl Figures {
    /// Tells `timelines` from now on which figures are drawn.
    pub fn show_in(&self, timelines: Weak<dyn Timelines>) {
        self.timelines.replace(Some(timelines));
    }
}

/// The figures the AI tabs asked the renderer for.
#[derive(Default)]
pub struct Figures {
    pub(crate) timelines: RefCell<Option<Weak<dyn Timelines>>>,
    pub(crate) asked: RefCell<Option<Asked>>,
    pub(crate) asking: Cell<bool>,
    pub(crate) collect: RefCell<Option<Vec<Key>>>,
}
