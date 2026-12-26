//! What a model's answer proposes in the place of a passage. Models wrap code in fences, announce it, drop or add the
//! line breaks at its ends and lose the indentation the passage stands in; all of that is put right here, by the
//! passage and what surrounds it.

use super::Passage;

/// How a line that only announces the text starts, in lower case.
const ANNOUNCED: [&str; 19] = [
    "here is",
    "here's",
    "here’s",
    "here are",
    "here you go",
    "below is",
    "sure,",
    "sure!",
    "certainly,",
    "certainly!",
    "of course,",
    "of course!",
    "hier ist",
    "hier sind",
    "natürlich,",
    "natürlich!",
    "gerne,",
    "gerne!",
    "gern,",
];
/// The widest indentation taken for one level.
const WIDEST: usize = 8;
/// The deepest indentation, in bytes, an answer's lines are moved to; a line that starts further in is no code whose
/// depth the others share.
const DEEPEST: usize = 256;
/// How many lines before a fence may be the model's own words.
const WORDS_BEFORE: usize = 5;

/// The text `answer` proposes for `passage`; `None` when there is none. An empty fence proposes to delete the passage.
pub(super) fn clean(answer: &str, marker: &str, passage: &Passage) -> Option<String> {
    let answer = with_plain_breaks(answer);
    let selection = with_plain_breaks(&passage.selection);
    let answer = without_markers(&answer, marker);
    let text = match unfenced(&answer, &selection, passage.prose) {
        Some(Fenced { text, closed }) if text.trim().is_empty() => return closed.then(String::new),
        Some(Fenced { text, .. }) => text,
        None if passage.prose => answer,
        None => without_announcement(&answer, &selection),
    };
    if text.trim().is_empty() {
        return None;
    }
    let text = in_the_files_unit(&text, passage);
    let text = Frame::of(passage, &selection).fit(&text, &selection);
    Some(match line_break(passage) {
        "\n" => text,
        other => text.replace('\n', other),
    })
}

fn with_plain_breaks(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// The line break of the passage, or of the text around it.
fn line_break(passage: &Passage) -> &'static str {
    let first = [&passage.selection, &passage.before, &passage.after]
        .into_iter()
        .find_map(|text| {
            let at = text.find(['\r', '\n'])?;
            Some(match &text.as_bytes()[at..] {
                [b'\r', b'\n', ..] => "\r\n",
                [b'\r', ..] => "\r",
                _ => "\n",
            })
        });
    first.unwrap_or("\n")
}

fn without_markers(answer: &str, marker: &str) -> String {
    if marker.is_empty() || !answer.contains(marker) {
        return answer.to_string();
    }
    let lines = answer.split_inclusive('\n');
    lines.filter(|line| !line.starts_with(marker)).collect()
}

/// What a code fence held, and whether it was closed, which it is not while the answer still comes.
struct Fenced {
    text: String,
    closed: bool,
}

/// The fence a line opens or closes: its character, how many of them, how far the line is indented, and whether a
/// language follows, which only an opening fence has.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Fence {
    mark: char,
    count: usize,
    indent: usize,
    named: bool,
}

fn fence(line: &str) -> Option<Fence> {
    let bare = line.trim_start_matches([' ', '\t']);
    let mark = bare.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let count = bare.chars().take_while(|c| *c == mark).count();
    let rest = &bare[count..];
    (count >= 3 && !rest.contains(mark)).then(|| Fence {
        mark,
        count,
        indent: line.len() - bare.len(),
        named: !rest.trim().is_empty(),
    })
}

/// The text in the fence the model put around its answer, if it did: one that opens the answer, or one after a few
/// lines of the model's own words, unless the passage itself has such fences.
fn unfenced(answer: &str, selection: &str, prose: bool) -> Option<Fenced> {
    let lines: Vec<&str> = answer.split_inclusive('\n').collect();
    let written = |line: &&&str| !is_blank(line);
    let open = lines.iter().position(|line| fence(line).is_some())?;
    let opening = fence(lines[open])?;
    let words = lines[..open].iter().filter(written).count();
    let passage_has_fences = selection.lines().any(|line| fence(line).is_some());
    if words > 0 {
        let own_words = lines[..open].iter().filter(written).all(|line| is_a_sentence(line));
        if prose || passage_has_fences || words > WORDS_BEFORE || !own_words {
            return None;
        }
    }
    let inside = &lines[open + 1..];
    let passage_starts = selection.lines().find(|line| !is_blank(line));
    if passage_starts.is_some_and(|line| fence(line).is_some())
        && inside.iter().find(written).is_none_or(|line| fence(line).is_none())
    {
        return None;
    }
    let closes = |line: &&str| {
        fence(line).is_some_and(|f| {
            f.mark == opening.mark && f.count >= opening.count && f.indent == opening.indent && !f.named
        })
    };
    let close = if prose || passage_has_fences {
        let last = inside.iter().rposition(|line| !is_blank(line));
        match last.filter(|last| closes(&inside[*last])) {
            Some(last) => Some(last),
            // An answer that opens with a fence and goes on after it is a text with a block of code in it.
            None if inside.iter().any(&closes) => return None,
            None => None,
        }
    } else {
        inside.iter().position(closes)
    };
    let mut text = inside[..close.unwrap_or(inside.len())].concat();
    if close.is_none() {
        let last = text.rfind('\n').map_or(0, |at| at + 1);
        if !text[last..].is_empty() && text[last..].chars().all(|c| c == opening.mark) {
            text.truncate(last);
        }
    }
    Some(Fenced {
        text,
        closed: close.is_some(),
    })
}

fn is_a_sentence(line: &str) -> bool {
    let line = line.trim();
    line.starts_with(char::is_alphabetic) && line.contains(' ') && line.ends_with(['.', ':', '!', '?', '…'])
}

/// Whether `line` is a sentence of the model's that leads up to the text, and nothing a file of code may hold, such as
/// the key `sure:`.
fn announces(line: &str) -> bool {
    let Some(words) = line.strip_suffix(':') else {
        return false;
    };
    let lower = words.to_lowercase();
    words.starts_with(char::is_uppercase)
        && words.split_whitespace().count() > 2
        && words
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | ',' | '.' | '!' | '-' | '\'' | '’' | '`'))
        && ANNOUNCED.iter().any(|start| {
            let rest = lower.strip_prefix(start);
            rest.is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
        })
}

/// `answer` without a first line that only announces the text, unless the passage starts with it.
fn without_announcement(answer: &str, selection: &str) -> String {
    let text = answer.trim_start_matches('\n');
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    let line = first.trim();
    if announces(line) && selection.trim_start().lines().next().map(str::trim) != Some(line) {
        rest.to_string()
    } else {
        answer.to_string()
    }
}

fn indentation(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

fn is_blank(line: &str) -> bool {
    line.trim().is_empty()
}

/// How the lines of a text are indented: with tabs, and the narrowest indentation with spaces.
#[derive(Default)]
struct Units {
    tabs: bool,
    spaces: Option<usize>,
}

impl Units {
    fn of(text: &str) -> Units {
        let mut units = Units::default();
        for line in text.lines().filter(|line| !is_blank(line)) {
            match indentation(line).as_bytes() {
                [b'\t', ..] => units.tabs = true,
                // A single space stands before the lines of a block comment, not for a level.
                spaces if spaces.len() > 1 => {
                    units.spaces = Some(units.spaces.map_or(spaces.len(), |least| least.min(spaces.len())));
                }
                _ => {}
            }
        }
        units
    }
}

/// `text` indented with tabs or spaces as the file is, where the file uses only one and the model used only the other.
fn in_the_files_unit(text: &str, passage: &Passage) -> String {
    let file = Units::of(&[passage.before.as_str(), &passage.selection, &passage.after].concat());
    let own = Units::of(text);
    let each = |change: &dyn Fn(&str) -> String| {
        text.split_inclusive('\n')
            .map(|line| {
                let indent = indentation(line);
                change(indent) + &line[indent.len()..]
            })
            .collect()
    };
    match (file, own) {
        (
            Units {
                tabs: true,
                spaces: None,
            },
            Units {
                tabs: false,
                spaces: Some(width),
            },
        ) => each(&|indent| "\t".repeat(indent.len() / width) + &" ".repeat(indent.len() % width)),
        (
            Units {
                tabs: false,
                spaces: Some(width),
            },
            Units {
                tabs: true,
                spaces: None,
            },
        ) => each(&|indent| indent.replace('\t', &" ".repeat(width.min(WIDEST)))),
        _ => text.to_string(),
    }
}

/// What the text has to fit into: the line the passage starts in, and the blank ends of the passage.
struct Frame {
    /// The indentation of the line the passage starts in.
    column: String,
    /// Nothing but that indentation stands in front of the passage.
    line_start: bool,
    /// The blank lines the passage starts with, or the indentation of a blank passage.
    head: String,
    /// The blanks and line breaks the passage ends with.
    tail: String,
    /// Text follows on the line where new text is inserted.
    text_follows: bool,
}

impl Frame {
    fn of(passage: &Passage, selection: &str) -> Frame {
        let before = with_plain_breaks(&passage.before);
        let line = before.rsplit('\n').next().unwrap_or_default();
        let after = with_plain_breaks(&passage.after);
        let (mut column, mut line_start) = (indentation(line).to_string(), is_blank(line));
        let content = selection.trim();
        let (mut head, mut tail) = (String::new(), String::new());
        if content.is_empty() {
            let first = selection.split('\n').next().unwrap_or_default();
            head = first.to_string();
            if line_start {
                column.push_str(first);
            }
            if let Some((_, last)) = selection.rsplit_once('\n') {
                tail = format!("\n{last}");
            }
        } else {
            tail.push_str(&selection[selection.trim_end().len()..]);
            let start = selection.len() - selection.trim_start().len();
            if let Some(at) = selection[..start].rfind('\n') {
                head = selection[..=at].to_string();
                (column, line_start) = (String::new(), true);
            }
        }
        Frame {
            column,
            line_start,
            head,
            tail,
            text_follows: selection.is_empty() && after.lines().next().is_some_and(|line| !is_blank(line)),
        }
    }

    /// `text`, which is not blank, in the place of `selection`.
    fn fit(&self, text: &str, selection: &str) -> String {
        let content = text.trim_end();
        let end = &text[content.len()..];
        let start = content.len() - content.trim_start().len();
        let from = content[..start].rfind('\n').map_or(0, |at| at + 1);
        let (blank, content) = content.split_at(from);
        let inserted = selection.is_empty();
        let head = match (super::request::breaks(blank), inserted) {
            (0, _) => self.head.clone(),
            (_, true) if !self.line_start => "\n".to_string(),
            (lines, _) if lines < super::request::breaks(&self.head) => "\n".repeat(lines),
            _ => self.head.clone(),
        };
        let tail = self.tail_after(content, end, inserted);
        let framed = |content: &str| format!("{head}{content}{tail}");
        let moved = framed(&self.indented(content, selection));
        // Where moving whole lines back leaves nothing changed, moving them was what the instruction asked for.
        if moved == selection && self.line_start && self.column.is_empty() {
            framed(content)
        } else {
            moved
        }
    }

    fn tail_after(&self, content: &str, end: &str, inserted: bool) -> String {
        let breaks = super::request::breaks(end);
        if inserted {
            let own_lines = breaks > 0 || (self.line_start && content.contains('\n'));
            return match (self.text_follows, own_lines) {
                (true, true) if self.line_start => format!("\n{}", self.column),
                (true, true) => "\n".to_string(),
                (true, false) => end.to_string(),
                (false, _) => String::new(),
            };
        }
        if (1..super::request::breaks(&self.tail)).contains(&breaks) {
            let last = self.tail.rsplit('\n').next().unwrap_or_default();
            return "\n".repeat(breaks) + last;
        }
        self.tail.clone()
    }

    /// `content` moved to the indentation of the passage, whose first line decides for all of them.
    fn indented(&self, content: &str, selection: &str) -> String {
        let own = indentation(content);
        if self.line_start && self.column.is_empty() {
            let first_line = selection.lines().find(|line| !is_blank(line)).unwrap_or_default();
            return match indentation(first_line).strip_prefix(own) {
                Some(missing) if !missing.is_empty() => shifted(content, missing),
                _ => content.to_string(),
            };
        }
        let (mut content, mut missing) = (content, self.column.as_str());
        if self.line_start {
            if let Some(whole) = content.strip_prefix(missing) {
                return whole.to_string();
            }
            content = &content[own.len()..];
            missing = missing.strip_prefix(own).unwrap_or(missing);
        }
        match content.split_once('\n') {
            Some((first, rest)) if !follows(&self.column, first, rest) => {
                format!("{first}\n{}", shifted(rest, missing))
            }
            _ => content.to_string(),
        }
    }
}

/// Whether the lines `rest` already stand at `column` as the passage's own do, below their line `first`, whose
/// indentation is not part of the passage.
fn follows(column: &str, first: &str, rest: &str) -> bool {
    let mut lines = rest.lines().filter(|line| !is_blank(line)).map(indentation);
    let next = lines.clone().next();
    let opens = first.trim_end().ends_with(['{', '(', '[', ':', '=', '>']);
    lines.all(|indent| indent.starts_with(column)) && !(opens && next == Some(column))
}

fn shifted(text: &str, by: &str) -> String {
    if by.len() > DEEPEST {
        return text.to_string();
    }
    text.split_inclusive('\n')
        .map(|line| {
            if is_blank(line) {
                line.to_string()
            } else {
                format!("{by}{line}")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rewrite::File;

    const MARKER: &str = "#### abcdefghijkl";

    fn passage(before: &str, selection: &str, after: &str) -> Passage {
        Passage::new(File::default(), before, selection, after, 1)
    }

    fn prose(before: &str, selection: &str, after: &str) -> Passage {
        let file = File {
            prose: true,
            ..File::default()
        };
        Passage::new(file, before, selection, after, 1)
    }

    fn cleaned(answer: &str, passage: &Passage) -> String {
        clean(answer, MARKER, passage).unwrap_or_else(|| panic!("{answer:?} proposes nothing"))
    }

    #[test]
    fn a_fence_around_the_answer_goes_with_the_words_around_it() {
        let line = passage("", "let a = 1;\n", "");
        for answer in [
            "let a = 2;\n",
            "let a = 2;",
            "```rust\nlet a = 2;\n```",
            "```rust\nlet a = 2;\n```\n",
            "\n\n~~~\nlet a = 2;\n~~~\n",
            "````\nlet a = 2;\n````",
            "Here is the code:\n\n```rust\nlet a = 2;\n```\n\nIt now uses 2.",
            "I changed the number.\nThis is the result:\n```\nlet a = 2;\n```",
            "Here is the rewritten line:\nlet a = 2;",
            "Hier ist der Code:\n\nlet a = 2;\n",
            "```rust\nlet a = 2;\n```\nUsage:\n```rust\nprint(a);\n```\n",
            "#### abcdefghijkl passage\nlet a = 2;\n#### abcdefghijkl after\n",
            "let a = 2;\r\n",
        ] {
            assert_eq!(cleaned(answer, &line), "let a = 2;\n", "{answer:?}");
        }
    }

    #[test]
    fn an_answer_that_still_comes_shows_what_the_open_fence_holds() {
        let line = passage("", "let a = 1;\n", "");
        assert_eq!(clean("```ru", MARKER, &line), None);
        assert_eq!(clean("```rust\n", MARKER, &line), None);
        assert_eq!(cleaned("```rust\nlet a", &line), "let a\n");
        assert_eq!(cleaned("```rust\nlet a = 2;\n``", &line), "let a = 2;\n");
    }

    #[test]
    fn nothing_is_no_proposal_and_an_empty_fence_deletes() {
        let line = passage("", "let a = 1;\n", "");
        assert_eq!(clean("", MARKER, &line), None);
        assert_eq!(clean(" \n\n", MARKER, &line), None);
        assert_eq!(clean("```\n```", MARKER, &line), Some(String::new()));
    }

    #[test]
    fn fences_that_belong_to_the_text_stay() {
        let guide = prose("", "Run it.\n", "");
        let with_block = "Run it with\n\n```sh\nmake\n```\n\nand wait.\n";
        assert_eq!(cleaned(with_block, &guide), with_block);
        let starts_with_block = "```sh\nmake\n```\nand wait.\n";
        assert_eq!(cleaned(starts_with_block, &guide), starts_with_block);
        let wrapped = format!("```markdown\n{with_block}```\n");
        assert_eq!(cleaned(&wrapped, &guide), with_block);
        let block = prose("", "```sh\nmake\n```\n", "");
        assert_eq!(cleaned("```sh\nmake all\n```", &block), "```sh\nmake all\n```\n");
        assert_eq!(
            cleaned("```markdown\n```sh\nmake all\n```\n```", &block),
            "```sh\nmake all\n```\n"
        );
        let docs = passage("", "def f():\n    pass\n", "");
        let documented = "def f():\n    \"\"\"\n    ```\n    f()\n    ```\n    \"\"\"\n";
        assert_eq!(cleaned(documented, &docs), documented);
        assert_eq!(cleaned(&format!("```python\n{documented}```"), &docs), documented);
    }

    #[test]
    fn a_line_like_an_announcement_stays_where_the_passage_has_it() {
        let text = passage("", "Here is the list:\n- a\n", "");
        assert_eq!(
            cleaned("Here is the list:\n- a\n- b", &text),
            "Here is the list:\n- a\n- b\n"
        );
    }

    #[test]
    fn a_first_line_that_could_be_code_stays() {
        let yaml = passage("", "limits:\n  enabled: false\n", "");
        for answer in [
            "surety:\n  enabled: true\n",
            "sure:\n  enabled: true\n",
            "Sure:\n  enabled: true\n",
            "Here is:\n  enabled: true\n",
            "here is the limit:\n  enabled: true\n",
            "Here is \"the\" limit:\n  enabled: true\n",
            "Here isolation is on:\n  enabled: true\n",
            "The updated limits are:\n  enabled: true\n",
        ] {
            assert_eq!(cleaned(answer, &yaml), answer);
        }
        for announced in [
            "Here you go:",
            "Sure, here is the mapping:",
            "Certainly! Here's the rewritten `limits` block:",
            "Hier ist der Abschnitt:",
        ] {
            let answer = format!("{announced}\nsurety:\n  enabled: true\n");
            assert_eq!(cleaned(&answer, &yaml), "surety:\n  enabled: true\n", "{announced}");
        }
    }

    #[test]
    fn the_line_breaks_at_the_ends_are_the_passages() {
        let fit = |selection: &str, answer: &str| cleaned(answer, &passage("x\n", selection, "y\n"));
        assert_eq!(fit("a", "b\n"), "b");
        assert_eq!(fit("a", "\n\nb\n\n"), "b");
        assert_eq!(fit("a\n", "b"), "b\n");
        assert_eq!(fit("a\n", "b\n\n\n"), "b\n");
        assert_eq!(fit("a\n\n", "b"), "b\n\n");
        assert_eq!(fit("a\n\n\n", "b\n"), "b\n");
        assert_eq!(fit("a ", "b"), "b ");
        assert_eq!(fit("a\n    ", "b\n"), "b\n    ");
        assert_eq!(cleaned("b", &passage("x", "\na", "\n")), "\nb");
        assert_eq!(cleaned("\nb\n", &passage("x", "\n\na", "\n")), "\nb");
        assert_eq!(cleaned("b", &passage("x\n", "\n", "y\n")), "b\n");
    }

    #[test]
    fn a_file_with_windows_line_breaks_keeps_them() {
        let text = passage("x\r\n", "a\r\nb\r\n", "y\r\n");
        assert_eq!(cleaned("c\nd", &text), "c\r\nd\r\n");
        assert_eq!(cleaned("c\nd", &passage("x\r\n", "a", "")), "c\r\nd");
    }

    #[test]
    fn lines_that_lost_the_indentation_of_the_passage_get_it_back() {
        let whole = passage("fn f() {\n", "    if a {\n        b();\n    }\n", "}\n");
        let wanted = "    if c {\n        d();\n    }\n";
        assert_eq!(cleaned("if c {\n    d();\n}", &whole), wanted);
        assert_eq!(cleaned("```\nif c {\n    d();\n}\n```", &whole), wanted);
        assert_eq!(cleaned(wanted, &whole), wanted);
        assert_eq!(
            cleaned("if c {\n\n    d();\n}", &whole),
            "    if c {\n\n        d();\n    }\n"
        );
        let pulled_out = "    f();\n}\n\nfn f() {\n    b();\n";
        assert_eq!(cleaned(pulled_out, &whole), pulled_out);
    }

    #[test]
    fn a_passage_that_starts_behind_its_indentation_keeps_the_first_line_there() {
        let behind = passage("fn f() {\n    ", "if a {\n        b();\n    }", "\n}\n");
        let wanted = "if c {\n        d();\n    }";
        for answer in [
            wanted,
            "if c {\n    d();\n}",
            "    if c {\n        d();\n    }\n",
            "```rust\nif c {\n    d();\n}\n```",
        ] {
            assert_eq!(cleaned(answer, &behind), wanted, "{answer:?}");
        }
        let python = passage("def f():\n    ", "return 1", "\n");
        assert_eq!(cleaned("if a:\n    return 2", &python), "if a:\n        return 2");
        assert_eq!(cleaned("a = 2\n    return a", &python), "a = 2\n    return a");
        assert_eq!(cleaned("a = 2\nreturn a", &python), "a = 2\n    return a");
        let value = passage("fn f() {\n    let a = ", "vec![\n        1,\n    ]", ";\n}\n");
        assert_eq!(cleaned("vec![\n    2,\n]", &value), "vec![\n        2,\n    ]");
        assert_eq!(cleaned("vec![\n        2,\n    ]", &value), "vec![\n        2,\n    ]");
    }

    #[test]
    fn indentation_taken_away_on_purpose_stays_away() {
        let list = prose("", "  - a\n  - b\n", "");
        assert_eq!(cleaned("- a\n- b\n", &list), "- a\n- b\n");
        let behind = passage("  ", "- a\n  - b", "\n");
        assert_eq!(cleaned("- a\n- b", &behind), "- a\n  - b");
    }

    #[test]
    fn tabs_and_spaces_follow_the_file() {
        let tabs = passage("func f() {\n", "\tif a {\n\t\tb()\n\t}\n", "}\n");
        let wanted = "\tif c {\n\t\td()\n\t}\n";
        assert_eq!(cleaned("if c {\n    d()\n}", &tabs), wanted);
        assert_eq!(cleaned("    if c {\n        d()\n    }", &tabs), wanted);
        let spaces = passage("def f():\n", "  a()\n", "");
        assert_eq!(cleaned("if b:\n\ta()", &spaces), "  if b:\n    a()\n");
    }

    #[test]
    fn a_line_that_starts_very_far_in_makes_no_huge_text() {
        let far = " ".repeat(40_000);
        let answer = format!("{}b\n", "\t".repeat(1000));
        let file = passage(&format!("{far}a\n"), "x\n", "");
        assert_eq!(cleaned(&answer, &file).len(), 1000 * WIDEST + 2);
        let behind = passage(&far, "x", "\n");
        let lines = "b\n".repeat(1000);
        assert_eq!(cleaned(&lines, &behind), lines.trim_end());
    }

    #[test]
    fn inserted_text_fits_its_place() {
        let insert = |before: &str, after: &str, answer: &str| cleaned(answer, &passage(before, "", after));
        assert_eq!(insert("a();\n", "\nb();\n", "c();\n"), "c();");
        assert_eq!(insert("a();\n", "", "c();\nd();\n"), "c();\nd();");
        assert_eq!(insert("a();\n", "b();\n", "// b\n"), "// b\n");
        assert_eq!(insert("a();\n", "b();\n", "c();\nd();"), "c();\nd();\n");
        assert_eq!(insert("a();\n", "b();\n", "await "), "await ");
        assert_eq!(insert("{\n    ", "b();\n}\n", "// b\n"), "// b\n    ");
        assert_eq!(
            insert("{\n    ", "\n}\n", "if a {\n    b\n}"),
            "if a {\n        b\n    }"
        );
        assert_eq!(insert("a();", "\n", "\n// next\n"), "\n// next");
        assert_eq!(insert("f(", ")", "a, b"), "a, b");
    }
}
