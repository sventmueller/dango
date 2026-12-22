//! Lines of a wide terminal folded for a narrow screen.

use unicode_width::{UnicodeWidthChar as _, UnicodeWidthStr as _};

/// `lines` with those wider than `columns` broken between words, what follows set under the text of its line.
pub(super) fn folded(lines: &[String], columns: usize) -> Vec<String> {
    lines.iter().flat_map(|line| fold(line.trim_end(), columns)).collect()
}

fn fold(line: &str, columns: usize) -> Vec<String> {
    if line.width() <= columns {
        return vec![line.to_owned()];
    }
    if let Some(rule) = rule(line, columns) {
        return vec![rule];
    }
    let indent = hang(line).min(columns / 3);
    let mut out = Vec::new();
    let mut rest = line;
    let mut lead = 0;
    while lead + rest.width() > columns {
        let (now, later) = rest.split_at(cut(rest, columns - lead));
        out.push(format!("{:lead$}{}", "", now.trim_end()));
        rest = later.trim_start();
        lead = indent;
    }
    out.push(format!("{:lead$}{rest}", ""));
    out
}

/// A line drawn across the screen, as long as this one is wide.
fn rule(line: &str, columns: usize) -> Option<String> {
    let first = line.chars().next().filter(|c| !c.is_alphanumeric())?;
    line.chars()
        .all(|c| c == first)
        .then(|| line.chars().take(columns / first.width().unwrap_or(1).max(1)).collect())
}

/// The column the text of `line` begins in, after its blanks and a mark such as a bullet.
fn hang(line: &str) -> usize {
    let text = line.trim_start();
    let blanks = line.width() - text.width();
    let mut chars = text.chars();
    let marked = chars.next().is_some_and(|c| !c.is_alphanumeric()) && chars.next() == Some(' ');
    if !marked {
        return blanks;
    }
    line.width()
        - text
            .trim_start_matches(|c: char| !c.is_alphanumeric() && c != ' ')
            .trim_start()
            .width()
}

/// Where to break `text` so that what comes before takes at most `room` columns: after the last blank between words,
/// or within a word that is wider alone. At least one character comes before.
fn cut(text: &str, room: usize) -> usize {
    let mut taken = 0;
    let mut blank = None;
    let mut worded = false;
    for (at, c) in text.char_indices() {
        if c == ' ' && worded {
            blank = Some(at);
        }
        worded |= c != ' ';
        taken += c.width().unwrap_or(0);
        if taken > room && at > 0 {
            return blank.unwrap_or(at);
        }
    }
    text.len()
}
