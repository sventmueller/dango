//! Errors and warnings a failed command printed, read from the end of its output (E349): rustc and cargo, tsc, go
//! build and vet, ESLint's stylish and unix formats, gcc and clang, Python tracebacks and the general
//! `file:line:column: message`. The paths stay as printed; the caller resolves them in the command's folder.

/// How many lines at the end of a command's output are read.
pub const MOST_LINES: usize = 5_000;

/// How many problems one output yields at most.
pub const MOST_PROBLEMS: usize = 1_000;

/// How bad a problem is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Severity {
    Error,
    Warning,
}

/// A problem in a file, as a compiler or linter reported it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Problem {
    /// The path as printed, relative to the command's folder unless absolute.
    pub path: String,
    /// The line, from 1.
    pub line: u32,
    /// The column, from 1, where the tool named one.
    pub column: Option<u32>,
    pub severity: Severity,
    pub message: String,
}

/// A file, line and column at the start of a line of output, with what follows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Place<'a> {
    path: &'a str,
    line: u32,
    column: Option<u32>,
    rest: &'a str,
}

/// What the lines before the current one began.
#[derive(Debug, Default)]
struct Reading {
    /// A rustc header, whose place follows on the next line after `-->`.
    rust: Option<(Severity, String)>,
    /// The file whose problems ESLint's stylish format lists below it.
    eslint: Option<String>,
    /// The frames of a Python traceback so far: path and line.
    frames: Vec<(String, u32)>,
}

/// The problems in the last `MOST_LINES` lines of `output`, in the order printed, each once.
pub fn scan(output: &str) -> Vec<Problem> {
    let lines: Vec<&str> = output.lines().collect();
    let first = lines.len().saturating_sub(MOST_LINES);
    let mut reading = Reading::default();
    let mut found: Vec<Problem> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for line in &lines[first..] {
        let line = line.trim_end_matches('\r');
        if let Some(problem) = read_line(&mut reading, line)
            && seen.insert(problem.clone())
        {
            found.push(problem);
            if found.len() == MOST_PROBLEMS {
                break;
            }
        }
    }
    found
}

fn read_line(reading: &mut Reading, line: &str) -> Option<Problem> {
    let rust = reading.rust.take();
    if let Some(problem) = python(reading, line) {
        return Some(problem);
    }
    if let Some((severity, message)) = rust
        && let Some(place) = line.trim_start().strip_prefix("--> ").and_then(place_at)
    {
        return Some(problem(place, severity, message));
    }
    if let Some(header) = rust_header(line) {
        reading.rust = Some(header);
        return None;
    }
    if let Some(problem) = stylish_row(reading, line) {
        return Some(problem);
    }
    if let Some(problem) = tsc(line) {
        return Some(problem);
    }
    if let Some(problem) = panicked(line) {
        return Some(problem);
    }
    if let Some(problem) = general(line) {
        reading.eslint = None;
        return Some(problem);
    }
    if stylish_file(line) {
        reading.eslint = Some(line.trim().to_string());
    } else if !line.trim().is_empty() && !line.starts_with(char::is_whitespace) {
        reading.eslint = None;
    }
    None
}

fn problem(place: Place<'_>, severity: Severity, message: String) -> Problem {
    Problem {
        path: place.path.to_string(),
        line: place.line,
        column: place.column,
        severity,
        message,
    }
}

/// `error[E0308]: mismatched types` or `warning: unused variable`, rustc's header above the place.
fn rust_header(line: &str) -> Option<(Severity, String)> {
    let (severity, rest) = if let Some(rest) = line.strip_prefix("error") {
        (Severity::Error, rest)
    } else {
        (Severity::Warning, line.strip_prefix("warning")?)
    };
    let (code, rest) = match rest.strip_prefix('[') {
        Some(rest) => {
            let (code, rest) = rest.split_once(']')?;
            if code.is_empty() || !code.chars().all(|c| c.is_ascii_alphanumeric()) {
                return None;
            }
            (Some(code), rest)
        }
        None => (None, rest),
    };
    let message = rest.strip_prefix(": ")?.trim();
    if message.is_empty() {
        return None;
    }
    Some((
        severity,
        code.map_or_else(|| message.to_string(), |code| format!("{message} [{code}]")),
    ))
}

/// A line of a Python traceback: a frame is kept, and the exception's line after the frames marks the innermost
/// frame of the user's own code.
fn python(reading: &mut Reading, line: &str) -> Option<Problem> {
    if line.starts_with("Traceback (most recent call last)") {
        reading.frames.clear();
        return None;
    }
    if let Some(frame) = python_frame(line) {
        reading.frames.push(frame);
        return None;
    }
    if reading.frames.is_empty() || line.starts_with(char::is_whitespace) || line.trim().is_empty() {
        return None;
    }
    let frames = std::mem::take(&mut reading.frames);
    let library = |path: &str| path.starts_with('<') || path.contains("site-packages") || path.contains("/lib/python");
    let (path, number) = frames
        .iter()
        .rev()
        .find(|(path, _)| !library(path))
        .or(frames.last())?
        .clone();
    Some(Problem {
        path,
        line: number,
        column: None,
        severity: Severity::Error,
        message: line.trim().to_string(),
    })
}

/// `  File "app/main.py", line 12, in run`: the path and line.
fn python_frame(line: &str) -> Option<(String, u32)> {
    let rest = line.trim_start().strip_prefix("File \"")?;
    let (path, rest) = rest.split_once('"')?;
    let (line, _) = number(rest.strip_prefix(", line ")?)?;
    (!path.is_empty()).then(|| (path.to_string(), line))
}

/// `src/a.ts(12,5): error TS2322: Type …`, tsc's own format.
fn tsc(line: &str) -> Option<Problem> {
    let text = line.trim_start();
    let open = text.find('(')?;
    let path = &text[..open];
    if !is_path(path) {
        return None;
    }
    let (line_number, rest) = number(&text[open + 1..])?;
    let (column, rest) = number(rest.strip_prefix(',')?)?;
    let rest = rest.strip_prefix("):")?;
    let (severity, message) = severity_of(rest.trim())?;
    let place = Place {
        path,
        line: line_number,
        column: Some(column),
        rest,
    };
    Some(problem(place, severity, message.to_string()))
}

/// `thread 'main' panicked at src/main.rs:4:5:`, a Rust panic.
fn panicked(line: &str) -> Option<Problem> {
    let (_, rest) = line.split_once("' panicked at ")?;
    let place = place_at(rest.trim_end_matches(':'))?;
    Some(problem(place, Severity::Error, "panicked".to_string()))
}

/// `path:line:column: message` or `path:line: message`, as go, gcc, clang, ESLint's unix format, pytest and many
/// others print, and tsc's `path:line:column - error TS…: message`.
fn general(line: &str) -> Option<Problem> {
    let place = place_at(line.trim_start())?;
    let rest = place.rest;
    let message = if let Some(message) = rest.strip_prefix(':') {
        message
    } else {
        rest.strip_prefix(" - ")?
    }
    .trim();
    let (severity, message) = severity_of(message)?;
    if message.is_empty() {
        return None;
    }
    let severity = if message.ends_with(']') && message.contains("[Warning/") {
        Severity::Warning
    } else {
        severity
    };
    Some(problem(place, severity, message.to_string()))
}

/// The severity a message names at its start and the message without it; none for a note or help, which belong to
/// a problem above them. A message without one is an error.
fn severity_of(message: &str) -> Option<(Severity, &str)> {
    let words: [(&str, Option<Severity>); 6] = [
        ("fatal error", Some(Severity::Error)),
        ("error", Some(Severity::Error)),
        ("warning", Some(Severity::Warning)),
        ("note", None),
        ("help", None),
        ("info", None),
    ];
    for (word, severity) in words {
        let Some(rest) = strip_prefix_ignoring_case(message, word) else {
            continue;
        };
        if let Some(rest) = rest.strip_prefix(':').or_else(|| rest.strip_prefix(' ')) {
            return severity.map(|severity| (severity, rest.trim()));
        }
    }
    Some((Severity::Error, message))
}

fn strip_prefix_ignoring_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &text[prefix.len()..])
}

/// A line of ESLint's stylish format alone: a path, the file the rows below it are in.
fn stylish_file(line: &str) -> bool {
    !line.starts_with(char::is_whitespace) && {
        let path = line.trim_end();
        (path.starts_with('/') || path.starts_with("./")) && has_extension(path) && !path.contains("://")
    }
}

/// `  12:5  error  'x' is defined but never used  no-unused-vars`, a row of ESLint's stylish format.
fn stylish_row(reading: &Reading, line: &str) -> Option<Problem> {
    let path = reading.eslint.as_deref()?;
    if !line.starts_with(char::is_whitespace) {
        return None;
    }
    let (line_number, rest) = number(line.trim_start())?;
    let (column, rest) = number(rest.strip_prefix(':')?)?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim_start();
    let (severity, rest) = if let Some(rest) = rest.strip_prefix("error") {
        (Severity::Error, rest)
    } else {
        (Severity::Warning, rest.strip_prefix("warning")?)
    };
    let text = rest.trim();
    if text.is_empty() {
        return None;
    }
    let message = match text.rsplit_once("  ") {
        Some((message, rule)) => format!("{} ({})", message.trim(), rule.trim()),
        None => text.to_string(),
    };
    Some(Problem {
        path: path.to_string(),
        line: line_number,
        column: Some(column),
        severity,
        message,
    })
}

/// The place `text` starts with: a path without blanks, `:line` and perhaps `:column`.
fn place_at(text: &str) -> Option<Place<'_>> {
    for (at, _) in text.match_indices(':') {
        let path = &text[..at];
        if path.contains(char::is_whitespace) {
            return None;
        }
        if !is_path(path) {
            continue;
        }
        let Some((line, rest)) = number(&text[at + 1..]) else {
            continue;
        };
        let (column, rest) = match rest.strip_prefix(':').and_then(number) {
            Some((column, rest)) => (Some(column), rest),
            None => (None, rest),
        };
        return Some(Place {
            path,
            line,
            column,
            rest,
        });
    }
    None
}

/// Whether `path` may name a source file: no blanks, no address, and a name with an extension.
fn is_path(path: &str) -> bool {
    !path.is_empty() && !path.contains(char::is_whitespace) && !path.contains("://") && has_extension(path)
}

fn has_extension(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.rsplit_once('.').is_some_and(|(stem, extension)| {
        !stem.is_empty() && (1..=10).contains(&extension.len()) && extension.chars().all(|c| c.is_ascii_alphanumeric())
    })
}

/// The number `text` starts with, from 1, and what follows it.
fn number(text: &str) -> Option<(u32, &str)> {
    let digits = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    if digits == 0 || digits > 9 {
        return None;
    }
    let value: u32 = text[..digits].parse().ok()?;
    (value > 0).then(|| (value, &text[digits..]))
}

#[cfg(test)]
mod tests;
