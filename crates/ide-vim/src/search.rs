//! Vim's own search and Ex prompt (E106, F11): the editor's find bar gives no matches or patterns, so `/`, `?`, `n`,
//! `N`, `*`, `#`, `:s` and `:%s` search here, with Rust's regular expressions. Where they differ from Vim's patterns,
//! such as `\v` or `\<`, is in the help (R24).

use modalkit::key::TerminalKey;
use regex::{Captures, Regex, RegexBuilder};

use crate::Note;

/// The prompt being typed and the last search, for `n` and `N`.
#[derive(Debug, Default)]
pub(crate) struct Search {
    /// The prompt's first character and what follows it, while it is open.
    open: Option<(char, String)>,
    /// The last pattern and whether it searched forward.
    last: Option<(String, bool)>,
}

/// A match, from its first character to the one after its last, each a line and a column in characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) start: (usize, usize),
    pub(crate) end: (usize, usize),
}

/// What a key in the prompt did.
pub(crate) enum Step {
    /// The prompt goes on, or was left.
    Typing,
    Jump(Found),
    Command(String),
    /// Nothing was found, or the pattern is not valid.
    Failed(Note),
}

impl Search {
    pub(crate) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// What the prompt shows, such as `/foo`, while it is open.
    pub(crate) fn shown(&self) -> Option<String> {
        self.open.as_ref().map(|(kind, typed)| format!("{kind}{typed}"))
    }

    /// Opens the prompt of `kind`, `/`, `?` or `:`.
    pub(crate) fn open(&mut self, kind: char) {
        self.open = Some((kind, String::new()));
    }

    /// Takes `key` while the prompt is open, in the text `text` gives with the cursor at `cursor`; only a search asks
    /// for the text, which in a large file costs a copy of it.
    pub(crate) fn key(&mut self, key: &TerminalKey, text: impl FnOnce() -> String, cursor: (usize, usize)) -> Step {
        let name = key.to_string();
        let Some((kind, typed)) = self.open.as_mut() else {
            return Step::Typing;
        };
        match name.as_str() {
            "<Esc>" | "<C-C>" | "<C-[>" => {
                self.open = None;
                Step::Typing
            }
            "<BS>" => {
                if typed.pop().is_none() {
                    self.open = None;
                }
                Step::Typing
            }
            "<Enter>" | "<CR>" => {
                let (kind, typed) = (*kind, std::mem::take(typed));
                self.open = None;
                if kind == ':' {
                    return Step::Command(typed);
                }
                let forward = kind == '/';
                let pattern = if typed.is_empty() {
                    match &self.last {
                        Some((pattern, _)) => pattern.clone(),
                        None => return Step::Failed(Note::NoPreviousPattern),
                    }
                } else {
                    typed
                };
                self.last = Some((pattern.clone(), forward));
                match find(&pattern, &text(), cursor, forward, 1) {
                    Ok(found) => Step::Jump(found),
                    Err(note) => Step::Failed(note),
                }
            }
            one if one.chars().count() == 1 => {
                typed.push_str(one);
                Step::Typing
            }
            "<Space>" => {
                typed.push(' ');
                Step::Typing
            }
            "<lt>" => {
                typed.push('<');
                Step::Typing
            }
            _ => Step::Typing,
        }
    }

    /// `n`, or `N` with `flip`, `count` times in `text` with the cursor at `cursor`.
    pub(crate) fn again(&self, flip: bool, count: usize, text: &str, cursor: (usize, usize)) -> Result<Found, Note> {
        let (pattern, forward) = self.last.clone().ok_or(Note::NoPreviousPattern)?;
        find(&pattern, text, cursor, forward != flip, count)
    }

    /// `*` or `#`, and `g*` or `g#` without `whole`: the word under the cursor `count` times forward or back, which
    /// `n` and `N` then repeat.
    pub(crate) fn word(
        &mut self,
        forward: bool,
        whole: bool,
        count: usize,
        text: &str,
        cursor: (usize, usize),
    ) -> Result<Found, Note> {
        let word = word_at(text, cursor).ok_or(Note::NoWordUnderCursor)?;
        let pattern = if whole {
            format!(r"\b{}\b", regex::escape(&word))
        } else {
            regex::escape(&word)
        };
        self.last = Some((pattern.clone(), forward));
        find(&pattern, text, cursor, forward, count)
    }

    /// `:s/old/new/[g]` on the cursor's line `line` or `:%s/…` on every line of `text`: the text after it, or why not;
    /// `None` for any other command. An empty `old` is the last pattern searched for or replaced.
    pub(crate) fn substitute(&mut self, command: &str, text: &str, line: usize) -> Option<Result<String, Note>> {
        let (whole, rest) = match command.strip_prefix('%') {
            Some(rest) => (true, rest),
            None => (false, command),
        };
        let rest = rest.strip_prefix('s')?;
        let separator = rest.chars().next().filter(|c| !c.is_alphanumeric())?;
        let given = &rest[separator.len_utf8()..];
        let (old, rest) = part(given, separator, &regex::escape(&separator.to_string()));
        let (new, flags) = part(rest, separator, &separator.to_string());
        if flags.chars().any(|flag| flag != 'g') {
            return Some(Err(Note::UnsupportedCommand(command.to_string())));
        }
        let global = !flags.is_empty();
        let old = if old.is_empty() {
            match &self.last {
                Some((pattern, _)) => pattern.clone(),
                None => return Some(Err(Note::NoPreviousPattern)),
            }
        } else {
            old
        };
        let regex = match Regex::new(&old) {
            Ok(regex) => regex,
            Err(error) => return Some(Err(invalid(&old, &error))),
        };
        let forward = self.last.as_ref().is_none_or(|(_, forward)| *forward);
        self.last = Some((old.clone(), forward));
        let with = Replacement::read(&new);
        // Only a pattern that names the line break reaches it, as in Vim, where `\s` and `[^x]` do not.
        let with_break = old.contains("\\n");
        let mut matched = false;
        let lines: Vec<String> = text
            .split_inclusive('\n')
            .enumerate()
            .map(|(n, line_with_break)| {
                let (content, line_break) = match line_with_break.strip_suffix('\n') {
                    Some(content) if !with_break => (content, "\n"),
                    _ => (line_with_break, ""),
                };
                if !(whole || n == line) || !regex.is_match(content) {
                    return line_with_break.to_string();
                }
                matched = true;
                let limit = usize::from(!global);
                let replaced = regex.replacen(content, limit, |found: &Captures<'_>| with.fill(found));
                format!("{replaced}{line_break}")
            })
            .collect();
        if !matched {
            return Some(Err(Note::PatternNotFound(old)));
        }
        Some(Ok(lines.concat()))
    }
}

/// The `count`th next match of `pattern` in `text` after `cursor`, or before it backwards, wrapping around the end.
fn find(pattern: &str, text: &str, cursor: (usize, usize), forward: bool, count: usize) -> Result<Found, Note> {
    let regex = RegexBuilder::new(pattern)
        .multi_line(true)
        .build()
        .map_err(|error| invalid(pattern, &error))?;
    let mut found = None;
    let mut at = byte_of(text, cursor);
    for _ in 0..count.max(1) {
        let next = if forward {
            after(&regex, text, at)
        } else {
            before(&regex, text, at)
        };
        let next = next.ok_or_else(|| Note::PatternNotFound(pattern.to_string()))?;
        at = next.0;
        found = Some(next);
    }
    let (start, end) = found.ok_or_else(|| Note::PatternNotFound(pattern.to_string()))?;
    Ok(Found {
        start: place_of(text, start),
        end: place_of(text, end),
    })
}

/// Whether a match at `start` lies behind the text's last line break, which begins no further line though `^` matches
/// after it.
fn beyond(text: &str, start: usize) -> bool {
    start == text.len() && text.ends_with('\n')
}

/// The first match that begins behind byte `at`, else the first of all.
fn after(regex: &Regex, text: &str, at: usize) -> Option<(usize, usize)> {
    let behind = at + text[at..].chars().next().map_or(1, char::len_utf8);
    let next = (behind <= text.len()).then(|| regex.find_at(text, behind)).flatten();
    let next = next.filter(|m| !beyond(text, m.start()));
    let next = next.or_else(|| regex.find(text).filter(|m| !beyond(text, m.start())));
    next.map(|m| (m.start(), m.end()))
}

/// The last match that begins before byte `at`, else the last of all.
fn before(regex: &Regex, text: &str, at: usize) -> Option<(usize, usize)> {
    let mut matches = regex.find_iter(text).filter(|m| !beyond(text, m.start())).peekable();
    let mut last = None;
    while let Some(m) = matches.next_if(|m| m.start() < at) {
        last = Some(m);
    }
    last.or_else(|| matches.last()).map(|m| (m.start(), m.end()))
}

/// The part of a command up to its next `separator`, and what follows that; `\` before a separator makes it a
/// character of the part, which `escaped` stands for.
fn part<'a>(text: &'a str, separator: char, escaped: &str) -> (String, &'a str) {
    let mut taken = String::new();
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        if c == separator {
            return (taken, &text[at + c.len_utf8()..]);
        }
        if c != '\\' {
            taken.push(c);
            continue;
        }
        match chars.next() {
            Some((_, next)) if next == separator => taken.push_str(escaped),
            Some((_, next)) => taken.extend([c, next]),
            None => taken.push(c),
        }
    }
    (taken, "")
}

/// What `:s` puts in place of a match, as Vim writes it: `&` and `\0` are the match, `\1` to `\9` its groups, `\n` and
/// `\r` a line break, `\t` a tab, and any other character after `\` is that character.
struct Replacement(Vec<Piece>);

enum Piece {
    Text(String),
    Group(usize),
}

impl Replacement {
    fn read(written: &str) -> Replacement {
        let mut pieces = Vec::new();
        let mut text = String::new();
        let mut chars = written.chars();
        while let Some(c) = chars.next() {
            let group = match c {
                '&' => 0,
                '\\' => match chars.next() {
                    Some(digit @ '0'..='9') => digit as usize - '0' as usize,
                    other => {
                        text.push(match other {
                            Some('n' | 'r') => '\n',
                            Some('t') => '\t',
                            Some(literal) => literal,
                            None => '\\',
                        });
                        continue;
                    }
                },
                literal => {
                    text.push(literal);
                    continue;
                }
            };
            if !text.is_empty() {
                pieces.push(Piece::Text(std::mem::take(&mut text)));
            }
            pieces.push(Piece::Group(group));
        }
        pieces.push(Piece::Text(text));
        Replacement(pieces)
    }

    fn fill(&self, found: &Captures<'_>) -> String {
        let pieces = self.0.iter().map(|piece| match piece {
            Piece::Text(text) => text.as_str(),
            Piece::Group(group) => found.get(*group).map_or("", |group| group.as_str()),
        });
        pieces.collect()
    }
}

fn invalid(pattern: &str, error: &regex::Error) -> Note {
    Note::InvalidPattern {
        pattern: pattern.to_string(),
        detail: error.to_string(),
    }
}

fn byte_of(text: &str, (line, column): (usize, usize)) -> usize {
    let start: usize = text.split_inclusive('\n').take(line).map(str::len).sum();
    let rest = &text[start.min(text.len())..];
    start + rest.chars().take(column).map(char::len_utf8).sum::<usize>()
}

fn place_of(text: &str, byte: usize) -> (usize, usize) {
    let before = &text[..byte];
    let line = before.matches('\n').count();
    let column = before.rsplit('\n').next().map_or(0, |l| l.chars().count());
    (line, column)
}

fn word_at(text: &str, cursor: (usize, usize)) -> Option<String> {
    let line = text.lines().nth(cursor.0)?;
    let chars: Vec<char> = line.chars().collect();
    let is_word = |c: &char| c.is_alphanumeric() || *c == '_';
    let at = cursor.1.min(chars.len().saturating_sub(1));
    if !chars.get(at).is_some_and(is_word) {
        return None;
    }
    let start = chars[..at].iter().rev().take_while(|c| is_word(c)).count();
    let end = chars[at..].iter().take_while(|c| is_word(c)).count();
    Some(chars[at - start..at + end].iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_search_keeps_why_and_says_it_as_vim_does() {
        let invalid = Search::default().substitute("s/(/x/", "a\n", 0);
        let Some(Err(Note::InvalidPattern { pattern, detail })) = &invalid else {
            panic!("{invalid:?}")
        };
        assert_eq!(pattern, "(");
        assert!(!detail.is_empty());
        assert_eq!(
            find("zz", "a\n", (0, 0), true, 1),
            Err(Note::PatternNotFound("zz".into()))
        );
        assert!(matches!(
            find("(", "a\n", (0, 0), true, 1),
            Err(Note::InvalidPattern { .. })
        ));
        assert_eq!(
            Search::default().substitute("s/a/b/", "a\n", 0).map(Result::ok),
            Some(Some("b\n".into()))
        );
        assert_eq!(
            Search::default().substitute("s/q/z/", "a\n", 0),
            Some(Err(Note::PatternNotFound("q".into())))
        );
    }

    #[test]
    fn a_match_spans_from_its_first_character_to_after_its_last_and_counts_repeat() {
        let text = "alpha\nbeta\ngamma beta\n";
        let first = Found {
            start: (1, 0),
            end: (1, 4),
        };
        assert_eq!(find("beta", text, (0, 0), true, 1), Ok(first));
        assert_eq!(find("beta", text, (0, 0), true, 2).map(|f| f.start), Ok((2, 6)));
        assert_eq!(
            find("beta", text, (0, 0), true, 3),
            Ok(first),
            "the search wraps around"
        );
    }

    #[test]
    fn a_replacement_reads_as_vim_writes_it() {
        let replaced = |command: &str, text: &str| {
            Search::default()
                .substitute(command, text, 0)
                .and_then(Result::ok)
                .unwrap()
        };
        assert_eq!(replaced("s/foo/&bar/", "a foo b\n"), "a foobar b\n");
        assert_eq!(replaced(r"s/foo/\&/", "foo\n"), "&\n");
        assert_eq!(replaced("s/foo/$name $0/", "foo\n"), "$name $0\n");
        assert_eq!(replaced(r"s/(\w+) (\w+)/\2 \1\9/", "one two\n"), "two one\n");
        assert_eq!(replaced(r"s/,/\n/g", "a,b,c\n"), "a\nb\nc\n");
        assert_eq!(replaced(r"s/a\/b/c\/d/", "a/b\n"), "c/d\n");
        assert_eq!(replaced("s#a/b#c#", "a/b a/b\n"), "c a/b\n");
        assert_eq!(replaced(r"%s/o/0/g", "foo\nboo\n"), "f00\nb00\n");
    }

    #[test]
    fn a_search_backwards_takes_the_nearest_match_before_the_cursor_and_wraps() {
        let text = "beta\nbeta\nbeta\n";
        let start = |cursor, count| find("beta", text, cursor, false, count).map(|found| found.start);
        assert_eq!(start((1, 0), 1), Ok((0, 0)));
        assert_eq!(start((0, 0), 1), Ok((2, 0)));
        assert_eq!(start((2, 0), 3), Ok((2, 0)));
        assert_eq!(find("$", "ä", (0, 0), true, 1).map(|found| found.start), Ok((0, 1)));
    }
}
