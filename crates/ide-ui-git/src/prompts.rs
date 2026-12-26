//! What git's questions keep while operations run: who may ask, where git's helper asks, and what each asked so far.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use ide_remote::askpass::{Listener, Operations};
use objc2::rc::Retained;
use objc2_app_kit::{NSAlert, NSWindow};

/// The Git panels' end of git's questions.
#[derive(Default)]
pub(crate) struct Prompts {
    pub(crate) operations: Operations,
    pub(crate) listener: RefCell<Option<Listener>>,
    pub(crate) asked: AskedBy,
}

/// What each running operation asked so far, by its token.
pub(crate) type AskedBy = Rc<RefCell<HashMap<String, Asked>>>;

pub(crate) struct Asked {
    /// The window of the panel that runs the operation, where its questions show.
    pub(crate) window: Box<dyn Fn() -> Option<Retained<NSWindow>>>,
    /// The keychain accounts asked once already, so a kept password git refused is not given again.
    pub(crate) tried: HashSet<String>,
    /// The accounts whose kept answers went to git.
    pub(crate) from_keychain: Vec<String>,
    /// The user names typed, by the address git asked them for, to keep beside their password.
    pub(crate) user_names: Vec<(String, String)>,
    /// The sheet that asks now, and the window it is on.
    pub(crate) sheet: Option<(Retained<NSAlert>, Retained<NSWindow>)>,
}

impl Asked {
    /// Nothing asked yet by the operation of the panel at `window`.
    pub(crate) fn at(window: impl Fn() -> Option<Retained<NSWindow>> + 'static) -> Asked {
        Asked {
            window: Box::new(window),
            tried: HashSet::new(),
            from_keychain: Vec::new(),
            user_names: Vec::new(),
            sheet: None,
        }
    }
}
