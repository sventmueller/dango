use super::*;
use crate::{Mode, Vim};

const CODE: &str = "fn one() {
    let x = 1;
}

fn two() {
    let c = || {
        2
    };
}

fn three() {}
";

/// The objects a parse of [`CODE`] finds: two functions with a closure inside the second.
fn code_objects() -> Vec<Object> {
    let function = |around: Range<Place>, inner: Range<Place>| Object {
        kind: ObjectKind::Function,
        around,
        inner: Some(inner),
    };
    vec![
        function((0, 0)..(2, 1), (1, 4)..(1, 14)),
        function((4, 0)..(8, 1), (5, 4)..(7, 6)),
        function((5, 12)..(7, 5), (6, 8)..(6, 9)),
        Object {
            kind: ObjectKind::Function,
            around: (10, 0)..(10, 13),
            inner: None,
        },
    ]
}

fn vim(text: &str, objects: Vec<Object>, at: Place) -> Vim {
    let mut vim = Vim::new(text);
    vim.set_objects(objects);
    vim.set_cursor(at.0, at.1);
    vim
}

#[test]
fn a_function_on_lines_of_its_own_goes_line_by_line_and_one_inside_a_line_by_characters() {
    let mut on_lines = vim(CODE, code_objects(), (1, 6));
    on_lines.keys("daf");
    assert!(on_lines.text().starts_with("\nfn two() {"), "{:?}", on_lines.text());

    let mut closure = vim(CODE, code_objects(), (6, 8));
    closure.keys("daf");
    assert!(
        closure.text().contains("fn two() {\n    let c = ;\n}\n"),
        "{:?}",
        closure.text()
    );
}

#[test]
fn a_count_takes_the_enclosing_function_before_or_after_the_operator() {
    let expected = "fn one() {\n    let x = 1;\n}\n\n\nfn three() {}\n";
    for keys in ["d2af", "2daf"] {
        let mut vim = vim(CODE, code_objects(), (6, 8));
        vim.keys(keys);
        assert_eq!(vim.text(), expected, "{keys}");
    }
    let mut too_far = vim(CODE, code_objects(), (6, 8));
    too_far.keys("d3af");
    assert_eq!(too_far.text(), CODE);
}

#[test]
fn the_inside_of_a_function_is_its_body_and_one_without_a_body_has_none() {
    let mut body = vim(CODE, code_objects(), (0, 3));
    body.keys("dif");
    assert!(body.text().starts_with("fn one() {\n}\n"), "{:?}", body.text());

    let mut empty = vim(CODE, code_objects(), (10, 4));
    empty.keys("dif");
    assert_eq!(empty.text(), CODE);
}

#[test]
fn visual_mode_selects_the_object_whole_lines_from_their_start_and_a_count_the_enclosing_one() {
    let mut around = vim(CODE, code_objects(), (6, 8));
    around.keys("vaf");
    assert_eq!(around.mode(), Mode::Visual);
    assert_eq!(around.selection(), Some(((5, 12), (7, 4))));

    let mut inner = vim(CODE, code_objects(), (6, 8));
    inner.keys("vif");
    assert_eq!(inner.selection(), Some(((6, 0), (6, 8))));

    let mut outer = vim(CODE, code_objects(), (6, 8));
    outer.keys("v2af");
    assert_eq!(outer.selection().map(|(first, last)| (first.0, last.0)), Some((4, 8)));
}

#[test]
fn a_repeat_finds_the_object_anew_where_the_cursor_is_after_the_text_moved() {
    let mut vim = vim(CODE, code_objects(), (0, 0));
    vim.keys("daf");
    vim.set_cursor(1, 0);
    vim.keys(".");
    assert_eq!(vim.text(), "\n\nfn three() {}\n");
}

#[test]
fn objects_move_with_changes_made_before_the_next_parse() {
    let mut vim = vim(CODE, code_objects(), (1, 4));
    vim.keys("iabc<Esc>");
    vim.set_cursor(5, 4);
    vim.keys("daf");
    assert_eq!(vim.text(), "fn one() {\n    abclet x = 1;\n}\n\n\nfn three() {}\n");
}

#[test]
fn a_change_inside_an_object_drops_it_but_keeps_those_around_it() {
    let edit = Replacement {
        start: (6, 0),
        end: (8, 0),
        text: String::new(),
    };
    let mut finder = Finder::new(code_objects());
    finder.edited(&edit);
    let closure = &finder.objects[2];
    assert_eq!(finder.moved(&closure.around), None);
    let two = &finder.objects[1];
    assert_eq!(finder.moved(&two.around), Some((4, 0)..(6, 1)));
    assert_eq!(finder.moved(&((0, 0)..(2, 1))), Some((0, 0)..(2, 1)));
}

#[test]
fn shifting_follows_lines_and_columns_after_a_change() {
    let edit = Replacement {
        start: (1, 2),
        end: (2, 3),
        text: String::from("ab\ncde"),
    };
    assert_eq!(shift((0, 9), &edit), Some((0, 9)));
    assert_eq!(shift((1, 2), &edit), Some((1, 2)));
    assert_eq!(shift((1, 5), &edit), None);
    assert_eq!(shift((2, 3), &edit), Some((2, 3)));
    assert_eq!(shift((2, 7), &edit), Some((2, 7)));
    assert_eq!(shift((4, 1), &edit), Some((4, 1)));
    let joined = Replacement {
        start: (1, 2),
        end: (3, 0),
        text: String::from("xy"),
    };
    assert_eq!(shift((3, 4), &joined), Some((1, 8)));
    assert_eq!(shift((5, 4), &joined), Some((3, 4)));
}

#[test]
fn a_comment_inside_is_its_text_without_the_delimiters() {
    let text = "// note here\nfn a() {}\n";
    let comment = Object {
        kind: ObjectKind::Comment,
        around: (0, 0)..(0, 12),
        inner: Some((0, 3)..(0, 12)),
    };
    let mut inner = vim(text, vec![comment.clone()], (0, 5));
    inner.keys("di/");
    assert_eq!(inner.text(), "// \nfn a() {}\n");

    let mut around = vim(text, vec![comment], (0, 5));
    around.keys("da/");
    assert_eq!(around.text(), "fn a() {}\n");
}

#[test]
fn classes_and_comments_are_apart_from_functions() {
    let text = "impl A {\n    fn f() {}\n}\n";
    let objects = vec![
        Object {
            kind: ObjectKind::Class,
            around: (0, 0)..(2, 1),
            inner: Some((1, 4)..(1, 13)),
        },
        Object {
            kind: ObjectKind::Function,
            around: (1, 4)..(1, 13),
            inner: None,
        },
    ];
    let mut vim = vim(text, objects, (1, 6));
    vim.keys("dic");
    assert_eq!(vim.text(), "impl A {\n}\n");
    vim.keys("da/");
    assert_eq!(vim.text(), "impl A {\n}\n");
}

#[test]
fn without_objects_the_syntax_objects_do_nothing() {
    let mut vim = Vim::new(CODE);
    vim.set_cursor(1, 4);
    let done = vim.keys("dafdicda/");
    assert!(done.replacements.is_empty());
    assert_eq!(vim.text(), CODE);
}

#[test]
fn places_of_a_crlf_text_are_those_of_the_copy() {
    let text = CODE.replace('\n', "\r\n");
    let mut vim = vim(&text, code_objects(), (6, 8));
    let done = vim.keys("daf");
    let after = crate::tests::apply(&text, true, &done.replacements).expect("replacements within the text");
    assert_eq!(
        after,
        "fn one() {\r\n    let x = 1;\r\n}\r\n\r\nfn two() {\r\n    let c = ;\r\n}\r\n\r\nfn three() {}\r\n"
    );
}

const PYTHON: &str = "def f():
    a = 1

    if a:
        b = 2
    return a
x = 3
";

#[test]
fn indentation_objects_take_the_block_and_the_line_above_without_a_grammar() {
    let cases = [
        ((4, 8), "dii", "def f():\n    a = 1\n\n    if a:\n    return a\nx = 3\n"),
        ((1, 4), "dii", "def f():\nx = 3\n"),
        ((2, 0), "dii", "def f():\nx = 3\n"),
        ((1, 4), "dai", "x = 3\n"),
        ((4, 8), "dai", "def f():\n    a = 1\n\n    return a\nx = 3\n"),
        ((4, 8), "d2ii", "def f():\nx = 3\n"),
        ((4, 8), "2dai", "x = 3\n"),
    ];
    for (at, keys, after) in cases {
        let mut vim = Vim::new(PYTHON);
        vim.set_cursor(at.0, at.1);
        vim.keys(keys);
        assert_eq!(vim.text(), after, "{keys} at {at:?}");
    }
}

#[test]
fn indentation_objects_work_in_visual_mode_and_repeat() {
    let mut visual = Vim::new(PYTHON);
    visual.set_cursor(4, 8);
    visual.keys("vai");
    assert_eq!(visual.selection().map(|(first, last)| (first.0, last.0)), Some((3, 4)));

    let text = "a:\n    one\nb:\n    two\n";
    let mut repeat = Vim::new(text);
    repeat.set_cursor(1, 4);
    repeat.keys("dii");
    repeat.set_cursor(1, 0);
    repeat.keys("j.");
    assert_eq!(repeat.text(), "a:\nb:\n");
}
