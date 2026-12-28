//! The markdown agents write, read as far as the thread screen draws it: paragraphs and headings with bold, italic,
//! inline code and links, list items, tables and code blocks; and the items of an agent's to-do list.

/// How a run of text is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Style {
    Plain,
    Bold,
    Italic,
    Code,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Span {
    pub(crate) text: String,
    pub(crate) style: Style,
    /// The web or mail address it opens.
    pub(crate) link: Option<String>,
}

impl Span {
    pub(crate) fn plain(text: impl Into<String>) -> Span {
        Span {
            text: text.into(),
            style: Style::Plain,
            link: None,
        }
    }
}

/// To which side the texts of a table's column go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Start,
    Centre,
    End,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Table {
    /// One for each column.
    pub(crate) sides: Vec<Side>,
    /// The rows with their cells, as many in each as there are columns; the first is the header.
    pub(crate) rows: Vec<Vec<Vec<Span>>>,
}

/// A block of an agent's message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Block {
    Paragraph(Vec<Span>),
    Heading(Vec<Span>),
    /// A list item: its bullet or number, how deep it is nested and its text.
    Item {
        marker: String,
        depth: usize,
        spans: Vec<Span>,
    },
    Code(String),
    Table(Table),
}

/// Where an item of a to-do list stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    Open,
    Doing,
    Done,
}

pub(crate) fn blocks(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut code: Option<Vec<&str>> = None;
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim_start();
        if let Some(lines) = &mut code {
            if trimmed.starts_with("```") {
                out.push(Block::Code(lines.join("\n")));
                code = None;
            } else {
                lines.push(line);
            }
            continue;
        }
        if let Some(sides) = lines.peek().and_then(|below| sides(trimmed, below)) {
            flush(&mut paragraph, &mut out);
            lines.next();
            let mut rows = vec![row(trimmed, sides.len())];
            while let Some(line) = lines.next_if(|line| line.contains('|') && !line.trim_start().starts_with("```")) {
                rows.push(row(line, sides.len()));
            }
            out.push(Block::Table(Table { sides, rows }));
            continue;
        }
        if trimmed.starts_with("```") || trimmed.is_empty() || heading(trimmed).is_some() || item(trimmed).is_some() {
            flush(&mut paragraph, &mut out);
        }
        if trimmed.starts_with("```") {
            code = Some(Vec::new());
        } else if let Some(rest) = heading(trimmed) {
            out.push(Block::Heading(spans(rest)));
        } else if let Some((marker, rest)) = item(trimmed) {
            let depth = (line.len() - trimmed.len()) / 2;
            out.push(Block::Item {
                marker,
                depth,
                spans: spans(rest),
            });
        } else if !trimmed.is_empty() {
            paragraph.push(line.trim());
        }
    }
    if let Some(lines) = code {
        out.push(Block::Code(lines.join("\n")));
    }
    flush(&mut paragraph, &mut out);
    out
}

fn flush(paragraph: &mut Vec<&str>, out: &mut Vec<Block>) {
    if !paragraph.is_empty() {
        out.push(Block::Paragraph(spans(&paragraph.join("\n"))));
        paragraph.clear();
    }
}

/// The columns' sides if `line` is the header of a table, which the line `below` it, such as `|---|:-:|`, makes one.
fn sides(line: &str, below: &str) -> Option<Vec<Side>> {
    if !line.contains('|') || !below.contains('|') {
        return None;
    }
    let sides: Vec<Side> = (cells(below).iter())
        .map(|cell| {
            let (start, end) = (cell.starts_with(':'), cell.ends_with(':'));
            let dashes = cell.trim_matches(':');
            let rule = !dashes.is_empty() && dashes.chars().all(|c| c == '-');
            rule.then_some(match (start, end) {
                (true, true) => Side::Centre,
                (false, true) => Side::End,
                _ => Side::Start,
            })
        })
        .collect::<Option<_>>()?;
    (sides.len() == cells(line).len()).then_some(sides)
}

/// The texts between the bars of a table's `line`; `\|` is a bar in a text.
fn cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let mut cells = vec![String::new()];
    let mut chars = line.strip_prefix('|').unwrap_or(line).chars().peekable();
    while let Some(c) = chars.next() {
        let bar = c == '\\' && chars.next_if_eq(&'|').is_some();
        match cells.last_mut() {
            Some(cell) if bar => cell.push('|'),
            Some(cell) if c != '|' => cell.push(c),
            _ if chars.peek().is_some() => cells.push(String::new()),
            _ => {}
        }
    }
    cells.iter().map(|cell| cell.trim().to_owned()).collect()
}

fn row(line: &str, columns: usize) -> Vec<Vec<Span>> {
    let mut row: Vec<Vec<Span>> = (cells(line).iter())
        .map(|cell| spans(&cell.replace("<br>", "\n").replace("<br/>", "\n")))
        .collect();
    row.resize(columns, Vec::new());
    row
}

fn heading(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches('#');
    (rest.len() < line.len() && line.len() - rest.len() <= 6 && rest.starts_with(' ')).then(|| rest.trim())
}

fn item(line: &str) -> Option<(String, &str)> {
    for bullet in ["- ", "* ", "+ ", "• "] {
        if let Some(rest) = line.strip_prefix(bullet) {
            return Some(("•".to_owned(), rest));
        }
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    let rest = &line[digits..];
    (digits > 0 && digits < 4 && (rest.starts_with(". ") || rest.starts_with(") ")))
        .then(|| (format!("{}.", &line[..digits]), &rest[2..]))
}

/// The runs of a line of markdown; a marker without its closing partner stays text.
pub(crate) fn spans(text: &str) -> Vec<Span> {
    let mut out = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let at_word = !plain.ends_with(char::is_alphanumeric);
        let found = link(rest)
            .or_else(|| marked(rest))
            .or_else(|| address(rest).filter(|_| at_word));
        if let Some((found, after)) = found {
            if !plain.is_empty() {
                out.push(Span::plain(std::mem::take(&mut plain)));
            }
            out.extend(found);
            rest = after;
            continue;
        }
        let taken = if rest.starts_with("**") { 2 } else { c.len_utf8() };
        plain.push_str(&rest[..taken]);
        rest = &rest[taken..];
    }
    if !plain.is_empty() {
        out.push(Span::plain(plain));
    }
    out
}

/// The runs a marker at the start of `text` sets, and what follows its closing partner.
fn marked(text: &str) -> Option<(Vec<Span>, &str)> {
    let (marker, style) = [("**", Style::Bold), ("`", Style::Code), ("*", Style::Italic)]
        .into_iter()
        .find(|(marker, _)| text.starts_with(marker))?;
    let inner = &text[marker.len()..];
    let end = inner.find(marker).filter(|end| *end > 0 && !inner.starts_with(' '))?;
    let (inner, after) = (&inner[..end], &inner[end + marker.len()..]);
    let found = if style == Style::Code {
        vec![Span {
            style,
            ..Span::plain(inner)
        }]
    } else {
        set_in(style, spans(inner))
    };
    Some((found, after))
}

/// `spans` in `style` where they have none of their own.
fn set_in(style: Style, mut spans: Vec<Span>) -> Vec<Span> {
    for span in &mut spans {
        if span.style == Style::Plain {
            span.style = style;
        }
    }
    spans
}

/// The runs of a link or picture such as `[text](address)` at the start of `text`, and what follows it. One to a file
/// is its text alone, as the iPhone has no such file.
fn link(text: &str) -> Option<(Vec<Span>, &str)> {
    let inner = text.strip_prefix("![").or_else(|| text.strip_prefix('['))?;
    let (says, rest) = inner.split_once("](").filter(|(says, _)| !says.is_empty())?;
    if says.contains('\n') || says.contains("[") {
        return None;
    }
    let mut open = 0_usize;
    let end = rest.char_indices().find_map(|(at, c)| match c {
        '(' => {
            open += 1;
            None
        }
        ')' if open == 0 => Some(at),
        ')' => {
            open -= 1;
            None
        }
        _ => None,
    })?;
    let target = rest[..end].split_whitespace().next()?;
    let target = target.trim_start_matches('<').trim_end_matches('>');
    let mut found = spans(says);
    for span in &mut found {
        span.link = opens(target).then(|| target.to_owned());
    }
    Some((found, &rest[end + 1..]))
}

/// The web address written out at the start of `text`, and what follows it; what ends the sentence is not part of it.
fn address(text: &str) -> Option<(Vec<Span>, &str)> {
    if !text.starts_with("https://") && !text.starts_with("http://") {
        return None;
    }
    let end = text
        .find(|c: char| c.is_whitespace() || "<>\"`*|".contains(c))
        .unwrap_or(text.len());
    let mut found = &text[..end];
    loop {
        let unopened = found.ends_with(')') && found.matches(')').count() > found.matches('(').count();
        match found.strip_suffix(['.', ',', ';', ':', '!', '?', '\'', ']']) {
            Some(shorter) => found = shorter,
            None if unopened => found = &found[..found.len() - 1],
            None => break,
        }
    }
    let host = found.split_once("://").is_some_and(|(_, host)| !host.is_empty());
    host.then(|| {
        let span = Span {
            link: Some(found.to_owned()),
            ..Span::plain(found)
        };
        (vec![span], &text[found.len()..])
    })
}

/// Whether the iPhone opens `target` for a message: pages and mail, no other app's own scheme.
fn opens(target: &str) -> bool {
    let scheme = target.split_once(':').map(|(scheme, _)| scheme.to_ascii_lowercase());
    matches!(scheme.as_deref(), Some("https" | "http" | "mailto"))
}

/// The items of a to-do list written as markdown task items (`- [ ]`, `- [~]`, `- [x]`) or with check symbols.
pub(crate) fn checklist(text: &str) -> Vec<(Mark, String)> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let line = ["- ", "* "].iter().find_map(|b| line.strip_prefix(b)).unwrap_or(line);
            let marks = [
                ("[x]", Mark::Done),
                ("[X]", Mark::Done),
                ("✓", Mark::Done),
                ("✔", Mark::Done),
                ("☑", Mark::Done),
                ("[ ]", Mark::Open),
                ("☐", Mark::Open),
                ("[~]", Mark::Doing),
                ("[-]", Mark::Doing),
                ("[>]", Mark::Doing),
                ("◐", Mark::Doing),
                ("→", Mark::Doing),
            ];
            marks
                .iter()
                .find_map(|(prefix, mark)| line.strip_prefix(prefix).map(|rest| (*mark, rest.trim().to_owned())))
                .unwrap_or((Mark::Open, line.to_owned()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> Span {
        Span::plain(text)
    }

    fn linked(text: &str, style: Style, link: Option<&str>) -> Span {
        Span {
            text: text.into(),
            style,
            link: link.map(str::to_owned),
        }
    }

    #[test]
    fn markdown_reads_into_paragraphs_items_and_code() {
        let text = "## Plan\nThe **email** is checked,\nthe `password` not.\n\n```rust\nfn a() {}\n\n  b();\n```\n- one\n  - two\n3. three";
        let found = blocks(text);
        assert_eq!(found[0], Block::Heading(vec![plain("Plan")]));
        assert_eq!(
            found[1],
            Block::Paragraph(vec![
                plain("The "),
                linked("email", Style::Bold, None),
                plain(" is checked,\nthe "),
                linked("password", Style::Code, None),
                plain(" not."),
            ])
        );
        assert_eq!(found[2], Block::Code("fn a() {}\n\n  b();".into()));
        assert!(matches!(&found[3], Block::Item { marker, depth: 0, .. } if marker == "•"));
        assert!(matches!(&found[4], Block::Item { depth: 1, .. }));
        assert!(matches!(&found[5], Block::Item { marker, .. } if marker == "3."));
        assert_eq!(found.len(), 6);
    }

    #[test]
    fn unclosed_markers_stay_text() {
        assert_eq!(spans("2 * 3 and a `tick"), vec![plain("2 * 3 and a `tick")]);
        assert_eq!(spans("*a*")[0].style, Style::Italic);
        assert_eq!(blocks("```\nopen"), vec![Block::Code("open".into())]);
    }

    #[test]
    fn a_table_has_the_cells_of_its_header_in_every_row() {
        let text = "Compared:\n| Tool | `a\\|b` | Price |\n|:--|:-:|--:|\n| **One** | yes |\n| Two | no<br>never | 3 | extra |\n\nDone";
        let found = blocks(text);
        assert_eq!(found[0], Block::Paragraph(vec![plain("Compared:")]));
        let Block::Table(table) = &found[1] else {
            panic!("{found:?}")
        };
        assert_eq!(table.sides, [Side::Start, Side::Centre, Side::End]);
        assert_eq!(table.rows.len(), 3);
        assert_eq!(table.rows[0][1], [linked("a|b", Style::Code, None)]);
        assert_eq!(table.rows[1][0], [linked("One", Style::Bold, None)]);
        assert_eq!(table.rows[1][2], []);
        assert_eq!(table.rows[2][1], [plain("no\nnever")]);
        assert_eq!(table.rows[2].len(), 3);
        assert_eq!(found[2], Block::Paragraph(vec![plain("Done")]));
    }

    #[test]
    fn bars_without_a_rule_below_them_are_text() {
        for text in ["a | b\nc | d", "| a | b |", "| a | b |\n|---|", "a\n---"] {
            assert!(matches!(blocks(text)[..], [Block::Paragraph(_)]), "{text}");
        }
        assert_eq!(blocks("```\n| a |\n|---|\n```"), [Block::Code("| a |\n|---|".into())]);
        assert!(matches!(blocks("| a |\n|---|")[..], [Block::Table(_)]));
        let empty = blocks("| a | |\n|---|---|\n| | b |");
        assert!(matches!(&empty[..], [Block::Table(table)] if table.rows[1] == [vec![], vec![plain("b")]]));
    }

    #[test]
    fn links_open_pages_and_mail_and_a_file_is_its_name() {
        let page = Some("https://a.dev/x_(y)");
        assert_eq!(
            spans("**[New](https://a.dev/x_(y)) is** out"),
            [
                linked("New", Style::Bold, page),
                linked(" is", Style::Bold, None),
                plain(" out")
            ]
        );
        assert_eq!(spans("[me](mailto:a@b.c)")[0].link.as_deref(), Some("mailto:a@b.c"));
        assert_eq!(spans("[main.rs](src/main.rs)"), [plain("main.rs")]);
        assert_eq!(spans("[pay](tel:123)")[0].link, None);
        assert_eq!(
            spans("(see https://a.dev/b.)"),
            [
                plain("(see "),
                linked("https://a.dev/b", Style::Plain, Some("https://a.dev/b")),
                plain(".)")
            ]
        );
        assert_eq!(spans("`https://a.dev`"), [linked("https://a.dev", Style::Code, None)]);
        for text in ["[ ] open", "a[1](", "[x]", "https://"] {
            assert_eq!(spans(text), [plain(text)]);
        }
    }

    #[test]
    fn todos_know_where_they_stand() {
        let items = checklist("- [x] Read\n- [~] Edit\n- [ ] Test\n\nShip");
        let marks: Vec<Mark> = items.iter().map(|(m, _)| *m).collect();
        assert_eq!(marks, [Mark::Done, Mark::Doing, Mark::Open, Mark::Open]);
        assert_eq!(items[1].1, "Edit");
        assert_eq!(items[3].1, "Ship");
    }
}
