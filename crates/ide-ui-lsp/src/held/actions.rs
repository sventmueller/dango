//! The code actions of an editor and the menu that lists them.

use std::cell::RefCell;
use std::ops::Range;

use ide_document::Revision;
use ide_lsp::Ticket;
use ide_lsp::lsp_types::CodeActionOrCommand;
use ide_ui_common::text_view::EditorSerial;
use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSMenu};
use objc2_foundation::NSObject;

use super::commands::Asked;

/// The actions found for a place of the document.
pub(crate) struct Found {
    pub(crate) revision: Revision,
    pub(crate) line: usize,
    pub(crate) range: Range<usize>,
    pub(crate) actions: Vec<CodeActionOrCommand>,
    /// The slot of the server each action came from.
    pub(crate) origins: Vec<u64>,
    /// The open editors as the servers were asked.
    pub(crate) asked: Asked,
}

/// What the code actions of one editor are doing.
#[derive(Default)]
pub(crate) struct State {
    /// Counts cursor moves and edits, so that an answer to an older question is dropped.
    pub(crate) asked: u64,
    pub(crate) tickets: Vec<Ticket>,
    pub(crate) found: Option<Found>,
    pub(crate) bulb: Option<Retained<NSButton>>,
    /// When the cursor will have rested long enough to ask, while a timer waits for it; one timer per editor,
    /// however often the cursor moves.
    pub(crate) rest_until: Option<std::time::Instant>,
    /// The revision and the selection for which the user asked for a menu that has yet to open.
    pub(crate) menu: Option<(Revision, Range<usize>)>,
}

impl State {
    /// Whether the user waits for a menu for the selection `range` of the text at `revision`.
    pub(crate) fn awaits_menu(&self, revision: Revision, range: &Range<usize>) -> bool {
        self.menu
            .as_ref()
            .is_some_and(|(at, asked)| *at == revision && asked == range)
    }
}

/// A menu of actions on screen, with what its items stand for.
pub(crate) struct Shown {
    pub(crate) serial: EditorSerial,
    pub(crate) revision: Revision,
    pub(crate) actions: Vec<CodeActionOrCommand>,
    pub(crate) origins: Vec<u64>,
    /// The open editors as the servers were asked.
    pub(crate) asked: Asked,
    pub(crate) menu: Retained<NSMenu>,
}

/// The code actions on view and the menu that offers them.
#[derive(Default)]
pub(crate) struct CodeActions {
    pub(crate) shown: RefCell<Option<Shown>>,
    /// The target of the menus and bulbs.
    pub(crate) chooser: RefCell<Option<Retained<NSObject>>>,
}

#[cfg(test)]
mod tests {
    use ide_document::Document;

    use super::State;

    #[test]
    fn a_menu_is_awaited_only_for_the_place_and_the_text_it_was_asked_for() {
        let revision = Document::default().revision();
        let mut state = State::default();
        assert!(!state.awaits_menu(revision, &(3..3)));
        state.menu = Some((revision, 3..3));
        assert!(state.awaits_menu(revision, &(3..3)));
        assert!(!state.awaits_menu(revision, &(4..4)));
    }
}
