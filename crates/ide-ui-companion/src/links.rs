//! Markdown whose links show as their text, as the iPhone draws none.

/// `text` with every `[label](target)` outside code as its label.
pub(crate) fn unlink(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut paragraph = 0;
    let mut fence: Option<&str> = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let mark = fence_of(line);
        let (inside, blank) = (fence.is_some(), line.trim().is_empty());
        if inside || blank || mark.is_some() {
            unlink_paragraph(&text[paragraph..at], &mut out);
            out.push_str(line);
            paragraph = at + line.len();
        }
        fence = match (fence, mark) {
            (None, mark) => mark,
            (Some(open), Some(mark)) if mark.starts_with(open) && line.trim() == mark => None,
            (open, _) => open,
        };
        at += line.len();
    }
    unlink_paragraph(&text[paragraph..], &mut out);
    out
}

/// The backticks or tildes with which `line` opens or closes a code block.
fn fence_of(line: &str) -> Option<&str> {
    let line = line.trim_start();
    let mark = line.chars().next().filter(|mark| matches!(mark, '`' | '~'))?;
    let run = &line[..run_of(line, mark)];
    // Backticks after them make it a code span within a line.
    (run.len() >= 3 && !(mark == '`' && line[run.len()..].contains('`'))).then_some(run)
}

/// How many `mark`s `text` starts with, one byte each.
fn run_of(text: &str, mark: char) -> usize {
    text.len() - text.trim_start_matches(mark).len()
}

fn unlink_paragraph(text: &str, out: &mut String) {
    let mut rest = text;
    while let Some(at) = rest.find(['`', '[']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if let Some((label, behind)) = link(rest) {
            out.push_str(label);
            rest = behind;
            continue;
        }
        let copied = if rest.starts_with('`') { code_span(rest) } else { 1 };
        out.push_str(&rest[..copied]);
        rest = &rest[copied..];
    }
    out.push_str(rest);
}

/// The label of the link `text` starts with, and what follows the link.
fn link(text: &str) -> Option<(&str, &str)> {
    let label = &text[1..closing(text, '[', ']')?];
    let target = text[label.len() + 2..]
        .strip_prefix('(')
        .map(|_| &text[label.len() + 2..])?;
    let end = closing(target, '(', ')')?;
    Some((label, &target[end + 1..]))
}

/// Where the bracket `open` that `text` starts with closes.
fn closing(text: &str, open: char, close: char) -> Option<usize> {
    let mut depth = 0_usize;
    for (at, found) in text.char_indices() {
        if found == open {
            depth += 1;
        } else if depth == 0 {
            return None;
        } else if found == close {
            depth -= 1;
            if depth == 0 {
                return Some(at);
            }
        }
    }
    None
}

/// The length of the code span `text` starts with, or of its backticks where nothing closes them.
fn code_span(text: &str) -> usize {
    let ticks = run_of(text, '`');
    let mut at = ticks;
    while let Some(next) = text[at..].find('`') {
        let run = run_of(&text[at + next..], '`');
        at += next + run;
        if run == ticks {
            return at;
        }
    }
    ticks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_links_lose_their_brackets_and_code_stays_as_written() {
        let code = "```rust\nhandlers[i](event);\n```";
        assert_eq!(unlink(code), code);
        assert_eq!(unlink("Rufe `table[0](x)` auf."), "Rufe `table[0](x)` auf.");
        assert_eq!(unlink("- [x] siehe [Plan](a.md)"), "- [x] siehe Plan");
        assert_eq!(unlink("a[0] und [`b`](b.rs) und [c](c.rs)"), "a[0] und `b` und c");
    }

    #[test]
    fn a_code_block_ends_with_the_marks_it_began_with() {
        let nested = "````\n```\na[i](x)\n```\n~~~\nb[i](x)\n````\n[c](d)\n";
        assert_eq!(unlink(nested), nested.replace("[c](d)", "c"));
        assert_eq!(unlink("~~~\na[i](x)"), "~~~\na[i](x)", "a block that still streams");
        assert_eq!(unlink("``a`[i](x)`` [c](d)"), "``a`[i](x)`` c");
        assert_eq!(unlink("ein ` allein und [c](d)"), "ein ` allein und c");
    }

    #[test]
    fn a_link_may_hold_brackets_and_span_lines_but_not_paragraphs() {
        assert_eq!(unlink("[a[0]](x.md) [f](g(h).md)!"), "a[0] f!");
        assert_eq!(unlink("[siehe [Plan](a.md)]"), "[siehe Plan]");
        assert_eq!(unlink("[zwei\nZeilen](a.md)"), "zwei\nZeilen");
        assert_eq!(unlink("offen [\n\n[Plan](a.md)"), "offen [\n\nPlan");
    }
}
