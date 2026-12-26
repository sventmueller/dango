//! Comments that stand on their own (E515). The number of a decision in docs/plan.md or a phase is a reference in
//! parentheses, never part of the sentence, so the reason reads without looking the number up; and it stands in a
//! module's `//!` docs alone, where one place says which decisions the module carries out. Those still in item docs and
//! line comments are under a ceiling.

use crate::ceilings::Places;
use crate::source::{Comment, Workspace, line_comments};

/// The words that belong to a reference beside its number, as in `F17 in docs/phase-15.md` or `Tapa's E55`.
const BESIDE: [&str; 10] = [
    "in", "of", "and", "or", "see", "phase", "Phase", "stage", "Review", "Tapa's",
];

/// The comments whose sentence needs a decision's number.
pub(super) fn leaning(ws: &Workspace) -> Vec<String> {
    let mut problems = Vec::new();
    for source in &ws.files {
        for said in said(&source.text) {
            if let Some(number) = said.sentence.split(not_in_word).find(|word| is_decision(word)) {
                problems.push(format!(
                    "{}:{}: the comment only makes sense to who looks up {number}; say it in words, and name the \
                     number, if at all, in parentheses in the module's //! docs (E515)",
                    source.relative, said.line
                ));
            }
        }
    }
    problems
}

/// The references to plan numbers in item docs and line comments.
pub(super) fn numbered(ws: &Workspace) -> Places {
    let mut places = Places::new();
    for source in &ws.files {
        let outside = said(&source.text).into_iter().filter(|said| said.marker != "//!");
        let lines: Vec<usize> = outside
            .flat_map(|said| said.groups)
            .filter(|(_, group)| names_number(group))
            .map(|(line, _)| line)
            .collect();
        if !lines.is_empty() {
            places.insert(source.relative.clone(), lines);
        }
    }
    places
}

/// A comment over one or more lines, without its code spans.
struct Said {
    /// The line it begins on.
    line: usize,
    marker: &'static str,
    /// The words outside parentheses.
    sentence: String,
    /// The outermost parentheses, each with the line it opens on and what is in it.
    groups: Vec<(usize, String)>,
}

/// The comments of `text`, those of one form on lines that follow each other as one.
fn said(text: &str) -> Vec<Said> {
    let comments = line_comments(text);
    comments
        .chunk_by(|a, b| a.line + 1 == b.line && a.marker == b.marker)
        .filter_map(read)
        .collect()
}

fn read(lines: &[Comment]) -> Option<Said> {
    let first = lines.first()?;
    let mut said = Said {
        line: first.line,
        marker: first.marker,
        sentence: String::new(),
        groups: Vec::new(),
    };
    let (mut depth, mut code) = (0usize, false);
    for comment in lines {
        for c in comment.text.chars().chain([' ']) {
            match c {
                '`' => code = !code,
                '(' if !code && depth == 0 => {
                    depth = 1;
                    said.groups.push((comment.line, String::new()));
                    continue;
                }
                '(' if !code => depth += 1,
                ')' if !code => depth = depth.saturating_sub(1),
                _ if code => continue,
                _ => {}
            }
            match said.groups.last_mut() {
                Some((_, group)) if depth > 0 => group.push(c),
                _ => said.sentence.push(c),
            }
        }
    }
    Some(said)
}

fn not_in_word(c: char) -> bool {
    !c.is_alphanumeric()
}

/// Whether the parenthesised `group` refers to the plan: it names a decision, or a part of it is nothing but a
/// reference, since other letters with a number, such as the gate `G2`, are words of their own as well.
fn names_number(group: &str) -> bool {
    group.split(not_in_word).any(is_decision) || group.split([',', ';']).any(is_reference)
}

/// Whether `word` is the number of a decision, `E` and up to three digits.
fn is_decision(word: &str) -> bool {
    word.strip_prefix('E').is_some_and(is_short_number)
}

fn is_short_number(digits: &str) -> bool {
    (1..=3).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Whether `part` is only plan numbers and what says where they are written down.
fn is_reference(part: &str) -> bool {
    let mut words = part
        .split(|c: char| c.is_whitespace() || c == '–')
        .filter(|word| !word.is_empty());
    let mut numbered = false;
    words.all(|word| {
        let number = is_plan_number(word);
        numbered |= number;
        number || BESIDE.contains(&word) || word.starts_with("docs/") || is_short_number(word)
    }) && numbered
}

/// Whether `word` is a number of the plan or a phase: a capital letter and up to three digits, perhaps with the letter
/// of a part, as in `C66` and `B7a`, or one of docs/snappy.md, as in `SN-M5`.
fn is_plan_number(word: &str) -> bool {
    let word = word.strip_prefix("SN-").unwrap_or(word);
    let Some(rest) = word.strip_prefix(|c: char| c.is_ascii_uppercase()) else {
        return false;
    };
    is_short_number(rest.strip_suffix(|c: char| c.is_ascii_lowercase()).unwrap_or(rest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::snippets;

    fn found(code: &str) -> (Vec<String>, Vec<usize>) {
        let ws = snippets(&[("src/a.rs", code)]);
        let place = |problem: String| problem.split(':').nth(1).unwrap().to_string();
        let numbered = numbered(&ws).remove("src/a.rs").unwrap_or_default();
        (leaning(&ws).into_iter().map(place).collect(), numbered)
    }

    #[test]
    fn a_number_may_follow_the_words_but_not_replace_them() {
        let code = "//! Never blocks (E197).\n//!\n//! The bound of\n//! E197.\nfn a() { let s = \"// E1\"; }\n\
                    /// As `E12` prints.\nfn b() {} // the error E0502\n\n// As E3 says.\n";
        assert_eq!(found(code), (vec!["1".to_string(), "9".to_string()], vec![]));
    }

    #[test]
    fn references_count_outside_a_modules_docs_only() {
        let code = "//! A module (E207, C66).\n/// An item (E207).\n/// Two (R30) of them (docs/phase-24.md,\n/// C1).\n\
                    fn a() {} // a line (F17 in docs/phase-15.md)\n/// (SN-M5), (B7a), (Tapa's F2), (E1–E5), (phase 15 G8), (red dot, E94)\n\
                    fn b() {}\n// a (nested (E3) group)\n";
        assert_eq!(found(code), (vec![], vec![2, 3, 3, 5, 6, 6, 6, 6, 6, 6, 8]));
    }

    #[test]
    fn code_and_other_letters_with_numbers_do_not_count() {
        let code = "/// The key (`F5`), the gate (it waits for G2), the prompt (PS2), a file (docs/plan.md), a code (E0502), \
                    a step (2).\nfn a() {}\n";
        assert_eq!(found(code), (vec![], vec![]));
    }
}
