use super::*;
use crate::edit::back_to_front;

/// Marks a caret in the texts of the tests.
const CARET: char = '│';
/// Marks where a selection starts.
const FROM: char = '⟨';
/// Marks where a selection ends.
const TO: char = '⟩';

/// The text without its marks, and its selections in UTF-16 units.
fn parse(marked: &str) -> (String, Vec<Range<usize>>) {
    let (mut text, mut selections, mut from) = (String::new(), Vec::new(), None);
    for c in marked.chars() {
        let at = text.encode_utf16().count();
        match c {
            CARET => selections.push(at..at),
            FROM => from = Some(at),
            TO => selections.push(from.take().expect("a selection that started")..at),
            _ => text.push(c),
        }
    }
    (text, selections)
}

/// `text` with `selections` marked as `parse` reads them, one that repeats marked once.
fn mark(text: &str, selections: &[Range<usize>]) -> String {
    let mut selections = selections.to_vec();
    selections.sort_by_key(|selection| (selection.start, selection.end));
    selections.dedup();
    let (mut out, mut at) = (String::new(), 0);
    for c in text.chars().map(Some).chain([None]) {
        let here = |wanted: fn(&Range<usize>, usize) -> bool| selections.iter().filter(|s| wanted(s, at)).count();
        out.extend(std::iter::repeat_n(TO, here(|s, at| !s.is_empty() && s.end == at)));
        out.extend(std::iter::repeat_n(CARET, here(|s, at| s.is_empty() && s.start == at)));
        out.extend(std::iter::repeat_n(FROM, here(|s, at| !s.is_empty() && s.start == at)));
        if let Some(c) = c {
            out.push(c);
            at += c.len_utf16();
        }
    }
    out
}

/// `text` after `edits`, made from the last to the first as the view does.
fn applied(text: &str, edits: Vec<(Range<usize>, String)>) -> String {
    let mut units: Vec<u16> = text.encode_utf16().collect();
    for (range, new) in back_to_front(edits) {
        units.splice(range, new.encode_utf16());
    }
    String::from_utf16(&units).expect("edits on whole characters")
}

fn run(
    marked: &str,
    folds: &[(usize, usize)],
    inclusive: bool,
    command: LineCommand,
) -> Option<(String, Vec<(usize, usize)>)> {
    let (text, selections) = parse(marked);
    let model = Text::new(&text);
    let scene = Scene {
        selections: &selections,
        folds,
        within: 0..model.line_count(),
        inclusive,
        ending: "\n",
    };
    let edited = edit(&model, &scene, command)?;
    let after = applied(&text, edited.edits);
    Some((mark(&after, &edited.selections), edited.folds))
}

/// The marked text after `command`, or the one before when nothing changes.
fn after(marked: &str, command: LineCommand) -> String {
    run(marked, &[], false, command).map_or_else(|| marked.to_string(), |(text, _)| text)
}

use LineCommand::{Delete, Duplicate, Join, MoveDown, MoveUp, RemoveRepeated, SortAscending, SortDescending};

#[test]
fn a_line_moves_with_its_caret_and_stops_at_the_first_and_the_last() {
    assert_eq!(after("a\nb│b\nc", MoveUp), "b│b\na\nc");
    assert_eq!(after("a\nb│b\nc", MoveDown), "a\nc\nb│b");
    assert_eq!(after("a│\nb", MoveUp), "a│\nb");
    assert_eq!(after("a\nb│", MoveDown), "a\nb│");
    assert_eq!(after("│", MoveUp), "│");
}

#[test]
fn a_selection_moves_the_lines_it_touches_but_not_one_it_only_ends_before() {
    assert_eq!(after("a\nb⟨b\nc⟩c\nd\n", MoveDown), "a\nd\nb⟨b\nc⟩c\n");
    assert_eq!(after("a\n⟨b\n⟩c\nd", MoveUp), "⟨b\n⟩a\nc\nd");
    assert_eq!(after("a\n⟨b\n⟩c", MoveDown), "a\nc\n⟨b⟩");
}

#[test]
fn line_breaks_stay_in_their_places() {
    assert_eq!(after("a\r\nb\r\nc│", MoveUp), "a\r\nc│\r\nb");
    assert_eq!(after("a│\r\nb", MoveDown), "b\r\na│");
    assert_eq!(after("a\r\nb│\nc", MoveUp), "b│\r\na\nc", "a mix keeps its order");
    assert_eq!(after("a\rb│\rc", MoveDown), "a\rc\rb│");
}

#[test]
fn several_lines_move_past_mixed_line_breaks_that_stay_in_their_places() {
    assert_eq!(after("a\r\n⟨b\nc⟩\rd", MoveUp), "⟨b\r\nc⟩\na\rd");
    assert_eq!(after("⟨a\r\nb⟩\nc\rd", MoveDown), "c\r\n⟨a\nb⟩\rd");
    assert_eq!(after("a\r\n⟨\n\nb⟩\r\nc", MoveUp), "⟨\r\n\nb⟩\na\r\nc");
    let folded = |marked, command| run(marked, &[(0, 1)], false, command).map(|(text, _)| text);
    assert_eq!(folded("a\r\nb\nc│\rd", MoveUp).as_deref(), Some("c│\r\na\nb\rd"));
    let folded = |marked, command| run(marked, &[(1, 2)], false, command).map(|(text, _)| text);
    assert_eq!(folded("a│\r\nb\nc\rd", MoveDown).as_deref(), Some("b\r\nc\na│\rd"));
}

#[test]
fn the_empty_end_of_a_text_is_no_line_to_change_places_with() {
    assert_eq!(after("a\nb│\n", MoveDown), "a\nb│\n");
    assert_eq!(after("a\nb\n│", MoveUp), "a\nb\n│");
    assert_eq!(after("a\nb│\n", Join), "a\nb│\n");
    assert_eq!(after("⟨b\na\n⟩", SortAscending), "⟨a\nb\n⟩");
}

#[test]
fn characters_of_several_units_stay_whole() {
    assert_eq!(after("ä😀\nü│x\nöö", MoveUp), "ü│x\nä😀\nöö");
    assert_eq!(after("ü│\n😀😀", MoveDown), "😀😀\nü│");
    assert_eq!(after("ab│c\n😀x", Delete), "😀│x");
    assert_eq!(
        after("a│\n😀", Delete),
        "│😀",
        "a column within a character is its start"
    );
}

#[test]
fn each_block_moves_on_its_own_and_those_that_touch_as_one() {
    assert_eq!(after("a\nb│\nc\nd│\ne", MoveUp), "b│\na\nd│\nc\ne");
    assert_eq!(after("a\nb│\nc\nd│\ne", MoveDown), "a\nc\nb│\ne\nd│");
    assert_eq!(after("a\nb│\n│c\nd", MoveUp), "b│\n│c\na\nd");
    assert_eq!(after("a\n⟨b\nc⟩│\nd", MoveDown), "a\nd\n⟨b\nc⟩│");
    assert_eq!(
        after("a│\nb\nc│", MoveUp),
        "a│\nc│\nb",
        "the first one is at the top already"
    );
}

#[test]
fn a_copy_goes_above_and_the_carets_stay_with_the_lower_lines() {
    assert_eq!(after("a\nb│b\nc", Duplicate), "a\nbb\nb│b\nc");
    assert_eq!(after("a\r\nb│", Duplicate), "a\r\nb\r\nb│");
    assert_eq!(after("a│", Duplicate), "a\na│");
    assert_eq!(after("⟨a\nb⟩\nc", Duplicate), "a\nb\n⟨a\nb⟩\nc");
    assert_eq!(after("a│\nb\nc│", Duplicate), "a\na│\nb\nc\nc│");
    assert_eq!(after("a\n│", Duplicate), "a\n\n│");
}

#[test]
fn deleted_lines_leave_the_caret_in_its_column_of_the_next_line() {
    assert_eq!(after("one\ntw│o\nthree", Delete), "one\nth│ree");
    assert_eq!(after("one\ntwo│", Delete), "one│");
    assert_eq!(after("one\r\ntwo│", Delete), "one│");
    assert_eq!(after("one\ntwo│\n", Delete), "one\n│");
    assert_eq!(after("on│e", Delete), "│");
    assert_eq!(after("⟨one\ntwo⟩", Delete), "│");
    assert_eq!(after("a│\nb\nc│\nd│", Delete), "b│");
    assert_eq!(
        after("a\n│", Delete),
        "│a",
        "the empty end goes with the break before it"
    );
}

#[test]
fn joined_lines_have_one_space_between_them() {
    assert_eq!(after("  a│ \n    b\nc", Join), "  a│ b\nc");
    assert_eq!(after("a\r\n│b\r\nc", Join), "a\r\n│b c");
    assert_eq!(after("⟨a\n\n  b\nc⟩\nd", Join), "⟨a b c⟩\nd");
    assert_eq!(after("│\n  a", Join), "│  a", "the indentation of the first text stays");
    assert_eq!(after("a│\n\nb", Join), "a│\nb");
    assert_eq!(after("│\n\nb", Join), "│\nb");
    assert_eq!(after("a│\nb\nc│\nd", Join), "a│ b\nc│ d");
    assert_eq!(after("a\nb│", Join), "a\nb│");
    assert_eq!(after("ä│\n\t😀", Join), "ä│ 😀");
}

#[test]
fn sorting_ignores_case_and_keeps_the_last_line_without_a_break() {
    assert_eq!(after("⟨b\nC\na⟩", SortAscending), "⟨a\nb\nC⟩");
    assert_eq!(after("x\n⟨b\r\nC\r\na\r\n⟩y", SortDescending), "x\n⟨C\r\nb\r\na\r\n⟩y");
    assert_eq!(
        after("b⟨b\na⟩a\n0", SortAscending),
        "⟨aa\nbb⟩\n0",
        "the whole lines are selected"
    );
    assert_eq!(after("⟨b\na⟩\nx\n⟨d\nc⟩", SortAscending), "⟨a\nb⟩\nx\n⟨c\nd⟩");
}

#[test]
fn sorting_and_removing_need_a_selection_that_calls_for_them() {
    for command in [SortAscending, SortDescending, RemoveRepeated] {
        assert!(command.needs_selection());
        assert_eq!(run("b│\nb\na", &[], false, command), None);
    }
    assert_eq!(run("⟨a\nb⟩", &[], false, SortAscending), None, "sorted already");
    assert_eq!(run("⟨a\nb⟩", &[], false, RemoveRepeated), None, "all of them differ");
    assert!(!MoveUp.needs_selection());
}

#[test]
fn of_repeated_lines_the_first_stays() {
    assert_eq!(after("⟨a\nb\na\n\nb⟩", RemoveRepeated), "⟨a\nb\n⟩");
    assert_eq!(after("⟨ä\r\nä\r\nA⟩\r\na", RemoveRepeated), "⟨ä\r\nA⟩\r\na");
    assert_eq!(after("⟨a\na\n⟩b│", RemoveRepeated), "⟨a\n⟩b│");
}

#[test]
fn a_fold_moves_as_one_line_and_stays_folded() {
    let text = "a\nf│ {\n1\n2\n}\nb";
    assert_eq!(
        run(text, &[(1, 3)], false, MoveUp),
        Some(("f│ {\n1\n2\na\n}\nb".into(), vec![(0, 2)]))
    );
    assert_eq!(
        run("a\n}│\nf {\n1\n2\nb", &[(2, 4)], false, MoveDown),
        Some(("a\nf {\n1\n2\n}│\nb".into(), vec![(1, 3)])),
        "a line moves past the whole fold"
    );
    assert_eq!(
        run("a│\nf\n1\n2", &[(1, 3), (2, 3)], false, MoveDown),
        Some(("f\n1\n2\na│".into(), vec![(0, 2), (1, 2)])),
        "a fold within a fold goes along"
    );
}

#[test]
fn a_fold_is_copied_deleted_and_sorted_with_what_it_hides() {
    assert_eq!(
        run("f│\n1\nb", &[(0, 1)], false, Duplicate),
        Some(("f\n1\nf│\n1\nb".into(), vec![(0, 1), (2, 3)]))
    );
    assert_eq!(
        run("a\nf│\n1\nb\ng\n2", &[(1, 2), (4, 5)], false, Delete),
        Some(("a\nb│\ng\n2".into(), vec![(2, 3)]))
    );
    assert_eq!(
        run("⟨c\nz\nb\na⟩", &[(0, 1)], false, SortAscending),
        Some(("⟨a\nb\nc\nz⟩".into(), vec![(2, 3)]))
    );
}

#[test]
fn a_fold_joins_behind_its_last_line_and_opens() {
    assert_eq!(
        run("f│\n1\nb", &[(0, 1)], false, Join),
        Some(("f│\n1 b".into(), Vec::new()))
    );
    assert_eq!(
        run("a│\nf\n1\nb", &[(1, 2)], false, Join),
        Some(("a│ f\n1\nb".into(), vec![(0, 1)])),
        "a line before it leaves it folded"
    );
}

#[test]
fn an_inclusive_selection_holds_the_line_it_ends_on() {
    assert_eq!(
        run("a\n⟨b\n⟩c\nd", &[], true, MoveUp).map(|(text, _)| text),
        Some("⟨b\n⟩c\na\nd".into())
    );
    assert_eq!(
        run("⟨bx\n⟩ax\nc", &[], true, SortAscending).map(|(text, _)| text),
        Some("⟨ax\nb⟩x\nc".into()),
        "it ends on the last character"
    );
}

#[test]
fn a_command_stays_within_the_lines_of_an_excerpt() {
    let model = Text::new("a\nb\nc\nd");
    let run = |selection: usize, command| {
        let caret = selection..selection;
        let scene = Scene {
            selections: std::slice::from_ref(&caret),
            folds: &[],
            within: 1..3,
            inclusive: false,
            ending: "\n",
        };
        let edited = edit(&model, &scene, command)?;
        Some(mark(&applied("a\nb\nc\nd", edited.edits), &edited.selections))
    };
    assert_eq!(run(2, MoveUp), None);
    assert_eq!(run(4, MoveDown), None);
    assert_eq!(run(4, MoveUp).as_deref(), Some("a\n│c\nb\nd"));
    assert_eq!(
        run(4, Delete).as_deref(),
        Some("a\n│b\nd"),
        "the break before goes, not the one behind"
    );
    assert_eq!(run(4, Join), None);
    assert_eq!(run(6, Delete), None);
}
