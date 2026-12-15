use std::time::{Duration, Instant};

use super::*;

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

fn parse(diff: &str) -> Vec<(Kind, &str)> {
    diff.lines()
        .map(|line| match line.split_at(1) {
            ("-", rest) => (Kind::Removed, rest),
            ("+", rest) => (Kind::Added, rest),
            (_, rest) => (Kind::Same, rest),
        })
        .collect()
}

fn changed<'a>(text: &'a str, marks: &Marks) -> Vec<&'a str> {
    marks.changed.iter().map(|r| &text[r.clone()]).collect()
}

#[test]
fn a_changed_word_is_marked_on_both_sides() {
    let lines = parse(" fn a() {\n-    let count = old_value + 1;\n+    let count = new_value + 1;\n }");
    let marks = marks(&lines, soon());
    assert_eq!(changed(lines[1].1, &marks[1]), ["old_value"]);
    assert_eq!(changed(lines[2].1, &marks[2]), ["new_value"]);
    assert!(marks[0].is_empty() && marks[3].is_empty());
}

#[test]
fn ranges_are_bytes_of_the_original_text() {
    let lines = parse("-\tgrüße = \"alt\";\n+\tgrüße = \"neu\";");
    let marks = marks(&lines, soon());
    assert_eq!(marks[0].changed, vec![12..15]);
    assert_eq!(changed(lines[1].1, &marks[1]), ["neu"]);
}

#[test]
fn neighbouring_changes_split_only_by_spaces_join() {
    let lines = parse("-let a = one two three;\n+let a = uno dos three;");
    let marks = marks(&lines, soon());
    assert_eq!(changed(lines[0].1, &marks[0]), ["one two"]);
    assert_eq!(changed(lines[1].1, &marks[1]), ["uno dos"]);
}

#[test]
fn a_line_rewritten_as_a_whole_gets_no_word_marks() {
    let lines = parse("-alpha beta gamma\n+completely different words");
    assert!(marks(&lines, soon()).iter().all(Marks::is_empty));
}

#[test]
fn lines_pair_in_order_and_extra_ones_stay_unmarked() {
    let lines = parse("-a = 1;\n-b = 2;\n+a = 10;\n+b = 20;\n+c = 30;");
    let marks = marks(&lines, soon());
    assert_eq!(changed(lines[0].1, &marks[0]), ["1"]);
    assert_eq!(changed(lines[2].1, &marks[2]), ["10"]);
    assert_eq!(changed(lines[1].1, &marks[1]), ["2"]);
    assert_eq!(changed(lines[3].1, &marks[3]), ["20"]);
    assert!(marks[4].is_empty());
}

#[test]
fn an_added_line_before_a_removed_one_does_not_pair_with_it() {
    let lines = parse("+let a = 1;\n-let a = 2;");
    assert!(marks(&lines, soon()).iter().all(Marks::is_empty));
}

#[test]
fn a_block_moved_elsewhere_links_both_sides() {
    let diff = "-fn moved() {\n-    first();\n\
                -\n-    second();\n-}\n same\n same\n\
                +    fn moved() {\n+        first();\n+\n+        second();\n+    }";
    let lines = parse(diff);
    let marks = marks(&lines, soon());
    for (step, mark) in marks.iter().take(5).enumerate() {
        assert_eq!(mark.moved, Some(7 + step), "line {step}");
        assert_eq!(marks[7 + step].moved, Some(step), "line {}", 7 + step);
        assert!(mark.changed.is_empty());
    }
}

#[test]
fn a_block_needs_three_lines_that_are_not_blank() {
    let lines = parse("-one();\n-\n-two();\n x\n+one();\n+\n+two();");
    assert!(marks(&lines, soon()).iter().all(|m| m.moved.is_none()));
    let lines = parse("-one();\n-two();\n-three();\n x\n+one();\n+two();\n+three();");
    let marks = marks(&lines, soon());
    let changed = lines.iter().zip(&marks).filter(|((kind, _), _)| *kind != Kind::Same);
    assert!(changed.clone().count() == 6 && changed.into_iter().all(|(_, m)| m.moved.is_some()));
    assert!(marks[3].moved.is_none());
}

#[test]
fn trailing_blank_lines_stay_out_of_a_moved_block() {
    let lines = parse("-a();\n-b();\n-c();\n-\n x\n+a();\n+b();\n+c();\n+");
    let marks = marks(&lines, soon());
    assert_eq!(marks[2].moved, Some(7));
    assert_eq!(marks[3].moved, None);
    assert_eq!(marks[8].moved, None);
}

#[test]
fn new_indentation_in_place_is_no_move() {
    let lines = parse("-a();\n-b();\n-c();\n+if x {\n+    a();\n+    b();\n+    c();\n+}");
    let marks = marks(&lines, soon());
    assert!(marks.iter().all(|m| m.moved.is_none()));
}

#[test]
fn many_equal_lines_stay_fast_and_each_line_moves_at_most_once() {
    let mut diff = String::new();
    for _ in 0..2000 {
        diff.push_str("-}\n");
    }
    diff.push_str(" x\n");
    for _ in 0..2000 {
        diff.push_str("+}\n");
    }
    let lines = parse(&diff);
    let started = Instant::now();
    let marks = marks(&lines, soon());
    assert!(started.elapsed() < Duration::from_secs(2));
    for (index, mark) in marks.iter().enumerate() {
        if let Some(other) = mark.moved {
            assert_eq!(marks[other].moved, Some(index));
        }
    }
}

#[test]
fn a_passed_deadline_leaves_everything_unmarked() {
    let lines = parse("-let a = 1;\n+let a = 2;");
    assert!(marks(&lines, Instant::now()).iter().all(Marks::is_empty));
}

#[test]
fn very_long_lines_get_no_marks() {
    let long_old = format!("{} old", "x".repeat(MAX_LINE_CHARS));
    let long_new = format!("{} new", "x".repeat(MAX_LINE_CHARS));
    let lines = vec![(Kind::Removed, long_old.as_str()), (Kind::Added, long_new.as_str())];
    assert!(marks(&lines, soon()).iter().all(Marks::is_empty));
    let wide = "ü".repeat(MAX_LINE_CHARS / 2 + 1);
    assert!(too_long(&"x".repeat(MAX_LINE_CHARS + 1)));
    assert!(!too_long(&wide), "characters count, not bytes");
}

#[test]
fn words_are_letters_digits_and_underscores_and_punctuation_stands_alone() {
    let text = "a_b1 (x)  ü";
    let words: Vec<&str> = tokens(text).into_iter().map(|r| &text[r]).collect();
    assert_eq!(words, ["a_b1", " ", "(", "x", ")", "  ", "ü"]);
}
