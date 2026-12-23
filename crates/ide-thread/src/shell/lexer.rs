//! Reads the words of a command line: quotes, escapes, expansions and here-documents. Text that shells read
//! differently, or that this reader does not know, is an error rather than a guess.

use super::syntax::{Document, List, Part, Word};

/// The command line goes on in a way this reader does not know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct NotUnderstood;

pub(super) type Read<T> = Result<T, NotUnderstood>;

/// How deep substitutions, compound commands and scripts in arguments nest before the rest counts as not understood,
/// so that no command line exhausts the stack.
pub(super) const MAX_DEPTH: usize = 32;

/// A here-document whose text follows after the current line.
pub(super) struct Pending {
    pub(super) delimiter: String,
    /// Whether the delimiter was quoted, so that nothing in the text is expanded.
    pub(super) quoted: bool,
    /// Whether tabs at the start of its lines are dropped, as `<<-` asks.
    pub(super) strips: bool,
    pub(super) document: Document,
}

/// The quotes an expansion stands in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Quotes {
    None,
    Double,
    Document,
}

pub(super) struct Parser<'a> {
    pub(super) text: &'a str,
    pub(super) at: usize,
    pub(super) depth: usize,
    pub(super) pending: Vec<Pending>,
}

/// Whether `c` ends a word outside quotes.
pub(super) fn is_meta(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '|' | '&' | ';' | '(' | ')' | '<' | '>')
}

fn is_name_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Where the variable name at the start of `text` ends; 0 when there is none.
pub(super) fn name_length(text: &str) -> usize {
    if !text.starts_with(is_name_start) {
        return 0;
    }
    text.find(|c| !is_name(c)).unwrap_or(text.len())
}

impl<'a> Parser<'a> {
    pub(super) fn new(text: &'a str, depth: usize) -> Parser<'a> {
        Parser {
            text,
            at: 0,
            depth,
            pending: Vec::new(),
        }
    }

    /// The next character as it stands.
    fn raw(&self) -> Option<char> {
        self.text[self.at..].chars().next()
    }

    fn take_raw(&mut self) -> Option<char> {
        let c = self.raw()?;
        self.at += c.len_utf8();
        Some(c)
    }

    /// The next character behind any backslash at a line's end, which joins the lines.
    pub(super) fn peek(&mut self) -> Option<char> {
        while self.text[self.at..].starts_with("\\\n") {
            self.at += 2;
        }
        self.raw()
    }

    pub(super) fn take(&mut self) -> Option<char> {
        self.peek()?;
        self.take_raw()
    }

    /// Whether the text goes on with `token`; moves behind it if so.
    pub(super) fn eat(&mut self, token: &str) -> bool {
        let start = self.at;
        let found = token.chars().all(|c| self.take() == Some(c));
        if !found {
            self.at = start;
        }
        found
    }

    pub(super) fn sees(&mut self, token: &str) -> bool {
        let start = self.at;
        let found = self.eat(token);
        self.at = start;
        found
    }

    /// Runs `read` one level deeper.
    pub(super) fn deeper<T>(&mut self, read: impl FnOnce(&mut Self) -> Read<T>) -> Read<T> {
        if self.depth >= MAX_DEPTH {
            return Err(NotUnderstood);
        }
        self.depth += 1;
        let result = read(self);
        self.depth -= 1;
        result
    }

    /// Moves to the next token of the line, past blanks and a comment.
    pub(super) fn skip_blanks(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t')) {
            self.take();
        }
        if self.peek() == Some('#') {
            self.at = self.text[self.at..]
                .find('\n')
                .map_or(self.text.len(), |end| self.at + end);
        }
    }

    /// The word that starts here; `None` when another token does.
    pub(super) fn word(&mut self) -> Read<Option<Word>> {
        self.word_with(|_| false)
    }

    /// `word`, in which the characters `also` names are plain text too.
    pub(super) fn word_with(&mut self, also: impl Fn(char) -> bool) -> Read<Option<Word>> {
        let mut word = Word::default();
        while let Some(c) = self.peek() {
            match c {
                '<' | '>' if self.sees("<(") || self.sees(">(") => {
                    let start = self.at;
                    self.take();
                    let script = self.substitution()?;
                    self.push_expansion(&mut word, start, Quotes::None, vec![script]);
                }
                c if also(c) => {
                    self.take();
                    word.push_plain(c);
                }
                c if is_meta(c) => break,
                '\'' => self.single(&mut word)?,
                '"' => self.double(&mut word)?,
                '$' => self.dollar(&mut word, Quotes::None)?,
                '`' => self.backticks(&mut word, Quotes::None)?,
                '\\' => {
                    self.take_raw();
                    let c = self.take_raw().filter(|c| !c.is_control()).ok_or(NotUnderstood)?;
                    word.push_quoted(c.encode_utf8(&mut [0; 4]));
                }
                // Shells disagree on whether other white space ends a word.
                c if c.is_control() || c.is_whitespace() => return Err(NotUnderstood),
                c => {
                    self.take();
                    word.push_plain(c);
                }
            }
        }
        Ok(Some(word).filter(|word| !word.parts.is_empty()))
    }

    fn push_expansion(&self, word: &mut Word, start: usize, quotes: Quotes, scripts: Vec<List>) {
        word.parts.push(Part::Expansion {
            source: self.text[start..self.at].to_string(),
            quoted: quotes != Quotes::None,
            scripts,
        });
    }

    /// `'…'`
    fn single(&mut self, word: &mut Word) -> Read<()> {
        self.take();
        let rest = &self.text[self.at..];
        let end = rest.find('\'').ok_or(NotUnderstood)?;
        word.push_quoted(&rest[..end]);
        self.at += end + 1;
        Ok(())
    }

    /// `"…"`
    fn double(&mut self, word: &mut Word) -> Read<()> {
        self.take();
        word.push_quoted("");
        loop {
            match self.peek().ok_or(NotUnderstood)? {
                '"' => {
                    self.take();
                    return Ok(());
                }
                _ => self.quoted_character(word, Quotes::Double)?,
            }
        }
    }

    /// One character or expansion of `"…"` or a here-document.
    fn quoted_character(&mut self, word: &mut Word, quotes: Quotes) -> Read<()> {
        match self.take_or_look(word, quotes)? {
            '\\' => match self.raw() {
                Some(c) if matches!(c, '$' | '`' | '\\') || (c == '"' && quotes == Quotes::Double) => {
                    self.take_raw();
                    word.push_quoted(c.encode_utf8(&mut [0; 4]));
                }
                _ => word.push_quoted("\\"),
            },
            MOVED => {}
            c => word.push_quoted(c.encode_utf8(&mut [0; 4])),
        }
        Ok(())
    }

    /// The next character of quoted text, or `MOVED` after an expansion went to `word`.
    fn take_or_look(&mut self, word: &mut Word, quotes: Quotes) -> Read<char> {
        match self.peek().ok_or(NotUnderstood)? {
            '$' => self.dollar(word, quotes).map(|()| MOVED),
            '`' => self.backticks(word, quotes).map(|()| MOVED),
            c => {
                self.take();
                Ok(c)
            }
        }
    }

    /// What starts with `$`: an expansion, `$'…'`, `$"…"` or the character itself.
    fn dollar(&mut self, word: &mut Word, quotes: Quotes) -> Read<()> {
        let start = self.at;
        self.take();
        let mut scripts = Vec::new();
        match self.peek() {
            Some('\'') if quotes == Quotes::None => return self.ansi_c(word),
            Some('"') if quotes == Quotes::None => return self.double(word),
            Some('(') if self.sees("((") => {
                self.eat("((");
                scripts = self
                    .deeper(|parser| parser.arithmetic(false))?
                    .scripts()
                    .cloned()
                    .collect();
            }
            Some('(') => scripts.push(self.substitution()?),
            Some('{') => scripts = self.deeper(|parser| parser.parameter(quotes))?,
            // `$[…]` is old arithmetic to bash and a subscript to other shells.
            Some('[') => return Err(NotUnderstood),
            Some(c) if is_name_start(c) => {
                while self.peek().is_some_and(is_name) {
                    self.take();
                }
            }
            Some(c) if c.is_ascii_digit() || "@*#?-$!".contains(c) => {
                self.take();
            }
            _ if quotes == Quotes::None => {
                word.push_plain('$');
                return Ok(());
            }
            _ => {
                word.push_quoted("$");
                return Ok(());
            }
        }
        self.push_expansion(word, start, quotes, scripts);
        Ok(())
    }

    /// The commands of `( … )` behind `$`, `<` or `>`.
    fn substitution(&mut self) -> Read<List> {
        self.take();
        let start = self.at;
        let outer = std::mem::take(&mut self.pending);
        let list = self.deeper(|parser| parser.list(&[]))?;
        // Whether a here-document of the line around it starts inside depends on the shell.
        let crosses = !outer.is_empty() && self.text[start..self.at].contains('\n');
        if crosses || !self.pending.is_empty() || !self.eat(")") {
            return Err(NotUnderstood);
        }
        self.pending = outer;
        Ok(list)
    }

    /// `` `…` ``, whose backslashes are resolved once before its text is read as commands.
    fn backticks(&mut self, word: &mut Word, quotes: Quotes) -> Read<()> {
        let start = self.at;
        self.take();
        let mut inside = String::new();
        loop {
            match self.take_raw().ok_or(NotUnderstood)? {
                '`' => break,
                '\\' => match self.raw() {
                    Some(c @ ('`' | '\\' | '$')) => {
                        self.take_raw();
                        inside.push(c);
                    }
                    Some('"') if quotes != Quotes::None => return Err(NotUnderstood),
                    _ => inside.push('\\'),
                },
                c => inside.push(c),
            }
        }
        let script = self.deeper(|parser| Parser::new(&inside, parser.depth).whole())?;
        self.push_expansion(word, start, quotes, vec![script]);
        Ok(())
    }

    /// An arithmetic expression up to its `))`, with the expansions in it; `;` only where a `for` has it.
    pub(super) fn arithmetic(&mut self, semicolons: bool) -> Read<Word> {
        let mut word = Word::default();
        let mut open = 0usize;
        loop {
            match self.take_or_look(&mut word, Quotes::Double)? {
                MOVED => {}
                '(' => open += 1,
                ')' if open > 0 => open -= 1,
                ')' if self.eat(")") => return Ok(word),
                // A single `)` makes it two nested subshells after all.
                ')' | '\'' | '"' | '\\' => return Err(NotUnderstood),
                ';' if !semicolons => return Err(NotUnderstood),
                _ => {}
            }
        }
    }

    /// `${…}`, with the commands that run for it.
    fn parameter(&mut self, quotes: Quotes) -> Read<Vec<List>> {
        self.take();
        let mut inside = Word::default();
        if self.peek().is_some_and(|c| matches!(c, '#' | '!')) {
            self.take();
            if self.eat("}") {
                return Ok(Vec::new());
            }
        }
        match self.take().ok_or(NotUnderstood)? {
            c if is_name(c) => {
                while self.peek().is_some_and(is_name) {
                    self.take();
                }
            }
            '@' | '*' | '?' | '-' | '$' | '#' | '!' => {}
            _ => return Err(NotUnderstood),
        }
        if self.eat("[") {
            loop {
                match self.take_or_look(&mut inside, Quotes::Double)? {
                    ']' => break,
                    '[' | '\'' | '"' | '\\' | '}' => return Err(NotUnderstood),
                    _ => {}
                }
            }
        }
        match self.take().ok_or(NotUnderstood)? {
            '}' => return Ok(inside.scripts().cloned().collect()),
            // `${x@P}` runs the substitutions in the variable's text.
            '@' if self.peek() == Some('P') => return Err(NotUnderstood),
            ':' | '-' | '=' | '?' | '+' | '#' | '%' | '/' | '^' | ',' | '@' => {}
            _ => return Err(NotUnderstood),
        }
        self.parameter_operand(&mut inside, quotes)?;
        Ok(inside.scripts().cloned().collect())
    }

    /// The word behind the operator in `${name…}`, with its `}`. Quotes and braces that bash and zsh pair differently
    /// here are not understood.
    fn parameter_operand(&mut self, inside: &mut Word, quotes: Quotes) -> Read<()> {
        loop {
            match self.peek().ok_or(NotUnderstood)? {
                '}' => {
                    self.take();
                    return Ok(());
                }
                '"' if quotes != Quotes::Document => self.double(inside)?,
                '$' if quotes == Quotes::Double && self.sees("$'") => {
                    let start = self.at;
                    self.take();
                    self.ansi_c(inside)?;
                    // Not every bash takes these quotes for quotes here, so nothing in them may depend on it.
                    let text = &self.text[start + 2..self.at - 1];
                    if text.contains(['}', '"', '\'', '$', '`']) {
                        return Err(NotUnderstood);
                    }
                }
                '\'' if quotes == Quotes::None => self.single(inside)?,
                '"' | '\'' | '{' => return Err(NotUnderstood),
                '(' if quotes == Quotes::None => return Err(NotUnderstood),
                '\\' => {
                    self.take_raw();
                    self.take_raw();
                }
                _ => {
                    self.take_or_look(inside, quotes)?;
                }
            }
        }
    }

    /// `$'…'`, where a backslash escapes even the quote.
    fn ansi_c(&mut self, word: &mut Word) -> Read<()> {
        self.take();
        let mut text = String::new();
        loop {
            match self.take_raw().ok_or(NotUnderstood)? {
                '\'' => break,
                '\\' => self.ansi_c_escape(&mut text)?,
                c => text.push(c),
            }
        }
        word.push_quoted(&text);
        Ok(())
    }

    /// Appends what the escape after a backslash inside `$'…'` stands for.
    fn ansi_c_escape(&mut self, out: &mut String) -> Read<()> {
        let c = self.take_raw().ok_or(NotUnderstood)?;
        let (radix, most) = match c {
            'a' => return push(out, '\x07'),
            'b' => return push(out, '\x08'),
            'e' | 'E' => return push(out, '\x1b'),
            'f' => return push(out, '\x0c'),
            'n' => return push(out, '\n'),
            'r' => return push(out, '\r'),
            't' => return push(out, '\t'),
            'v' => return push(out, '\x0b'),
            '\\' | '\'' | '"' | '?' => return push(out, c),
            'x' => (16, 2),
            'u' => (16, 4),
            'U' => (16, 8),
            '0'..='7' => (8, 3),
            // Only bash knows control characters written this way.
            'c' => return Err(NotUnderstood),
            _ => {
                out.push('\\');
                return push(out, c);
            }
        };
        let mut digits = String::new();
        if radix == 8 {
            digits.push(c);
        }
        while digits.len() < most && self.raw().is_some_and(|d| d.is_digit(radix)) {
            digits.extend(self.take_raw());
        }
        // The text ends at a zero byte in bash and goes on in zsh.
        let decoded = u32::from_str_radix(&digits, radix)
            .ok()
            .and_then(char::from_u32)
            .filter(|c| *c != '\0')
            .ok_or(NotUnderstood)?;
        push(out, decoded)
    }

    /// Moves past a line break and the here-documents that follow it.
    pub(super) fn line_break(&mut self) -> Read<()> {
        self.take();
        for pending in std::mem::take(&mut self.pending) {
            let body = self.document_body(&pending)?;
            let word = if pending.quoted {
                Word::literal(&body)
            } else {
                Parser::new(&body, self.depth).document()?
            };
            pending.document.0.set(word).map_err(|_| NotUnderstood)?;
        }
        Ok(())
    }

    /// The lines up to the delimiter of `pending`.
    fn document_body(&mut self, pending: &Pending) -> Read<String> {
        let mut body = String::new();
        // The start of a line that a backslash joins with the next one.
        let mut joined: Option<String> = None;
        loop {
            let rest = &self.text[self.at..];
            if rest.is_empty() {
                return Err(NotUnderstood);
            }
            let end = rest.find('\n').unwrap_or(rest.len());
            let mut line = &rest[..end];
            self.at += (end + 1).min(rest.len());
            if pending.strips {
                line = line.trim_start_matches('\t');
            }
            let ends = line == pending.delimiter;
            // Shells disagree on whether a joined line can be the delimiter, and on `)` right behind it.
            let whole = joined.as_ref().map(|start| format!("{start}{line}"));
            let closes = line
                .strip_prefix(pending.delimiter.as_str())
                .is_some_and(|rest| rest.starts_with([')', '`']));
            if closes || (whole.is_some() && ends) || whole.as_ref() == Some(&pending.delimiter) {
                return Err(NotUnderstood);
            }
            if ends {
                return Ok(body);
            }
            body.push_str(line);
            body.push('\n');
            let backslashes = line.chars().rev().take_while(|c| *c == '\\').count();
            joined = (!pending.quoted && backslashes % 2 == 1)
                .then(|| whole.as_deref().unwrap_or(line))
                .and_then(|line| line.strip_suffix('\\'))
                .map(str::to_string);
        }
    }

    /// All of the text as a here-document that expands.
    fn document(&mut self) -> Read<Word> {
        let mut word = Word::literal("");
        while self.peek().is_some() {
            self.quoted_character(&mut word, Quotes::Document)?;
        }
        Ok(word)
    }
}

/// What `Parser::take_or_look` gives after an expansion; a command line with this character is not read at all.
const MOVED: char = '\0';

fn push(out: &mut String, c: char) -> Read<()> {
    out.push(c);
    Ok(())
}
