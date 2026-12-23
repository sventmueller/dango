//! The syntax tree of a command line, as far as approvals look into it.

use std::sync::{Arc, OnceLock};

/// Pipelines that run one after the other, whatever joins them: `;`, `&`, `&&`, `||` or a line break.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct List(pub Vec<Pipeline>);

/// Commands joined by `|`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pipeline(pub Vec<Command>);

/// One command with the redirections behind it; those of a simple command stand anywhere in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub kind: CommandKind,
    pub redirects: Vec<Redirect>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandKind {
    /// Assignments, a program and its arguments; either may be missing.
    Simple { assignments: Vec<Word>, words: Vec<Word> },
    /// `( … )`
    Subshell(List),
    /// `{ …; }`
    Group(List),
    /// `if`, with the conditions and branches in the order they stand.
    If(Vec<List>),
    /// `for`, `select`, `while` and `until`: the variable and the words it takes, then the condition and the body.
    Loop {
        variable: Option<String>,
        words: Vec<Word>,
        lists: Vec<List>,
    },
    /// `case`, with the word and the patterns, then the branches.
    Case { words: Vec<Word>, branches: Vec<List> },
    /// `[[ … ]]` or `(( … ))`, which run nothing but the substitutions in their words.
    Condition(Vec<Word>),
    /// The definition of a function, whose body runs when it is called.
    Function { name: String, body: Box<Command> },
    /// Source text that could not be understood, up to the end of the command line.
    NotUnderstood(String),
}

/// A redirection such as `2> file`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redirect {
    /// The number in front of the operator.
    pub descriptor: Option<u32>,
    pub kind: RedirectKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RedirectKind {
    /// `<`
    Input(Word),
    /// `<>`
    ReadWrite(Word),
    /// `>`, `>>` and `>|`
    Output(Word),
    /// `&>`, `&>>` and `>&` with a file
    Both(Word),
    /// `<&` and `>&` with a descriptor
    Duplicate(Word),
    /// `<<<`
    HereString(Word),
    /// `<<` and `<<-`
    HereDocument(Document),
}

/// A here-document's text, which follows only after the line that names it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Document(pub(super) Arc<OnceLock<Word>>);

/// One word of a command, which the shell may still expand.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Word {
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// Text outside quotes, where patterns, braces and `~` are special.
    Plain(String),
    /// Text from quotes or behind a backslash, with the escapes resolved.
    Quoted(String),
    /// Something the shell replaces when the command runs: a parameter, an arithmetic expression, a command or process
    /// substitution, or the elements of an array.
    Expansion {
        /// As written, such as `${HOME}`.
        source: String,
        /// Whether it stands in double quotes, so that it stays one word.
        quoted: bool,
        /// The commands that run for it.
        scripts: Vec<List>,
    },
}

/// What stands for quoted text and expansions in `Word::mask`: no shell syntax and part of no name.
const MASKED: char = '\0';

impl Document {
    /// The text, with its expansions when the delimiter was not quoted.
    pub fn text(&self) -> Option<&Word> {
        self.0.get()
    }
}

impl Redirect {
    /// The word or text the redirection names.
    pub fn word(&self) -> Option<&Word> {
        match &self.kind {
            RedirectKind::Input(word)
            | RedirectKind::ReadWrite(word)
            | RedirectKind::Output(word)
            | RedirectKind::Both(word)
            | RedirectKind::Duplicate(word)
            | RedirectKind::HereString(word) => Some(word),
            RedirectKind::HereDocument(document) => document.text(),
        }
    }
}

impl Word {
    /// A word of exactly `text`.
    pub fn literal(text: &str) -> Word {
        Word {
            parts: vec![Part::Quoted(text.to_string())],
        }
    }

    /// The word without its quotes, with every expansion as written.
    pub fn text(&self) -> String {
        self.parts
            .iter()
            .map(|part| match part {
                Part::Plain(text) | Part::Quoted(text) => text.as_str(),
                Part::Expansion { source, .. } => source.as_str(),
            })
            .collect()
    }

    /// The word the program gets, when that is known without running anything: no expansion, pattern or braces. A `~` at
    /// the start stays as written.
    pub fn value(&self) -> Option<String> {
        let mask = self.mask();
        let pattern = mask.contains(['*', '?']) || mask.find('[').is_some_and(|at| mask[at..].contains(']'));
        // zsh replaces `=name` by the path of the program.
        let replaced = mask.starts_with('=') || (mask.starts_with(MASKED) && self.text().starts_with('~'));
        if self.expands() || pattern || replaced || self.has_braces() {
            return None;
        }
        Some(self.text())
    }

    /// Whether the word holds an expansion, whose text only the running shell knows.
    pub fn expands(&self) -> bool {
        self.parts.iter().any(|part| matches!(part, Part::Expansion { .. }))
    }

    /// Whether braces such as `{a,b}` or `{1..3}` turn the word into several.
    pub fn has_braces(&self) -> bool {
        let mask = self.mask();
        let (Some(open), Some(close)) = (mask.find('{'), mask.rfind('}')) else {
            return false;
        };
        open < close && (mask[open..close].contains(',') || mask[open..close].contains(".."))
    }

    /// Whether the word is nothing but unquoted expansions, which may leave no word at all or several.
    pub fn may_vanish(&self) -> bool {
        !self.parts.is_empty()
            && self
                .parts
                .iter()
                .all(|part| matches!(part, Part::Expansion { quoted: false, .. }))
    }

    /// The commands that run while the shell expands the word.
    pub fn scripts(&self) -> impl Iterator<Item = &List> {
        self.parts.iter().flat_map(|part| match part {
            Part::Expansion { scripts, .. } => scripts.as_slice(),
            _ => &[],
        })
    }

    /// The text outside quotes, with one placeholder for each quoted character and expansion.
    pub(super) fn mask(&self) -> String {
        let mut mask = String::new();
        for part in &self.parts {
            match part {
                Part::Plain(text) => mask.push_str(text),
                Part::Quoted(text) => mask.extend(text.chars().map(|_| MASKED)),
                Part::Expansion { .. } => mask.push(MASKED),
            }
        }
        mask
    }

    pub(super) fn push_plain(&mut self, c: char) {
        match self.parts.last_mut() {
            Some(Part::Plain(text)) => text.push(c),
            _ => self.parts.push(Part::Plain(c.to_string())),
        }
    }

    pub(super) fn push_quoted(&mut self, text: &str) {
        match self.parts.last_mut() {
            Some(Part::Quoted(last)) => last.push_str(text),
            _ => self.parts.push(Part::Quoted(text.to_string())),
        }
    }
}
