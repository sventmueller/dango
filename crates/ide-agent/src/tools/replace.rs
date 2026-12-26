//! The replacements of one edit (E360): each found in the text as it was before the edit, exactly or, only where that
//! finds nothing, once with whitespace and indentation ignored; none overlapping another; all applied at once.

use std::ops::Range;

use serde_json::Value;

use super::required;
use crate::notes::ToolNote;

/// One replacement the model asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Replacement {
    pub(crate) old: String,
    pub(crate) new: String,
    /// Every occurrence, not just the one.
    pub(crate) all: bool,
}

/// Why a replacement cannot be applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Miss {
    Empty,
    Same,
    NotFound,
    Ambiguous(usize),
    /// It overlaps the replacement at this place in the list.
    Overlaps(usize),
}

/// The replacements of an edit's input: the list in `edits`, or the one its top-level fields name; what is missing
/// where one of them is incomplete.
pub(crate) fn listed(input: &Value) -> Result<Vec<Replacement>, ToolNote> {
    let one = |item: &Value| -> Result<Replacement, ToolNote> {
        Ok(Replacement {
            old: required(item, "old_string")?.to_string(),
            new: required(item, "new_string")?.to_string(),
            all: item.get("replace_all").and_then(Value::as_bool).unwrap_or(false),
        })
    };
    let missing = || ToolNote::MissingField("edits".to_string());
    match input.get("edits") {
        Some(Value::Array(items)) if items.is_empty() => Err(missing()),
        Some(Value::Array(items)) => (items.iter().enumerate())
            .map(|(n, item)| {
                one(item).map_err(|note| match items.len() {
                    1 => note,
                    _ => ToolNote::InEdit {
                        edit: n + 1,
                        note: Box::new(note),
                    },
                })
            })
            .collect(),
        Some(_) => one(input).map(|edit| vec![edit]).map_err(|_| missing()),
        None => one(input).map(|edit| vec![edit]),
    }
}

/// `before` with every one of `edits` applied, and how many places changed; the place in the list of the first
/// replacement that cannot be applied, and why.
pub(crate) fn apply(before: &str, edits: &[Replacement]) -> Result<(String, usize), (usize, Miss)> {
    let mut found: Vec<(Range<usize>, String, usize)> = Vec::new();
    for (n, edit) in edits.iter().enumerate() {
        if edit.old.is_empty() {
            return Err((n, Miss::Empty));
        }
        if edit.old == edit.new {
            return Err((n, Miss::Same));
        }
        let exact = exact(before, &edit.old);
        let new = |range: &Range<usize>| {
            if edit.old.contains('\r') {
                edit.new.clone()
            } else {
                with_line_ends(&edit.new, line_end(before, range))
            }
        };
        match exact.len() {
            0 => {
                let (range, new) = tolerant(before, &edit.old, &edit.new).map_err(|miss| (n, miss))?;
                found.push((range, new, n));
            }
            1 => found.push((exact[0].clone(), new(&exact[0]), n)),
            count if !edit.all => return Err((n, Miss::Ambiguous(count))),
            _ => found.extend(exact.into_iter().map(|range| (range.clone(), new(&range), n))),
        }
    }
    found.sort_by_key(|(range, _, n)| (range.start, *n));
    for pair in found.windows(2) {
        let ((first, _, a), (second, _, b)) = (&pair[0], &pair[1]);
        if second.start < first.end {
            return Err(((*a).max(*b), Miss::Overlaps((*a).min(*b))));
        }
    }
    let mut after = String::with_capacity(before.len());
    let mut at = 0;
    for (range, new, _) in &found {
        after.push_str(&before[at..range.start]);
        after.push_str(new);
        at = range.end;
    }
    after.push_str(&before[at..]);
    Ok((after, found.len()))
}

/// Where `old` stands in `text` as it is or, where it has no carriage return itself, with the line ends of Windows.
fn exact(text: &str, old: &str) -> Vec<Range<usize>> {
    let places = |old: &str| -> Vec<Range<usize>> {
        (text.match_indices(old))
            .map(|(at, found)| at..at + found.len())
            .collect()
    };
    let mut found = places(old);
    if old.contains('\n') && !old.contains('\r') {
        let windows = places(&with_line_ends(old, "\r\n"));
        // One that begins with a line end is found inside the Windows line end as well.
        found.retain(|plain| {
            let next = windows.partition_point(|whole| whole.end <= plain.start);
            windows.get(next).is_none_or(|whole| whole.start >= plain.end)
        });
        found.extend(windows);
        found.sort_by_key(|range| range.start);
    }
    found
}

/// The line end `text` has in `range`, else after it, else before it.
fn line_end(text: &str, range: &Range<usize>) -> &'static str {
    let next = text[range.start..].find('\n').map(|at| range.start + at);
    match next.or_else(|| text[..range.start].rfind('\n')) {
        Some(at) if text[..at].ends_with('\r') => "\r\n",
        _ => "\n",
    }
}

fn with_line_ends(text: &str, end: &str) -> String {
    if end == "\n" {
        return text.to_string();
    }
    text.replace("\r\n", "\n").replace('\n', end)
}

/// The one place where `old` stands in `text` with whitespace and indentation ignored, as whole lines, and `new`
/// indented as that place is. A line of `new` whose indentation goes back to none of `old` is not guessed at.
fn tolerant(text: &str, old: &str, new: &str) -> Result<(Range<usize>, String), Miss> {
    let old = trimmed_lines(old);
    let wanted: Vec<String> = old.iter().map(|line| collapsed(line)).collect();
    if wanted.is_empty() {
        return Err(Miss::NotFound);
    }
    let lines = line_ranges(text);
    let hits: Vec<usize> = (0..lines.len().saturating_sub(wanted.len() - 1))
        .filter(|&start| {
            wanted
                .iter()
                .enumerate()
                .all(|(k, want)| collapsed(&text[lines[start + k].clone()]) == *want)
        })
        .collect();
    let start = match hits.as_slice() {
        [] => return Err(Miss::NotFound),
        [one] => *one,
        many => return Err(Miss::Ambiguous(many.len())),
    };
    let range = lines[start].start..lines[start + wanted.len() - 1].end;
    let indents: Vec<(&str, &str)> = (old.iter().zip(&lines[start..]))
        .filter(|(line, _)| !line.trim().is_empty())
        .map(|(line, place)| (indent(line), indent(&text[place.clone()])))
        .collect();
    let reindented: Option<Vec<String>> = trimmed_lines(new)
        .iter()
        .map(|line| {
            if line.trim().is_empty() {
                return Some(String::new());
            }
            let known = indents.iter().filter(|(had, _)| line.starts_with(had));
            // The first of equally long ones, as `max_by_key` takes the last.
            let (had, has) = known.rev().max_by_key(|(had, _)| had.len())?;
            Some(format!("{has}{}", &line[had.len()..]))
        })
        .collect();
    let end = line_end(text, &range);
    Ok((range, reindented.ok_or(Miss::NotFound)?.join(end)))
}

/// The lines of `text` without the empty ones at its start and end, and without line ends.
fn trimmed_lines(text: &str) -> Vec<&str> {
    let lines: Vec<&str> = text.lines().collect();
    let first = lines.iter().position(|line| !line.trim().is_empty());
    let last = lines.iter().rposition(|line| !line.trim().is_empty());
    match (first, last) {
        (Some(first), Some(last)) => lines[first..=last].to_vec(),
        _ => Vec::new(),
    }
}

/// Where each line of `text` stands, without its line end.
fn line_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches('\n').trim_end_matches('\r');
        ranges.push(at..at + body.len());
        at += line.len();
    }
    ranges
}

/// `line` with its whitespace trimmed and each run inside it as one space.
fn collapsed(line: &str) -> String {
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn indent(line: &str) -> &str {
    &line[..line.len() - line.trim_start().len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(old: &str, new: &str) -> Replacement {
        Replacement {
            old: old.into(),
            new: new.into(),
            all: false,
        }
    }

    #[test]
    fn several_replacements_are_found_in_the_text_before_and_applied_at_once() {
        let before = "fn a() {}\nfn b() {}\nfn c() {}\n";
        let edits = [
            edit("fn c", "fn z"),
            edit("fn a", "fn b"),
            edit("fn b() {}", "fn y() {}"),
        ];
        assert_eq!(
            apply(before, &edits),
            Ok(("fn b() {}\nfn y() {}\nfn z() {}\n".to_string(), 3)),
            "the second edit's new text is not searched by the third"
        );
    }

    #[test]
    fn overlapping_replacements_are_refused_and_name_both() {
        let before = "let x = 1;\nlet y = 2;\n";
        let edits = [edit("x = 1;\nlet y", "x = 3;\nlet y"), edit("let y = 2", "let y = 4")];
        assert_eq!(apply(before, &edits), Err((1, Miss::Overlaps(0))));
        let twice = [edit("let x", "let a"), edit("let x", "let b")];
        assert_eq!(apply(before, &twice), Err((1, Miss::Overlaps(0))));
    }

    #[test]
    fn an_exact_hit_wins_over_a_tolerant_one() {
        let before = "    if a {\n        go();\n    }\nif a {\ngo();\n}\n";
        assert_eq!(
            apply(before, &[edit("if a {\ngo();\n}", "if b {\ngo();\n}")]),
            Ok(("    if a {\n        go();\n    }\nif b {\ngo();\n}\n".to_string(), 1))
        );
    }

    #[test]
    fn a_tolerant_hit_takes_the_files_indentation_and_only_when_it_is_the_one() {
        let before = "fn main() {\n        let x =  1;\n        print(x);\n}\n";
        let found = apply(
            before,
            &[edit("let x = 1;\nprint(x);\n", "let x = 2;\n    print(x);\n")],
        );
        assert_eq!(
            found,
            Ok((
                "fn main() {\n        let x = 2;\n            print(x);\n}\n".to_string(),
                1
            ))
        );
        let twice = "  a();\n\n    a();\n";
        assert_eq!(apply(twice, &[edit("a( );", "b();")]), Err((0, Miss::NotFound)));
        assert_eq!(apply(twice, &[edit(" a(); ", "b();")]), Err((0, Miss::Ambiguous(2))));
    }

    #[test]
    fn crlf_files_keep_their_line_ends_and_single_edits_behave_as_before() {
        let before = "a\r\nb\r\nb\r\n";
        assert_eq!(
            apply(before, &[edit("a\nb", "x\ny")]),
            Ok(("x\r\ny\r\nb\r\n".to_string(), 1))
        );
        assert_eq!(apply(before, &[edit("b", "c")]), Err((0, Miss::Ambiguous(2))));
        let all = Replacement {
            all: true,
            ..edit("b", "c")
        };
        assert_eq!(apply(before, &[all]), Ok(("a\r\nc\r\nc\r\n".to_string(), 2)));
        assert_eq!(apply(before, &[edit("", "c")]), Err((0, Miss::Empty)));
        assert_eq!(apply(before, &[edit("a", "a")]), Err((0, Miss::Same)));
    }

    #[test]
    fn the_list_and_the_single_fields_read_alike() {
        let single = serde_json::json!({"path": "a", "old_string": "x", "new_string": "y", "replace_all": true});
        let list =
            serde_json::json!({"path": "a", "edits": [{"old_string": "x", "new_string": "y", "replace_all": true}]});
        assert_eq!(listed(&single), listed(&list));
        assert_eq!(listed(&single).unwrap().len(), 1);
    }

    #[test]
    fn an_incomplete_replacement_is_named_with_its_place_and_field() {
        let field = |name: &str| ToolNote::MissingField(name.into());
        let list = serde_json::json!({"edits": [{"old_string": "x", "new_string": "y"}, {"old_string": "z"}]});
        let second = ToolNote::InEdit {
            edit: 2,
            note: Box::new(field("new_string")),
        };
        assert_eq!(listed(&list), Err(second));
        assert_eq!(
            listed(&serde_json::json!({"old_string": "x"})),
            Err(field("new_string"))
        );
        assert_eq!(listed(&serde_json::json!({"edits": []})), Err(field("edits")));
        assert_eq!(listed(&serde_json::json!({"edits": "x"})), Err(field("edits")));
    }

    #[test]
    fn a_tolerant_hit_keeps_a_line_that_leaves_the_block_outside_it() {
        let before = "def f():\n\tif a:\n\t\tfoo()\n\tbar()\n";
        let edits = [edit("        foo()\n    bar()", "        foo2()\n    bar()")];
        assert_eq!(
            apply(before, &edits),
            Ok(("def f():\n\tif a:\n\t\tfoo2()\n\tbar()\n".to_string(), 1))
        );
    }

    #[test]
    fn an_edit_among_mixed_line_ends_keeps_those_of_its_place() {
        assert_eq!(
            apply("a\nb\nc\r\n", &[edit("a\nb", "x\ny")]),
            Ok(("x\ny\nc\r\n".to_string(), 1))
        );
    }

    #[test]
    fn a_line_new_to_the_block_follows_the_line_it_is_indented_from() {
        let before = "def f():\n\tif a:\n\t\tfoo()\n\tbar()\n";
        let deeper = edit(
            "    if a:\n        foo()",
            "    if a:\n        if b:\n            foo()",
        );
        assert_eq!(
            apply(before, &[deeper]),
            Ok(("def f():\n\tif a:\n\t\tif b:\n\t\t    foo()\n\tbar()\n".to_string(), 1))
        );
        let outside = edit("        foo()", "        foo2()\n    baz()");
        assert_eq!(
            apply(before, &[outside]),
            Err((0, Miss::NotFound)),
            "how far `baz` stands to the left cannot be told"
        );
    }

    #[test]
    fn a_text_with_either_line_end_is_found_wherever_it_stands() {
        let before = "a\nb\n--\r\na\r\nb\r\n";
        assert_eq!(apply(before, &[edit("a\nb", "x\ny")]), Err((0, Miss::Ambiguous(2))));
        let all = Replacement {
            all: true,
            ..edit("a\nb", "x\ny")
        };
        assert_eq!(apply(before, &[all]), Ok(("x\ny\n--\r\nx\r\ny\r\n".to_string(), 2)));
        assert_eq!(apply("a\r\nb", &[edit("\nb", "")]), Ok(("a".to_string(), 1)));
        assert_eq!(
            apply("a\r\nb", &[edit("b", "b\nc")]),
            Ok(("a\r\nb\r\nc".to_string(), 1))
        );
    }
}
