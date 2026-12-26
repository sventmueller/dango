//! The rows of the panel's list and of the inspector's, worked out from the model alone.

use std::collections::HashSet;

use super::model::Model;
use super::model::rows::Key;
use super::model::variables::Row;
use super::ui::{NOTE_HEIGHT, SESSION_HEIGHT};

/// The height of a row that shows one line.
pub(crate) const LINE_HEIGHT: f64 = 24.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum List {
    /// Sessions, call stacks and breakpoints.
    Panel,
    /// Variables and watch expressions.
    Inspector,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum RowKey {
    Panel(Key),
    Inspector(Row),
}

impl RowKey {
    pub(crate) fn list(&self) -> List {
        match self {
            RowKey::Panel(_) => List::Panel,
            RowKey::Inspector(_) => List::Inspector,
        }
    }

    /// Whether it heads a section, which is never selected.
    pub(crate) fn is_section(&self) -> bool {
        matches!(self, RowKey::Panel(Key::Section(_)) | RowKey::Inspector(Row::Part(_)))
    }

    pub(crate) fn opens(&self, model: &Model) -> bool {
        match self {
            RowKey::Panel(key) => model.opens(key),
            RowKey::Inspector(row) => model.variables.opens(row),
        }
    }

    /// The height of its row at the default interface size.
    pub(crate) fn height(&self) -> f64 {
        match self {
            RowKey::Panel(Key::Empty(_)) | RowKey::Inspector(Row::Empty(_)) => NOTE_HEIGHT,
            RowKey::Panel(Key::Session(_)) => SESSION_HEIGHT,
            _ => LINE_HEIGHT,
        }
    }

    /// Whether it is a note or a switch, which has no triangle and begins where its section's triangle does.
    pub(crate) fn is_flush(&self) -> bool {
        matches!(
            self,
            RowKey::Panel(Key::Empty(_) | Key::Filter(_) | Key::Breakpoint(..)) | RowKey::Inspector(Row::Empty(_))
        )
    }
}

/// The rows of `list` in `model` below `parent`, or the top ones.
pub(crate) fn below(model: &Model, list: List, parent: Option<&RowKey>) -> Vec<RowKey> {
    let panel = |key: Option<&Key>| model.rows(key).into_iter().map(RowKey::Panel).collect();
    let inspector = |row: Option<&Row>| model.variables.rows(row).into_iter().map(RowKey::Inspector).collect();
    match (list, parent) {
        (List::Panel, None) => panel(None),
        (List::Panel, Some(RowKey::Panel(key))) => panel(Some(key)),
        (List::Inspector, None) => inspector(None),
        (List::Inspector, Some(RowKey::Inspector(row))) => inspector(Some(row)),
        _ => Vec::new(),
    }
}

/// Every row `list` has in `model`, opened or not.
pub(crate) fn live(model: &Model, list: List) -> HashSet<RowKey> {
    let mut live = HashSet::new();
    let mut keys = below(model, list, None);
    while let Some(key) = keys.pop() {
        keys.extend(below(model, list, Some(&key)));
        live.insert(key);
    }
    live
}

#[cfg(test)]
mod tests {
    use ide_dap::persisted::Debugging;

    use super::*;
    use crate::model::session::{Frame, Origin, Session, Thread};
    use crate::model::variables::Part;

    fn stopped() -> Model {
        let mut model = Model::new(Debugging::default());
        let mut session = Session::new(1, "app", Origin::Launched);
        session.threads = vec![Thread {
            id: 7,
            name: "main".into(),
            frames: Some(vec![Frame {
                id: 10,
                name: "main".into(),
                path: None,
                line: 0,
                column: 0,
            }]),
        }];
        model.sessions.push(session);
        model
    }

    #[test]
    fn each_list_has_its_own_rows_and_none_below_a_row_of_the_other() {
        let model = stopped();
        let top = |list| below(&model, list, None);
        assert!(top(List::Panel).iter().all(|key| key.list() == List::Panel));
        assert!(top(List::Inspector).iter().all(|key| key.list() == List::Inspector));
        let part = RowKey::Inspector(Row::Part(Part::Watches));
        assert!(below(&model, List::Panel, Some(&part)).is_empty());
        assert!(!below(&model, List::Inspector, Some(&part)).is_empty());
    }

    #[test]
    fn a_row_deep_below_lives_until_the_model_drops_it() {
        let mut model = stopped();
        let frame = RowKey::Panel(Key::Frame(1, 7, 0));
        assert!(live(&model, List::Panel).contains(&frame));
        assert!(!live(&model, List::Inspector).contains(&frame));
        model.sessions.clear();
        assert!(!live(&model, List::Panel).contains(&frame));
    }

    #[test]
    fn a_note_and_a_session_get_the_room_for_their_two_lines() {
        let breakpoint = RowKey::Panel(Key::Breakpoint("a.rs".into(), 1));
        assert_eq!(breakpoint.height(), LINE_HEIGHT);
        assert!(breakpoint.is_flush());
        let session = RowKey::Panel(Key::Session(1));
        assert_eq!(session.height(), SESSION_HEIGHT);
        assert!(!session.is_flush());
        let notes: Vec<RowKey> = live(&Model::new(Debugging::default()), List::Panel)
            .into_iter()
            .filter(|key| matches!(key, RowKey::Panel(Key::Empty(_))))
            .collect();
        assert!(!notes.is_empty(), "a debugger without sessions says so");
        assert!(notes.iter().all(|key| key.height() == NOTE_HEIGHT && key.is_flush()));
    }
}
