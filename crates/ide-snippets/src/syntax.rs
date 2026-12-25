//! Snippet syntax, such as `fmt.Println(${1:a ...any})$0`, as the text to insert and its tab stops: as a language
//! server sends it in a completion item and as snippet files write it, which know variables.

use std::collections::BTreeMap;

/// A stretch of the inserted text, in UTF-16 code units from its start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    /// Where it ends, not included.
    pub end: u32,
}

impl Span {
    pub fn new(start: u32, end: u32) -> Span {
        Span { start, end }
    }
}

/// A place the cursor visits after inserting, in order of `index`; the final cursor position has index 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tabstop {
    /// Its number; tab stops are visited 1, 2, … and 0 last.
    pub index: u32,
    /// Where it is; more than one span when the snippet repeats the number, and the edits mirror each other.
    pub spans: Vec<Span>,
    /// The values offered to choose from, if the snippet gives a choice.
    pub choices: Vec<String>,
}

/// A parsed snippet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet {
    /// What to insert, without snippet syntax.
    pub text: String,
    /// In the order to visit; the last one is the final cursor position.
    pub tabstops: Vec<Tabstop>,
}

/// Snippets longer than this, in bytes, are inserted as plain text.
const MAX_LEN: usize = 64 * 1024;

/// Placeholders nested deeper than this make the whole snippet plain text.
const MAX_DEPTH: usize = 32;

/// More text than this, in bytes, does not come out of a snippet, whose variables may hold a whole file.
const MAX_TEXT: usize = 4 * 1024 * 1024;

/// How far a transformation such as `/(.*)/${1:/upcase}/` may reach, in characters; a longer one is taken literally.
const MAX_TRANSFORM: usize = 1024;

/// Looks a variable up by its name; `None` for one it does not know.
pub(crate) type Variables<'a> = &'a dyn Fn(&str) -> Option<String>;

/// The text and tab stops of `snippet` as a language server sends it, whose variables are unknown and leave their
/// default or nothing; what is not valid snippet syntax is taken literally, and a snippet longer than
/// [`MAX_LEN`] or nested deeper than [`MAX_DEPTH`] is taken literally as a whole.
pub fn parse(snippet: &str) -> Snippet {
    if snippet.len() > MAX_LEN {
        return literal(snippet);
    }
    let parser = Parser::run(snippet, None, vec![], BTreeMap::new());
    if parser.refused {
        return literal(snippet);
    }
    parser.finish()
}

/// The text and tab stops of `snippet` from a snippet file, with the limits of [`parse`]: `variables` gives the values,
/// a variable it does not know stays as it is written, and a repeated tab stop shows the text of its placeholder.
pub(crate) fn expand(snippet: &str, variables: Variables) -> Snippet {
    if snippet.len() > MAX_LEN {
        return literal(snippet);
    }
    let first = Parser::run(snippet, Some(variables), vec![], BTreeMap::new());
    if first.refused {
        return literal(snippet);
    }
    let placeholders = first.placeholders();
    let repeats = first
        .stops
        .iter()
        .any(|(index, span, _)| span.start == span.end && placeholders.contains_key(index));
    if !repeats {
        return first.finish();
    }
    // The values of the first run, as some differ each time they are asked for.
    let second = Parser::run(snippet, Some(variables), first.values, placeholders);
    if second.refused {
        return literal(snippet);
    }
    second.finish()
}

/// `text` as it is, with the cursor after it.
pub fn literal(text: &str) -> Snippet {
    let end = u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX);
    Snippet {
        text: text.to_string(),
        tabstops: vec![Tabstop {
            index: 0,
            spans: vec![Span::new(end, end)],
            choices: vec![],
        }],
    }
}

struct Parser<'a> {
    variables: Option<Variables<'a>>,
    /// The values of the variables in the order they were met; those handed in are used before any is looked up.
    values: Vec<Option<String>>,
    next_value: usize,
    /// The text a tab stop without one of its own shows, by index.
    placeholders: BTreeMap<u32, String>,
    chars: Vec<char>,
    at: usize,
    text: String,
    /// The text's length in UTF-16 code units.
    len: u32,
    /// Every tab stop span in the order found, so that undoing a failed element is a truncation.
    stops: Vec<(u32, Span, Vec<String>)>,
    /// By position after a `$`: whether the element there failed, which it does again from any context.
    failed: Vec<bool>,
    depth: usize,
    /// Nested too deep or too much text: the snippet is taken literally.
    refused: bool,
    /// The earliest choice list known to run unclosed to the end; every later one does too.
    choices_fail_from: usize,
}

impl<'a> Parser<'a> {
    fn run(
        snippet: &str,
        variables: Option<Variables<'a>>,
        values: Vec<Option<String>>,
        placeholders: BTreeMap<u32, String>,
    ) -> Parser<'a> {
        let chars: Vec<char> = snippet.chars().collect();
        let mut parser = Parser {
            variables,
            values,
            next_value: 0,
            placeholders,
            failed: vec![false; chars.len() + 1],
            chars,
            at: 0,
            text: String::new(),
            len: 0,
            stops: vec![],
            depth: 0,
            refused: false,
            choices_fail_from: usize::MAX,
        };
        parser.any(None);
        parser
    }

    fn finish(self) -> Snippet {
        let end = self.len;
        let mut stops: BTreeMap<u32, Tabstop> = BTreeMap::new();
        for (index, span, choices) in self.stops {
            let stop = stops.entry(index).or_insert_with(|| Tabstop {
                index,
                spans: vec![],
                choices: vec![],
            });
            stop.spans.push(span);
            if stop.choices.is_empty() {
                stop.choices = choices;
            }
        }
        let last = stops.remove(&0).unwrap_or(Tabstop {
            index: 0,
            spans: vec![Span::new(end, end)],
            choices: vec![],
        });
        let mut tabstops: Vec<Tabstop> = stops.into_values().collect();
        tabstops.push(last);
        Snippet {
            text: self.text,
            tabstops,
        }
    }

    /// The first text each tab stop has of its own, by index.
    fn placeholders(&self) -> BTreeMap<u32, String> {
        let units: Vec<u16> = self.text.encode_utf16().collect();
        let mut found = BTreeMap::new();
        for (index, span, _) in &self.stops {
            let at = |unit: u32| usize::try_from(unit).unwrap_or(usize::MAX);
            if let Some(text) = units.get(at(span.start)..at(span.end)).filter(|text| !text.is_empty()) {
                found.entry(*index).or_insert_with(|| String::from_utf16_lossy(text));
            }
        }
        found
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn push(&mut self, c: char) {
        self.text.push(c);
        self.len += u32::try_from(c.len_utf16()).unwrap_or(2);
    }

    fn push_text(&mut self, text: &str) {
        if self.text.len() + text.len() > MAX_TEXT {
            self.refused = true;
            return;
        }
        self.text.push_str(text);
        self.len += u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX);
    }

    /// The value of the variable `name`; `None` for an unknown one.
    fn value(&mut self, name: &str) -> Option<String> {
        let variables = self.variables?;
        if self.next_value == self.values.len() {
            self.values.push(variables(name));
        }
        let value = self.values.get(self.next_value).cloned().flatten();
        self.next_value += 1;
        value
    }

    /// Inserts the variable `name`, written as `written`, which stays where a snippet file names an unknown one.
    fn insert_variable(&mut self, name: &str, written: &str) {
        match self.value(name) {
            Some(value) => self.push_text(&value),
            None if self.variables.is_some() => self.push_text(written),
            None => {}
        }
    }

    /// A tab stop without text of its own.
    fn bare_stop(&mut self, index: u32) {
        let start = self.len;
        if let Some(text) = self.placeholders.get(&index).cloned() {
            self.push_text(&text);
        }
        self.stop(index, Span::new(start, self.len), vec![]);
    }

    /// Text and snippet elements up to `close`, which is left unread.
    fn any(&mut self, close: Option<char>) {
        while let Some(c) = self.peek() {
            if Some(c) == close || self.refused {
                return;
            }
            self.at += 1;
            match c {
                '\\' => match self.peek() {
                    Some(next @ ('$' | '}' | '\\')) => {
                        self.at += 1;
                        self.push(next);
                    }
                    _ => self.push('\\'),
                },
                '$' => {
                    let (at, text_len, len, stops) = (self.at, self.text.len(), self.len, self.stops.len());
                    if self.failed[at] || !self.element() {
                        self.failed[at] = true;
                        self.at = at;
                        self.text.truncate(text_len);
                        self.len = len;
                        self.stops.truncate(stops);
                        self.push('$');
                    }
                }
                _ => self.push(c),
            }
        }
    }

    /// The body of a placeholder or default and its closing `}`; false if it is not closed.
    fn body(&mut self) -> bool {
        if self.depth == MAX_DEPTH {
            self.refused = true;
            return false;
        }
        self.depth += 1;
        self.any(Some('}'));
        self.depth -= 1;
        if self.refused || self.peek() != Some('}') {
            return false;
        }
        self.at += 1;
        true
    }

    /// One element after a `$`; false if what follows is not one.
    fn element(&mut self) -> bool {
        if let Some(index) = self.number() {
            self.bare_stop(index);
            return true;
        }
        if let Some(name) = self.name() {
            self.insert_variable(&name, &format!("${name}"));
            return true;
        }
        if self.peek() != Some('{') {
            return false;
        }
        self.at += 1;
        if let Some(index) = self.number() {
            return self.braced_stop(index);
        }
        if let Some(name) = self.name() {
            return self.variable(&name);
        }
        false
    }

    /// The rest of `${n}`, `${n:placeholder}`, `${n|a,b|}` or `${n/regex/format/options}`, which is not transformed.
    fn braced_stop(&mut self, index: u32) -> bool {
        let start = self.len;
        match self.peek() {
            Some('}') => {
                self.at += 1;
                self.bare_stop(index);
                true
            }
            Some('/') if self.variables.is_some() => {
                let transformed = self.transform();
                if transformed {
                    self.bare_stop(index);
                }
                transformed
            }
            Some(':') => {
                self.at += 1;
                if !self.body() {
                    return false;
                }
                self.stop(index, Span::new(start, self.len), vec![]);
                true
            }
            Some('|') => {
                self.at += 1;
                let Some(choices) = self.choices() else {
                    return false;
                };
                for c in choices[0].clone().chars() {
                    self.push(c);
                }
                self.stop(index, Span::new(start, self.len), choices);
                true
            }
            _ => false,
        }
    }

    /// The rest of `${name}`, `${name:default}` or `${name/regex/format/options}`, whose value is not transformed. The
    /// default stands in for an unknown variable and for an empty value.
    fn variable(&mut self, name: &str) -> bool {
        // After the `$`, the `{` and the name.
        let from = self.at - name.len() - 2;
        match self.peek() {
            Some('}') => {
                self.at += 1;
                self.insert_variable(name, &format!("${{{name}}}"));
                true
            }
            Some(':') => {
                self.at += 1;
                let value = self.value(name).filter(|value| !value.is_empty());
                let (text_len, len, stops) = (self.text.len(), self.len, self.stops.len());
                if !self.body() {
                    return false;
                }
                if let Some(value) = value {
                    self.text.truncate(text_len);
                    self.len = len;
                    self.stops.truncate(stops);
                    self.push_text(&value);
                }
                true
            }
            Some('/') => {
                if !self.transform() {
                    return false;
                }
                let written: String = self.chars[from..self.at].iter().collect();
                self.insert_variable(name, &written);
                true
            }
            _ => false,
        }
    }

    /// Reads past `/regex/format/options}`, where the format may hold elements such as `${1:/upcase}`; false, with the
    /// place unchanged, if that is not what follows.
    fn transform(&mut self) -> bool {
        let from = self.at;
        let end = self.chars.len().min(from + MAX_TRANSFORM);
        let (mut slashes, mut braces) = (0, 0);
        let mut at = from;
        while at < end {
            match self.chars[at] {
                '\\' => at += 1,
                '/' if braces == 0 => slashes += 1,
                '{' if slashes == 2 && self.chars[at - 1] == '$' => braces += 1,
                '}' if braces > 0 => braces -= 1,
                '}' if slashes == 3 => {
                    self.at = at + 1;
                    return true;
                }
                _ => {}
            }
            at += 1;
        }
        false
    }

    /// The choices of `${n|a,b|}` up to and including `|}`.
    fn choices(&mut self) -> Option<Vec<String>> {
        let from = self.at;
        if from >= self.choices_fail_from {
            return None;
        }
        let mut choices = vec![String::new()];
        while let Some(c) = self.peek() {
            self.at += 1;
            match c {
                '\\' => match self.peek() {
                    Some(next @ ('$' | '}' | '\\' | ',' | '|')) => {
                        self.at += 1;
                        choices.last_mut()?.push(next);
                    }
                    _ => choices.last_mut()?.push('\\'),
                },
                ',' => choices.push(String::new()),
                '|' if self.peek() == Some('}') => {
                    self.at += 1;
                    return Some(choices);
                }
                _ => choices.last_mut()?.push(c),
            }
        }
        self.choices_fail_from = from;
        None
    }

    fn number(&mut self) -> Option<u32> {
        let start = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
        }
        let digits: String = self.chars[start..self.at].iter().collect();
        let number = digits.parse().ok();
        if number.is_none() {
            self.at = start;
        }
        number
    }

    fn name(&mut self) -> Option<String> {
        if !self.peek().is_some_and(|c| c == '_' || c.is_ascii_alphabetic()) {
            return None;
        }
        let start = self.at;
        while self.peek().is_some_and(|c| c == '_' || c.is_ascii_alphanumeric()) {
            self.at += 1;
        }
        Some(self.chars[start..self.at].iter().collect())
    }

    fn stop(&mut self, index: u32, span: Span, choices: Vec<String>) {
        self.stops.push((index, span, choices));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(snippet: &Snippet) -> Vec<(u32, Vec<Span>)> {
        snippet.tabstops.iter().map(|t| (t.index, t.spans.clone())).collect()
    }

    #[test]
    fn tabstops_and_placeholders_give_text_and_spans_in_visiting_order() {
        let s = parse("fmt.Println(${2:b}, ${1:a})$0");
        assert_eq!(s.text, "fmt.Println(b, a)");
        assert_eq!(
            spans(&s),
            [
                (1, vec![Span::new(15, 16)]),
                (2, vec![Span::new(12, 13)]),
                (0, vec![Span::new(17, 17)])
            ]
        );
    }

    #[test]
    fn without_a_final_stop_the_cursor_ends_after_the_text() {
        let s = parse("for ${1:i} := range $2 {}");
        assert_eq!(s.text, "for i := range  {}");
        assert_eq!(s.tabstops.last().unwrap().spans, [Span::new(18, 18)]);
    }

    #[test]
    fn nested_placeholders_choices_and_repeats_are_kept() {
        let s = parse("${1:outer ${2:inner}} ${3|one,two\\,x|} $1");
        assert_eq!(s.text, "outer inner one ");
        assert_eq!(s.tabstops[0].spans, [Span::new(0, 11), Span::new(16, 16)]);
        assert_eq!(s.tabstops[1].spans, [Span::new(6, 11)]);
        assert_eq!(s.tabstops[2].choices, ["one", "two,x"]);
    }

    #[test]
    fn spans_count_utf16_units() {
        let s = parse("😀${1:ä}");
        assert_eq!(s.tabstops[0].spans, [Span::new(2, 3)]);
    }

    #[test]
    fn escapes_variables_and_broken_syntax_are_taken_as_text() {
        assert_eq!(parse(r"\$1 \} \\ \x").text, r"$1 } \ \x");
        assert_eq!(
            parse("${TM_FILENAME:main.go} $TM_SELECTED_TEXT ${X/a/b/g}").text,
            "main.go  "
        );
        let broken = parse("price: $ and ${1:open");
        assert_eq!(broken.text, "price: $ and ${1:open");
        assert_eq!(broken.tabstops.len(), 1);
    }

    fn assert_literal(snippet: &str) {
        let parsed = parse(snippet);
        assert_eq!(parsed.text, snippet);
        assert_eq!(parsed.tabstops, literal(snippet).tabstops);
    }

    #[test]
    fn unclosed_elements_are_not_retried_from_every_dollar() {
        let started = std::time::Instant::now();
        assert_literal(&"${1:".repeat(10_000));
        assert_literal(&"${1|a,".repeat(10_000));
        assert_literal(&"${X/a/".repeat(10_000));
        let open = "${1:".repeat(MAX_DEPTH - 1);
        let s = parse(&format!("{open}{}", "a${2:b}".repeat(5_000)));
        assert_eq!(s.text, format!("{open}{}", "ab".repeat(5_000)));
        assert_eq!(s.tabstops[0].spans.len(), 5_000);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn nesting_up_to_the_limit_parses_and_deeper_is_taken_literally() {
        let nested = |depth: usize| format!("{}x{}", "${1:".repeat(depth), "}".repeat(depth));
        let s = parse(&nested(MAX_DEPTH));
        assert_eq!(s.text, "x");
        assert_eq!(s.tabstops[0].spans.len(), MAX_DEPTH);
        assert_literal(&nested(MAX_DEPTH + 1));
        assert_literal(&format!("${{X:{}}}", nested(MAX_DEPTH)));
        assert_literal(&nested(10_000));
        assert_literal(&nested(100_000));
    }

    #[test]
    fn snippets_over_the_length_limit_are_taken_literally() {
        assert_literal(&format!("${{1:a}}{}", "b".repeat(MAX_LEN)));
        assert_eq!(
            parse(&format!("${{1:a}}{}", "b".repeat(MAX_LEN - 6))).text.len(),
            MAX_LEN - 5
        );
    }

    fn known(name: &str) -> Option<String> {
        match name {
            "NAME" => Some("main".to_string()),
            "EMPTY" => Some(String::new()),
            _ => None,
        }
    }

    #[test]
    fn a_files_variables_give_their_value_their_default_or_stay_as_written() {
        assert_eq!(
            expand("$NAME ${NAME} ${NAME:x} ${EMPTY:y}|$EMPTY|", &known).text,
            "main main main y||"
        );
        assert_eq!(
            expand("$this->${foo} ${foo:bar} ${foo/a/b/}", &known).text,
            "$this->${foo} bar ${foo/a/b/}"
        );
        let nested = expand("${1:$NAME.${2:${EMPTY:rs}}}$0", &known);
        assert_eq!(nested.text, "main.rs");
        assert_eq!(
            spans(&nested),
            [
                (1, vec![Span::new(0, 7)]),
                (2, vec![Span::new(5, 7)]),
                (0, vec![Span::new(7, 7)])
            ]
        );
    }

    #[test]
    fn a_default_the_value_replaces_leaves_no_tab_stops() {
        let s = expand("${NAME:${1:x}}", &known);
        assert_eq!((s.text.as_str(), s.tabstops.len()), ("main", 1));
    }

    #[test]
    fn a_repeated_tab_stop_shows_its_placeholder_also_before_it() {
        let s = expand("$1: ${1:i} < ${2:n}; ${1}++ ${3|a,b|}$3", &known);
        assert_eq!(s.text, "i: i < n; i++ aa");
        assert_eq!(
            s.tabstops[0].spans,
            [Span::new(0, 1), Span::new(3, 4), Span::new(10, 11)]
        );
    }

    #[test]
    fn a_value_that_differs_each_time_is_the_same_where_it_is_repeated() {
        let count = std::cell::Cell::new(0);
        let counting = |_: &str| {
            count.set(count.get() + 1);
            Some(count.get().to_string())
        };
        assert_eq!(expand("${1:$ID} $1 $ID", &counting).text, "1 1 2");
    }

    #[test]
    fn transformations_are_read_past_with_the_elements_in_their_format() {
        assert_eq!(
            expand(r"${NAME/(.*)\/x{2}/${1:/upcase}-$2/gi}! ${1:a}${1/a/${0:+b}/}", &known).text,
            "main! aa"
        );
        assert_eq!(expand("${NAME/a}", &known).text, "${NAME/a}");
        let long = format!("${{NAME/{}/b/}}", "a".repeat(MAX_TRANSFORM));
        assert_eq!(expand(&long, &known).text, long);
    }

    #[test]
    fn a_snippet_whose_values_grow_past_the_limit_is_taken_literally() {
        let big = |_: &str| Some("x".repeat(MAX_TEXT / 2 + 1));
        assert_eq!(expand("$A $A", &big).text, "$A $A");
        assert_eq!(expand("$A", &big).text.len(), MAX_TEXT / 2 + 1);
    }
}
