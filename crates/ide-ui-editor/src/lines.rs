//! Commands on whole lines (E560) as the view makes them, with the edits `ide_document::lines` works out: every caret's
//! lines in one undo step, with the selections, the folds and Vim's Visual mode going along.

use ide_document::back_to_front;
use ide_document::lines::{self, LineCommand, Scene};
use objc2::runtime::Sel;
use objc2::{DefinedClass, sel};
use objc2_app_kit::{NSBeep, NSMenuItem, NSTextInputClient};
use objc2_foundation::NSRange;

use crate::view::EditorTextView;
use crate::vim::Visual;

/// The command of the menu action `action`; `None` for an action of another kind.
fn command_of(action: Sel) -> Option<LineCommand> {
    [
        (sel!(ideMoveLinesUp:), LineCommand::MoveUp),
        (sel!(ideMoveLinesDown:), LineCommand::MoveDown),
        (sel!(ideDuplicateLines:), LineCommand::Duplicate),
        (sel!(ideDeleteLines:), LineCommand::Delete),
        (sel!(ideJoinLines:), LineCommand::Join),
        (sel!(ideSortLines:), LineCommand::SortAscending),
        (sel!(ideSortLinesDescending:), LineCommand::SortDescending),
        (sel!(ideRemoveRepeatedLines:), LineCommand::RemoveRepeated),
    ]
    .into_iter()
    .find_map(|(known, command)| (known == action).then_some(command))
}

/// Whether the line command of `item` applies to `view`: to a text that takes edits, and those that sort only to a
/// selection; `None` for other items.
pub(crate) fn validate(view: &EditorTextView, item: &NSMenuItem) -> Option<bool> {
    let command = command_of(item.action()?)?;
    let selected = || crate::multi::selections(view).0.iter().any(|range| !range.is_empty());
    Some(view.document().read_only().is_none() && (!command.needs_selection() || selected()))
}

/// Does `command` to the lines the selections of `view` touch.
pub(crate) fn run(view: &EditorTextView, command: LineCommand) {
    if view.document().read_only().is_some() || view.hasMarkedText() {
        return;
    }
    if !crate::bounds::allows_lines(view, []) {
        NSBeep();
        return;
    }
    let visual = crate::vim::visual(view);
    let (selections, primary) = match &visual {
        Some(visual) => (vec![visual.range.clone()], 0),
        None => crate::multi::selections(view),
    };
    let folds = crate::fold::folded_rows(view);
    let ending = crate::indent::newline(view);
    let edited = {
        let document = view.document();
        let bounds = view.ivars().excerpt.bounds.get();
        let scene = Scene {
            selections: &selections,
            folds: &folds,
            within: bounds.map_or(0..document.text().line_count(), |bounds| bounds.first..bounds.end),
            inclusive: visual.is_some(),
            ending: ending.as_str(),
        };
        lines::edit(document.text(), &scene, command)
    };
    let (Some(edited), Some(storage)) = (edited, view.storage()) else {
        return;
    };
    crate::vim::before_model_change(view);
    crate::multi::end_typing(view);
    ide_ui_common::text_view::apply_edits(view, &storage, back_to_front(edited.edits));
    crate::fold::fold_rows(view, &edited.folds);
    match (visual, edited.selections.first()) {
        (Some(_), Some(range)) if matches!(command, LineCommand::Delete | LineCommand::Join) => {
            crate::vim::leave(view, range.start);
        }
        (Some(Visual { backwards, .. }), Some(range)) => crate::vim::select(
            view,
            &Visual {
                range: range.clone(),
                backwards,
            },
        ),
        _ => {
            crate::multi::put(view, edited.selections, primary);
            crate::vim::take_caret(view);
        }
    }
    let shown = view.selectedRange();
    view.scrollRangeToVisible(NSRange::new(shown.location, shown.length));
}
