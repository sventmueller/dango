//! What the editors of an app share beside the list of them.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::VecDeque;
use std::io;

use ide_document::DiskFound;
use ide_document::history::History;
use objc2::rc::Weak;
use objc2_app_kit::NSTextView;

/// A choice of the user's that every editor follows, read from the settings once.
#[derive(Default)]
pub(crate) struct UserChoice<T>(pub(crate) Cell<Option<T>>);

impl<T: Copy> UserChoice<T> {
    /// The choice, which `read` gives the first time and after [`UserChoice::forget`].
    pub(crate) fn get_or_read(&self, read: impl FnOnce() -> T) -> T {
        self.0.get().unwrap_or_else(|| {
            let value = read();
            self.0.set(Some(value));
            value
        })
    }

    pub(crate) fn set(&self, value: T) {
        self.0.set(Some(value));
    }

    pub(crate) fn forget(&self) {
        self.0.set(None);
    }
}

/// The text views of the open comparison tabs, by tab key.
#[derive(Default)]
pub(crate) struct Comparisons {
    pub(crate) shown: RefCell<Vec<(String, Weak<NSTextView>)>>,
}

/// The history of the session, made once so that every save shares its order of writes.
#[derive(Default)]
pub(crate) struct Shared {
    pub(crate) history: OnceCell<History>,
}

impl Shared {
    /// The history, which `make` gives the first time.
    pub(crate) fn get(&self, make: impl FnOnce() -> History) -> History {
        self.history.get_or_init(make).clone()
    }
}

/// Why the file is looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Look {
    /// The watcher or a git operation of the app's own reported it.
    Changed,
    /// The editor's text came back after a crash, and its copy is stored again after the look.
    Recovered,
}

/// What looks found that their editors have not followed yet, in the order the looks ended.
#[derive(Default)]
pub(crate) struct Found {
    pub(crate) waiting: RefCell<VecDeque<Finding>>,
    pub(crate) draining: Cell<bool>,
}

pub(crate) struct Finding {
    pub(crate) serial: ide_ui_common::text_view::EditorSerial,
    pub(crate) asked: u64,
    pub(crate) why: Look,
    pub(crate) found: Option<io::Result<DiskFound>>,
}
