//! The markdown agents write, read as far as the thread screen draws it: paragraphs and headings with bold, italic and
//! inline code, list items and code blocks; and the items of an agent's to-do list.

/// How a run of text is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Style {
    Plain,
    Bold,
    Italic,
    Code,
}

/// A run of text in one style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Span {
    pub(crate) text: String,
    pub(crate) style: Style,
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
}

/// Where an item of a to-do list stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    Open,
    Doing,
    Done,
}

/// The blocks of `text`.
pub(crate) fn blocks(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut code: Option<Vec<&str>> = None;
    for line in text.lines() {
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
        let (marker, style) = if rest.starts_with("**") {
            ("**", Style::Bold)
        } else if c == '`' {
            ("`", Style::Code)
        } else if c == '*' {
            ("*", Style::Italic)
        } else {
            plain.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        };
        let inner = &rest[marker.len()..];
        match inner.find(marker) {
            Some(end) if end > 0 && !inner.starts_with(' ') => {
                if !plain.is_empty() {
                    out.push(Span {
                        text: std::mem::take(&mut plain),
                        style: Style::Plain,
                    });
                }
                out.push(Span {
                    text: inner[..end].to_owned(),
                    style,
                });
                rest = &inner[end + marker.len()..];
            }
            _ => {
                plain.push_str(marker);
                rest = inner;
            }
        }
    }
    if !plain.is_empty() {
        out.push(Span {
            text: plain,
            style: Style::Plain,
        });
    }
    out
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
        Span {
            text: text.into(),
            style: Style::Plain,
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
                Span {
                    text: "email".into(),
                    style: Style::Bold
                },
                plain(" is checked,\nthe "),
                Span {
                    text: "password".into(),
                    style: Style::Code
                },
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
    fn todos_know_where_they_stand() {
        let items = checklist("- [x] Read\n- [~] Edit\n- [ ] Test\n\nShip");
        let marks: Vec<Mark> = items.iter().map(|(m, _)| *m).collect();
        assert_eq!(marks, [Mark::Done, Mark::Doing, Mark::Open, Mark::Open]);
        assert_eq!(items[1].1, "Edit");
        assert_eq!(items[3].1, "Ship");
    }
}
