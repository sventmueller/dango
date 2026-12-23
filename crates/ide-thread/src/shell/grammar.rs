//! Reads commands: lists, pipelines, simple and compound commands with their redirections, in the grammar bash and zsh
//! share.

use super::lexer::{NotUnderstood, Parser, Pending, Read, is_meta, name_length};
use super::syntax::{Command, CommandKind, Document, List, Part, Pipeline, Redirect, RedirectKind, Word};

/// The words with a meaning of their own where a command starts.
const RESERVED: [&str; 21] = [
    "!", "{", "}", "[[", "if", "then", "elif", "else", "fi", "for", "select", "while", "until", "do", "done", "case",
    "esac", "function", "coproc", "time", "]]",
];

/// The commands that take arrays as arguments, as in `local -a x=(a b)`.
const DECLARING: [&str; 5] = ["declare", "typeset", "local", "export", "readonly"];

/// The syntax tree of `text`, read as a part of a command line that nests `depth` levels already. What could not be
/// understood is its last command, from where its list of pipelines goes on.
pub(super) fn parse(text: &str, depth: usize) -> List {
    let mut parser = Parser::new(text, depth);
    let mut list = List::default();
    if text.contains('\0') || depth >= super::lexer::MAX_DEPTH {
        list.0.push(not_understood(text));
        return list;
    }
    loop {
        let start = parser.at;
        match parser.item(&[]) {
            Ok(Some(pipelines)) => list.0.extend(pipelines),
            Ok(None) if parser.peek().is_none() && parser.pending.is_empty() => return list,
            Ok(None) | Err(NotUnderstood) => {
                list.0.push(not_understood(&text[start..]));
                return list;
            }
        }
    }
}

fn not_understood(text: &str) -> Pipeline {
    Pipeline(vec![Command {
        kind: CommandKind::NotUnderstood(text.to_string()),
        redirects: Vec::new(),
    }])
}

/// The words of `word` with the elements of the array behind it, which is an expansion of its own.
fn with_array(mut word: Word, source: &str, scripts: Vec<List>) -> Word {
    word.parts.push(Part::Expansion {
        source: source.to_string(),
        quoted: true,
        scripts,
    });
    word
}

/// How `word` reads in front of a command: `Some(true)` for an assignment that still lacks its value, `Some(false)` for
/// a whole one. A subscript that goes on in the next word is not understood.
fn assignment(word: &Word) -> Read<Option<bool>> {
    let mask = word.mask();
    let mut rest = &mask[name_length(&mask)..];
    if rest.len() == mask.len() {
        return Ok(None);
    }
    if let Some(subscript) = rest.strip_prefix('[') {
        let end = subscript.find(']').ok_or(NotUnderstood)?;
        rest = &subscript[end + 1..];
    }
    let value = rest.strip_prefix('+').unwrap_or(rest).strip_prefix('=');
    Ok(value.map(str::is_empty))
}

impl Parser<'_> {
    /// All of the text as commands.
    pub(super) fn whole(&mut self) -> Read<List> {
        let list = self.list(&[])?;
        if self.peek().is_some() || !self.pending.is_empty() {
            return Err(NotUnderstood);
        }
        Ok(list)
    }

    /// The pipelines up to `)`, `;;`, the end of the text or one of the reserved words `ends`, which stay to be read.
    pub(super) fn list(&mut self, ends: &[&str]) -> Read<List> {
        let mut list = List::default();
        while let Some(pipelines) = self.item(ends)? {
            list.0.extend(pipelines);
        }
        Ok(list)
    }

    /// `list`, where the shell asks for at least one command.
    fn commands(&mut self, ends: &[&str]) -> Read<List> {
        Some(self.list(ends)?)
            .filter(|list| !list.0.is_empty())
            .ok_or(NotUnderstood)
    }

    /// The next pipelines joined by `&&` and `||`, with the separator behind them; `None` where the list ends.
    fn item(&mut self, ends: &[&str]) -> Read<Option<Vec<Pipeline>>> {
        self.skip_lines()?;
        let ended = match self.peek() {
            None | Some(')') => true,
            Some(';') => self.sees(";;") || self.sees(";&"),
            _ => self.reserved().is_some_and(|word| ends.contains(&word)),
        };
        if ended {
            return Ok(None);
        }
        let mut pipelines = vec![self.pipeline()?];
        loop {
            self.skip_blanks();
            if !self.eat("&&") && !self.eat("||") {
                break;
            }
            self.skip_lines()?;
            pipelines.push(self.pipeline()?);
        }
        match self.peek() {
            None | Some(')') => {}
            Some('\n') => self.line_break()?,
            Some(';') if self.sees(";;") || self.sees(";&") => {}
            Some(';' | '&') => {
                self.take();
                self.skip_blanks();
                // Here-documents of the line belong to this item, so that a text without an end is not understood.
                if self.peek() == Some('\n') {
                    self.line_break()?;
                }
            }
            _ if self.reserved().is_some_and(|word| ends.contains(&word)) => {}
            _ => return Err(NotUnderstood),
        }
        Ok(Some(pipelines))
    }

    /// Moves past blanks, comments and line breaks.
    fn skip_lines(&mut self) -> Read<()> {
        self.skip_blanks();
        while self.peek() == Some('\n') {
            self.line_break()?;
            self.skip_blanks();
        }
        Ok(())
    }

    /// The reserved word that stands here on its own.
    fn reserved(&mut self) -> Option<&'static str> {
        let start = self.at;
        let found = RESERVED.into_iter().find(|word| {
            self.at = start;
            self.eat(word) && self.peek().is_none_or(is_meta)
        });
        self.at = start;
        found
    }

    fn eat_reserved(&mut self, word: &str) -> Read<()> {
        self.skip_lines()?;
        if self.reserved() != Some(word) || !self.eat(word) {
            return Err(NotUnderstood);
        }
        Ok(())
    }

    fn pipeline(&mut self) -> Read<Pipeline> {
        loop {
            self.skip_blanks();
            let start = self.at;
            match self.reserved() {
                Some("!") => {
                    self.eat("!");
                    // `!(…)` is a pattern where those are on.
                    if self.peek() == Some('(') {
                        return Err(NotUnderstood);
                    }
                }
                Some("time") => {
                    self.eat("time");
                    self.skip_blanks();
                    let options = self.at;
                    if self.eat("-p") && self.peek().is_some_and(|c| c == ' ' || c == '\t') {
                        continue;
                    }
                    self.at = options;
                    // With other options, or alone, it is the program of that name.
                    if self.peek().is_none_or(|c| c == '-' || (is_meta(c) && c != '(')) {
                        self.at = start;
                        break;
                    }
                }
                _ => break,
            }
        }
        let mut commands = vec![self.command()?];
        loop {
            self.skip_blanks();
            if self.sees("||") || !self.eat("|") {
                return Ok(Pipeline(commands));
            }
            self.eat("&");
            self.skip_lines()?;
            commands.push(self.command()?);
        }
    }

    fn command(&mut self) -> Read<Command> {
        self.skip_blanks();
        let Some(kind) = self.compound()? else {
            return self.simple();
        };
        let mut redirects = Vec::new();
        loop {
            self.skip_blanks();
            match self.redirect()? {
                Some(redirect) => redirects.push(redirect),
                None => return Ok(Command { kind, redirects }),
            }
        }
    }

    /// The compound command that starts here, without its redirections.
    fn compound(&mut self) -> Read<Option<CommandKind>> {
        if self.sees("((") {
            self.eat("((");
            let word = self.deeper(|parser| parser.arithmetic(false))?;
            return Ok(Some(CommandKind::Condition(vec![word])));
        }
        if self.eat("(") {
            let list = self.deeper(|parser| parser.commands(&[]))?;
            return if self.eat(")") {
                Ok(Some(CommandKind::Subshell(list)))
            } else {
                Err(NotUnderstood)
            };
        }
        let Some(word) = self.reserved() else {
            return Ok(None);
        };
        if word == "time" {
            return Ok(None);
        }
        self.eat(word);
        self.deeper(|parser| match word {
            "{" => {
                let list = parser.commands(&["}"])?;
                parser.eat_reserved("}")?;
                Ok(CommandKind::Group(list))
            }
            "if" => parser.branches(),
            "while" | "until" => {
                let condition = parser.commands(&["do"])?;
                Ok(CommandKind::Loop {
                    variable: None,
                    words: Vec::new(),
                    lists: vec![condition, parser.body()?],
                })
            }
            "for" | "select" => parser.words_loop(),
            "case" => parser.case(),
            "[[" => parser.condition(),
            "function" => {
                parser.skip_blanks();
                let name = parser.word()?.ok_or(NotUnderstood)?;
                parser.skip_blanks();
                parser.function(&name)
            }
            _ => Err(NotUnderstood),
        })
        .map(Some)
    }

    /// `if` behind its first word.
    fn branches(&mut self) -> Read<CommandKind> {
        let mut lists = vec![self.commands(&["then"])?];
        loop {
            self.eat_reserved("then")?;
            lists.push(self.commands(&["elif", "else", "fi"])?);
            match self.reserved().ok_or(NotUnderstood)? {
                "elif" => {
                    self.eat("elif");
                    lists.push(self.commands(&["then"])?);
                }
                "else" => {
                    self.eat("else");
                    lists.push(self.commands(&["fi"])?);
                    self.eat_reserved("fi")?;
                    return Ok(CommandKind::If(lists));
                }
                _ => {
                    self.eat_reserved("fi")?;
                    return Ok(CommandKind::If(lists));
                }
            }
        }
    }

    /// `do …; done`
    fn body(&mut self) -> Read<List> {
        self.eat_reserved("do")?;
        let list = self.commands(&["done"])?;
        self.eat_reserved("done")?;
        Ok(list)
    }

    /// `for` and `select` behind their first word.
    fn words_loop(&mut self) -> Read<CommandKind> {
        self.skip_blanks();
        let mut words = Vec::new();
        let mut variable = None;
        if self.eat("((") {
            words.push(self.arithmetic(true)?);
        } else {
            let name = self.word()?.ok_or(NotUnderstood)?.mask();
            if name.is_empty() || name_length(&name) != name.len() {
                return Err(NotUnderstood);
            }
            variable = Some(name);
            self.skip_lines()?;
            if self.eat_in() {
                loop {
                    self.skip_blanks();
                    match self.word()? {
                        Some(word) => words.push(word),
                        None => break,
                    }
                }
                if !matches!(self.peek(), Some(';' | '\n')) {
                    return Err(NotUnderstood);
                }
            }
        }
        self.skip_blanks();
        self.eat(";");
        Ok(CommandKind::Loop {
            variable,
            words,
            lists: vec![self.body()?],
        })
    }

    /// `in`, which is a word of its own only behind `for`, `select` and `case`.
    fn eat_in(&mut self) -> bool {
        let start = self.at;
        let found = self.eat("in") && self.peek().is_none_or(is_meta);
        if !found {
            self.at = start;
        }
        found
    }

    /// `case` behind its first word.
    fn case(&mut self) -> Read<CommandKind> {
        self.skip_blanks();
        let mut words = vec![self.word()?.ok_or(NotUnderstood)?];
        let mut branches = Vec::new();
        self.skip_lines()?;
        if !self.eat_in() {
            return Err(NotUnderstood);
        }
        loop {
            self.skip_lines()?;
            if self.reserved() == Some("esac") {
                self.eat("esac");
                return Ok(CommandKind::Case { words, branches });
            }
            self.eat("(");
            loop {
                self.skip_blanks();
                words.push(self.word()?.ok_or(NotUnderstood)?);
                self.skip_blanks();
                if self.eat(")") {
                    break;
                }
                if !self.eat("|") {
                    return Err(NotUnderstood);
                }
            }
            branches.push(self.list(&["esac"])?);
            if !self.eat(";;&") && !self.eat(";;") && !self.eat(";&") {
                self.eat_reserved("esac")?;
                return Ok(CommandKind::Case { words, branches });
            }
        }
    }

    /// `[[` behind its first word.
    fn condition(&mut self) -> Read<CommandKind> {
        let mut words = Vec::new();
        loop {
            self.skip_lines()?;
            if self.reserved() == Some("]]") {
                self.eat("]]");
                // An operand read as a number runs the substitutions in its text, even in single quotes.
                let runs =
                    |part: &Part| matches!(part, Part::Quoted(text) if text.contains("$(") || text.contains('`'));
                if words.iter().any(|word: &Word| word.parts.iter().any(runs)) {
                    return Err(NotUnderstood);
                }
                return Ok(CommandKind::Condition(words));
            }
            if ["&&", "||", "(", ")"].into_iter().any(|token| self.eat(token)) {
                continue;
            }
            let Some(word) = self.word()? else {
                if self.eat("<") || self.eat(">") {
                    continue;
                }
                return Err(NotUnderstood);
            };
            let matches = word.text() == "=~";
            words.push(word);
            if matches {
                self.skip_blanks();
                words.push(self.word_with(|c| matches!(c, '(' | ')' | '|'))?.ok_or(NotUnderstood)?);
            }
        }
    }

    /// The function `name` from its parentheses or body on.
    fn function(&mut self, name: &Word) -> Read<CommandKind> {
        if self.eat("(") {
            self.skip_blanks();
            if !self.eat(")") {
                return Err(NotUnderstood);
            }
        }
        self.skip_lines()?;
        let [Part::Plain(name)] = name.parts.as_slice() else {
            return Err(NotUnderstood);
        };
        // zsh takes any command as the body, bash only a compound one.
        let body = self.command()?;
        if matches!(body.kind, CommandKind::Simple { .. }) {
            return Err(NotUnderstood);
        }
        Ok(CommandKind::Function {
            name: name.clone(),
            body: Box::new(body),
        })
    }

    fn simple(&mut self) -> Read<Command> {
        let mut assignments = Vec::new();
        let mut words: Vec<Word> = Vec::new();
        let mut redirects = Vec::new();
        loop {
            self.skip_blanks();
            if let Some(redirect) = self.redirect()? {
                redirects.push(redirect);
                continue;
            }
            let Some(mut word) = self.word()? else { break };
            let declares = words
                .first()
                .and_then(Word::value)
                .is_some_and(|name| DECLARING.contains(&name.as_str()));
            let assigned = if words.is_empty() || declares {
                assignment(&word)?
            } else {
                None
            };
            if self.peek() == Some('(') && assigned == Some(true) {
                let (source, scripts) = self.array()?;
                word = with_array(word, source, scripts);
            }
            if words.is_empty() && assigned.is_some() {
                assignments.push(word);
                continue;
            }
            let first = words.is_empty() && assignments.is_empty() && redirects.is_empty();
            self.skip_blanks();
            if self.peek() == Some('(') {
                if !first {
                    return Err(NotUnderstood);
                }
                let kind = self.deeper(|parser| parser.function(&word))?;
                return Ok(Command { kind, redirects });
            }
            words.push(word);
        }
        if assignments.is_empty() && words.is_empty() && redirects.is_empty() {
            return Err(NotUnderstood);
        }
        Ok(Command {
            kind: CommandKind::Simple { assignments, words },
            redirects,
        })
    }

    /// The elements of an array from its `(` on: as written, and the commands that run for them.
    fn array(&mut self) -> Read<(&str, Vec<List>)> {
        let start = self.at;
        self.take();
        let mut scripts = Vec::new();
        loop {
            self.skip_blanks();
            if self.peek() == Some('\n') {
                if !self.pending.is_empty() {
                    return Err(NotUnderstood);
                }
                self.take();
                continue;
            }
            if self.eat(")") {
                return Ok((&self.text[start..self.at], scripts));
            }
            let word = self.word()?.ok_or(NotUnderstood)?;
            let mask = word.mask();
            // The subscript of an element may hold blanks and comment signs.
            if mask.starts_with('[') && !mask.contains(']') {
                return Err(NotUnderstood);
            }
            scripts.extend(word.scripts().cloned());
        }
    }

    /// The redirection that starts here, with the number in front of it.
    fn redirect(&mut self) -> Read<Option<Redirect>> {
        let start = self.at;
        let mut digits = String::new();
        while let Some(c) = self.peek().filter(char::is_ascii_digit) {
            self.take();
            digits.push(c);
        }
        let operator = if self.sees("<(") || self.sees(">(") {
            None
        } else {
            ["<<<", "<<-", "<<", "<&", "<>", "<", ">>", ">&", ">|", ">"]
                .into_iter()
                .find(|operator| self.eat(operator))
                .or_else(|| {
                    let both = digits.is_empty();
                    ["&>>", "&>"].into_iter().find(|operator| both && self.eat(operator))
                })
        };
        let Some(operator) = operator else {
            self.at = start;
            return Ok(None);
        };
        let descriptor = match digits.as_str() {
            "" => None,
            digits => Some(digits.parse().map_err(|_| NotUnderstood)?),
        };
        self.skip_blanks();
        let word = self.word()?.ok_or(NotUnderstood)?;
        let kind = match operator {
            "<<" | "<<-" => RedirectKind::HereDocument(self.here_document(&word, operator == "<<-")?),
            "<<<" => RedirectKind::HereString(word),
            "<" => RedirectKind::Input(word),
            "<>" => RedirectKind::ReadWrite(word),
            "&>" | "&>>" => RedirectKind::Both(word),
            ">&" if !is_descriptor(&word) => RedirectKind::Both(word),
            "<&" | ">&" => RedirectKind::Duplicate(word),
            _ => RedirectKind::Output(word),
        };
        Ok(Some(Redirect { descriptor, kind }))
    }

    /// Notes the here-document that ends at `delimiter`; its text follows after the line.
    fn here_document(&mut self, delimiter: &Word, strips: bool) -> Read<Document> {
        if delimiter.expands() || delimiter.text().contains('\n') {
            return Err(NotUnderstood);
        }
        let document = Document::default();
        self.pending.push(Pending {
            delimiter: delimiter.text(),
            quoted: delimiter.parts.iter().any(|part| matches!(part, Part::Quoted(_))),
            strips,
            document: document.clone(),
        });
        Ok(document)
    }
}

/// Whether `word` names a descriptor or closes one, as in `>&2` and `>&-`.
fn is_descriptor(word: &Word) -> bool {
    let text = word.text();
    let digits = text.strip_suffix('-').unwrap_or(&text);
    word.expands() || digits.chars().all(|c| c.is_ascii_digit())
}
