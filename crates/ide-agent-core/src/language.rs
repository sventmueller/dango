//! The language servers as an agent's tools ask them, without the agent: where a symbol is defined, used and called,
//! what a file and a type hold, the project's symbols, the problems of a file, renaming a symbol, moving and formatting
//! a file, and the code actions at a line. The app answers
//! each request once, on a thread of its own, and checks before it changes a file that the text the server answered for
//! is still the file's text.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ide_core::LockRepairing;
use serde::{Deserialize, Serialize};

use crate::diagnostics::Diagnostic;

/// The symbol a request is about: its name as it is written on a line of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct At {
    /// The file, by its real path.
    pub path: PathBuf,
    /// The line, counted from 1.
    pub line: u32,
    /// The symbol's name; `None` stands for the whole line, which only code actions accept.
    pub symbol: Option<String>,
    /// Which of the symbol's occurrences on the line, counted from 1.
    pub occurrence: u32,
}

/// A place a server names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    /// The file, by its real path.
    pub path: PathBuf,
    /// The line, counted from 1.
    pub line: u32,
    /// The column in UTF-16 units, counted from 0, as the protocol counts it.
    pub utf16: u32,
    /// The line's text as the server holds it, where it holds the file; else the agent reads the file.
    pub text: Option<String>,
}

/// A function that calls the one asked about, or that it calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub name: String,
    /// More about it, such as its signature, where it is known.
    pub detail: Option<String>,
    /// Where it is defined.
    pub place: Location,
    /// The lines of the calls, counted from 1: in the file of `place` for a caller, in the asked function's for a callee.
    pub calls: Vec<u32>,
}

/// A symbol of the project or of what it depends on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    /// What it is, in lowercase words such as `function` or `enum member`.
    pub kind: String,
    /// What contains it, such as a module or a type.
    pub container: Option<String>,
    pub place: Location,
    /// Whether it belongs to other people's code, such as a standard library or an installed package.
    pub dependency: bool,
}

/// A supertype or subtype of the type asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Type {
    pub name: String,
    /// What it is, as [`Symbol::kind`] says.
    pub kind: String,
    /// Where it is defined.
    pub place: Location,
}

/// A symbol of one file's outline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// What it is, as [`Symbol::kind`] says.
    pub kind: String,
    /// More about it, such as its signature, where it is known.
    pub detail: Option<String>,
    /// The lines it spans, counted from 1.
    pub lines: (u32, u32),
    /// How many symbols contain it.
    pub depth: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeAction {
    /// The id `apply_code_action` takes; it holds until the next listing of the same tools.
    pub id: u64,
    pub title: String,
    /// The protocol's kind, such as `quickfix`.
    pub kind: Option<String>,
    /// Whether it changes files by itself.
    pub edits: bool,
    /// The server command it runs, which may change anything the server reaches.
    pub command: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Changed {
    /// Each file it changed, by its real path, with how many edits it made there.
    pub files: Vec<(PathBuf, usize)>,
    /// The server command that ran after the edits.
    pub ran: Option<String>,
    /// A server command the action named only once resolved, which did not run since nobody approved it.
    pub skipped: Option<String>,
    /// The files of `files` that hold the change only in an open editor so far, not yet on disk.
    pub unsaved: Vec<PathBuf>,
    /// What went otherwise than one would expect, for the agent to read.
    pub notes: Vec<String>,
}

/// Why a request has no answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguageError {
    NoServer,
    /// The symbol does not occur on the line, or the line is past the file's end.
    NoSymbol,
    /// The file changed since the server answered.
    Stale(PathBuf),
    /// No code action has this id, or the list it came from was replaced.
    UnknownAction(u64),
    /// The change reaches a file outside the project.
    Outside(PathBuf),
    Cancelled,
    /// The server or the edit failed; their words.
    Failed(String),
}

/// Where a request's answer goes.
pub type Reply<T> = Box<dyn FnOnce(Result<T, LanguageError>) + Send>;

/// Cancels one request: what the app registers runs once, at once when the request was cancelled before.
#[derive(Clone, Default)]
pub struct Cancellation {
    inner: Arc<CancelInner>,
}

#[derive(Default)]
struct CancelInner {
    cancelled: AtomicBool,
    hooks: Mutex<Vec<Box<dyn FnOnce() + Send>>>,
}

impl Cancellation {
    pub fn new() -> Cancellation {
        Cancellation::default()
    }

    pub fn cancel(&self) {
        let hooks = {
            let mut hooks = self.inner.hooks.lock_or_reset("cancellation hooks");
            self.inner.cancelled.store(true, Ordering::SeqCst);
            std::mem::take(&mut *hooks)
        };
        for hook in hooks {
            hook();
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.load(Ordering::SeqCst)
    }

    /// Runs `hook` when the request is cancelled, such as cancelling the server's request.
    pub fn on_cancel(&self, hook: impl FnOnce() + Send + 'static) {
        {
            let mut hooks = self.inner.hooks.lock_or_reset("cancellation hooks");
            if !self.inner.cancelled.load(Ordering::SeqCst) {
                hooks.push(Box::new(hook));
                return;
            }
        }
        hook();
    }
}

/// The language servers of one project, as the app runs them.
pub trait LanguageTools: Send + Sync {
    /// Where the symbol `at` names is defined.
    fn definition(&self, at: At, cancel: &Cancellation, reply: Reply<Vec<Location>>);
    /// Where it is used, its declaration included.
    fn references(&self, at: At, cancel: &Cancellation, reply: Reply<Vec<Location>>);
    /// Renames it in every file the server names, as one undoable step.
    fn rename(&self, at: At, new_name: String, cancel: &Cancellation, reply: Reply<Changed>);
    /// The code actions at the symbol or the whole line; they replace the ones listed before.
    fn code_actions(&self, at: At, cancel: &Cancellation, reply: Reply<Vec<CodeAction>>);
    /// Applies the listed action `id` as one undoable step, then runs its server command if `run_command`.
    fn apply_code_action(&self, id: u64, run_command: bool, cancel: &Cancellation, reply: Reply<Changed>);

    /// The functions that call the one `at` names, or those it calls if `outgoing`.
    fn calls(&self, _at: At, _outgoing: bool, _cancel: &Cancellation, reply: Reply<Vec<Call>>) {
        reply(Err(LanguageError::NoServer));
    }

    /// What the servers say about the symbol `at` names, as Markdown, such as its type and documentation; `None` where
    /// they say nothing.
    fn hover(&self, _at: At, _cancel: &Cancellation, reply: Reply<Option<String>>) {
        reply(Err(LanguageError::NoServer));
    }

    /// What implements the interface, trait or method `at` names.
    fn implementations(&self, _at: At, _cancel: &Cancellation, reply: Reply<Vec<Location>>) {
        reply(Err(LanguageError::NoServer));
    }

    /// Where the type of the value `at` names is defined.
    fn type_definition(&self, _at: At, _cancel: &Cancellation, reply: Reply<Vec<Location>>) {
        reply(Err(LanguageError::NoServer));
    }

    /// The direct supertypes of the type `at` names, or its subtypes if `subtypes`.
    fn types(&self, _at: At, _subtypes: bool, _cancel: &Cancellation, reply: Reply<Vec<Type>>) {
        reply(Err(LanguageError::NoServer));
    }

    /// The symbols of the file `path`, by its real path, each after the one that contains it.
    fn outline(&self, _path: PathBuf, _cancel: &Cancellation, reply: Reply<Vec<Entry>>) {
        reply(Err(LanguageError::NoServer));
    }

    /// Formats the file `path`, by its real path, with the formatter the user's settings pick for it.
    fn format(&self, _path: PathBuf, _cancel: &Cancellation, reply: Reply<Changed>) {
        reply(Err(LanguageError::NoServer));
    }

    /// Moves the file or folder `from` to `to`, which must be free, with the changes the servers want for it, such as
    /// imports that name it; both by their real paths.
    fn move_file(&self, _from: PathBuf, _to: PathBuf, _cancel: &Cancellation, reply: Reply<Changed>) {
        reply(Err(LanguageError::NoServer));
    }

    /// The symbols whose names match `query`, the project's own before those of its dependencies.
    fn symbols(&self, _query: String, _cancel: &Cancellation, reply: Reply<Vec<Symbol>>) {
        reply(Err(LanguageError::NoServer));
    }

    /// The problems of the file `path`, by its real path, once the servers checked its present text; without one those
    /// known now in the whole project.
    fn problems(&self, _path: Option<PathBuf>, _cancel: &Cancellation, reply: Reply<Vec<Diagnostic>>) {
        reply(Err(LanguageError::NoServer));
    }
}

/// The UTF-16 range of occurrence `occurrence` (from 1) of `symbol` on `line`, a whole word where one is; `None` when
/// it does not occur that often.
pub fn locate(line: &str, symbol: &str, occurrence: u32) -> Option<(u32, u32)> {
    if symbol.is_empty() {
        return None;
    }
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let all: Vec<usize> = line.match_indices(symbol).map(|(at, _)| at).collect();
    let whole: Vec<usize> = all
        .iter()
        .copied()
        .filter(|&at| !word(line[..at].chars().next_back()) && !word(line[at + symbol.len()..].chars().next()))
        .collect();
    let found = if whole.is_empty() { all } else { whole };
    let at = *found.get(usize::try_from(occurrence.max(1) - 1).ok()?)?;
    let start = utf16_len(&line[..at]);
    Some((start, start + utf16_len(symbol)))
}

/// The column, in characters counted from 1, of UTF-16 offset `utf16` of `line`.
pub fn column(line: &str, utf16: u32) -> u32 {
    let mut units = 0;
    let mut chars = 0;
    for c in line.chars() {
        if units >= utf16 {
            break;
        }
        units += u32::try_from(c.len_utf16()).unwrap_or(2);
        chars += 1;
    }
    chars + 1
}

fn utf16_len(text: &str) -> u32 {
    u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_symbol_is_found_as_a_whole_word_and_counted_in_utf16() {
        let line = "let total = subtotal + total; // 😀 total";
        assert_eq!(locate(line, "total", 1), Some((4, 9)), "not inside subtotal");
        assert_eq!(locate(line, "total", 2), Some((23, 28)));
        assert_eq!(locate(line, "total", 3), Some((36, 41)), "the emoji counts two units");
        assert_eq!(locate(line, "total", 4), None);
        assert_eq!(
            locate("subtotal", "total", 1),
            Some((3, 8)),
            "a part of a word where no whole word is"
        );
        assert_eq!(locate(line, "", 1), None);
        assert_eq!(locate("x", "x", 0), Some((0, 1)), "occurrence 0 is the first");
    }

    /// Tools that know none of the requests with a default.
    struct Bare;

    impl LanguageTools for Bare {
        fn definition(&self, _: At, _: &Cancellation, _: Reply<Vec<Location>>) {}
        fn references(&self, _: At, _: &Cancellation, _: Reply<Vec<Location>>) {}
        fn rename(&self, _: At, _: String, _: &Cancellation, _: Reply<Changed>) {}
        fn code_actions(&self, _: At, _: &Cancellation, _: Reply<Vec<CodeAction>>) {}
        fn apply_code_action(&self, _: u64, _: bool, _: &Cancellation, _: Reply<Changed>) {}
    }

    #[test]
    fn tools_that_know_only_the_first_requests_say_that_no_server_answers() {
        fn heard<T: Send + 'static>(ask: impl FnOnce(Reply<T>)) -> Option<LanguageError> {
            let (sender, heard) = std::sync::mpsc::channel();
            ask(Box::new(move |answer| sender.send(answer.err()).unwrap()));
            heard.try_recv().unwrap()
        }
        let cancel = Cancellation::new();
        let at = At {
            path: "/p/a.rs".into(),
            line: 1,
            symbol: None,
            occurrence: 1,
        };
        let none = Some(LanguageError::NoServer);
        assert_eq!(heard(|reply| Bare.calls(at.clone(), false, &cancel, reply)), none);
        assert_eq!(heard(|reply| Bare.hover(at.clone(), &cancel, reply)), none);
        assert_eq!(heard(|reply| Bare.implementations(at.clone(), &cancel, reply)), none);
        assert_eq!(heard(|reply| Bare.type_definition(at.clone(), &cancel, reply)), none);
        assert_eq!(heard(|reply| Bare.types(at, true, &cancel, reply)), none);
        assert_eq!(heard(|reply| Bare.outline("/p/a.rs".into(), &cancel, reply)), none);
        assert_eq!(heard(|reply| Bare.format("/p/a.rs".into(), &cancel, reply)), none);
        let moved = heard(|reply| Bare.move_file("/p/a.rs".into(), "/p/b.rs".into(), &cancel, reply));
        assert_eq!(moved, none);
        assert_eq!(heard(|reply| Bare.symbols("x".into(), &cancel, reply)), none);
        assert_eq!(heard(|reply| Bare.problems(None, &cancel, reply)), none);
    }

    #[test]
    fn a_column_counts_characters_from_one() {
        assert_eq!(column("ab😀cd", 0), 1);
        assert_eq!(column("ab😀cd", 4), 4);
        assert_eq!(column("ab😀cd", 5), 5);
        assert_eq!(column("ab", 9), 3, "past the end ends there");
    }

    #[test]
    fn a_cancellation_runs_what_was_registered_once_and_later_ones_at_once() {
        let cancel = Cancellation::new();
        let (tx, rx) = std::sync::mpsc::channel();
        let early = tx.clone();
        cancel.on_cancel(move || early.send(1).unwrap());
        assert!(rx.try_recv().is_err());
        cancel.cancel();
        cancel.cancel();
        cancel.on_cancel(move || tx.send(2).unwrap());
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [1, 2]);
        assert!(cancel.is_cancelled());
    }
}
