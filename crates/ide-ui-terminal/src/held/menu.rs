//! The completion menu of a session view, while it is open, and the Tab that waits for the delayed stage.

use std::cell::{Cell, RefCell};

use ide_suggest::{Candidate, Completion};
use objc2::rc::Retained;
use objc2_app_kit::{NSTextField, NSView, NSVisualEffectView};

/// A row of the menu and its labels.
pub(crate) struct Row {
    pub(crate) view: Retained<NSView>,
    pub(crate) name: Retained<NSTextField>,
    pub(crate) about: Retained<NSTextField>,
}

/// The completion menu of a session view, while it is open, and the Tab that waits for the delayed stage.
#[derive(Default)]
pub(crate) struct CompletionMenu {
    pub(crate) open: RefCell<Option<Menu>>,
    /// The menu was closed while it was being laid out, which takes it away at its end.
    pub(crate) closing: Cell<bool>,
    /// The line a Tab waits for the delayed stage on, and whether it is the one at the shell's prompt.
    pub(crate) waiting_tab: RefCell<Option<(String, bool)>>,
}

/// Where the insertion point is in the line when a key reaches the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Caret {
    AtEnd,
    Inside,
}

/// The open menu of one field.
pub(crate) struct Menu {
    pub(crate) root: Retained<NSView>,
    pub(crate) background: Retained<NSVisualEffectView>,
    pub(crate) rows: Vec<Row>,
    /// It completes the line typed at the shell's prompt rather than the field's text.
    pub(crate) raw: bool,
    /// Where the word being completed starts in the line, in bytes.
    pub(crate) start: usize,
    /// Every candidate at that place, which the scattered letters choose from.
    pub(crate) every: Vec<Candidate>,
    /// What the menu lists, best first.
    pub(crate) found: Vec<Candidate>,
    /// The completion the candidates take the word's place with.
    pub(crate) completion: Completion,
    pub(crate) selected: usize,
    pub(crate) first: usize,
    /// It opened by itself while typing at the shell's prompt, so Return runs the line rather than choosing.
    pub(crate) auto: bool,
    /// The user moved the selection, so Tab takes the selected candidate rather than the suggestion.
    pub(crate) moved: bool,
}

impl CompletionMenu {
    /// Whether the menu at the shell's prompt opened by itself while typing, and whether the user moved its selection.
    pub(crate) fn raw_auto(&self) -> Option<(bool, bool)> {
        let menu = self.open.try_borrow().ok()?;
        menu.as_ref()
            .filter(|menu| menu.raw)
            .map(|menu| (menu.auto, menu.moved))
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open.try_borrow().is_ok_and(|menu| menu.is_some())
    }

    /// Whether the menu is open for the line at the shell's prompt.
    pub(crate) fn raw_is_open(&self) -> bool {
        self.open
            .try_borrow()
            .is_ok_and(|menu| menu.as_ref().is_some_and(|menu| menu.raw))
    }

    /// Closes the menu without looking at the line again, as something else changes it next.
    pub(crate) fn close_quietly(&self) {
        match self.open.try_borrow_mut().map(|mut menu| menu.take()) {
            Ok(Some(menu)) => menu.root.removeFromSuperview(),
            Ok(None) => {}
            Err(_) => self.closing.set(true),
        }
    }

    #[cfg(feature = "selftest")]
    pub(crate) fn entries(&self) -> Option<Vec<String>> {
        let menu = self.open.borrow();
        let menu = menu.as_ref()?;
        let mut entries: Vec<String> = menu.found.iter().map(|candidate| candidate.text.clone()).collect();
        if menu.selected < entries.len() {
            let selected = entries.remove(menu.selected);
            entries.insert(0, selected);
        }
        Some(entries)
    }
}
