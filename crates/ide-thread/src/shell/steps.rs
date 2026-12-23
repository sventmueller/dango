//! The commands of a syntax tree in the order they stand, with those that substitutions, `eval` and other shells run.

use super::git::{Alias, alias};
use super::grammar::parse;
use super::program::{Input, is_named, script};
use super::syntax::{Command, CommandKind, List, Pipeline, Redirect, RedirectKind, Word};
use super::wrapper::program;

/// How deep aliases of git may stand for other aliases before the reader gives up.
const MAX_ALIAS_DEPTH: usize = 32;

/// One thing a command line does, as far as approvals look into it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// It runs a program.
    Call(Call),
    /// A shell of its own begins, whose changes of the folder end with its `Leave`.
    Enter,
    Leave,
    /// The compound command before it sends its output or takes its input elsewhere.
    Redirect {
        redirects: Vec<Redirect>,
        /// Whether `eval` or another shell runs it.
        nested: bool,
    },
    /// It defines a function, which may take the name of a program; the steps of its body follow.
    Function,
    /// A part follows that could not be understood; the calls behind it are guesses at what is in it.
    NotUnderstood,
}

/// One program with what it gets.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Call {
    /// The assignments in front, such as `RUST_LOG=debug`.
    pub assignments: Vec<Word>,
    /// The program and its arguments; empty when the command only assigns or redirects.
    pub words: Vec<Word>,
    pub redirects: Vec<Redirect>,
    /// Whether `eval` or another shell runs it.
    pub nested: bool,
    /// Whether it is known without running anything what it runs: the program, git's subcommand, and the script of a
    /// shell or `eval`.
    pub named: bool,
}

impl Call {
    /// The program and its arguments without wrappers such as `sudo` or `env` with their options, and without
    /// assignments, as text.
    pub fn program(&self) -> Vec<String> {
        program(&self.words).words.iter().map(Word::text).collect()
    }

    /// The program and its arguments as text.
    pub fn texts(&self) -> Vec<String> {
        self.words.iter().map(Word::text).collect()
    }
}

/// Where a command stands.
#[derive(Clone, Copy)]
struct Place<'a> {
    /// How many substitutions, compound commands and scripts are around it.
    depth: usize,
    nested: bool,
    input: Input<'a>,
}

#[derive(Default)]
struct Walk {
    steps: Vec<Step>,
}

/// The steps of `list`.
pub(super) fn steps(list: &List) -> Vec<Step> {
    let mut walk = Walk::default();
    walk.list(
        list,
        Place {
            depth: 0,
            nested: false,
            input: Input::Outside,
        },
    );
    walk.steps
}

impl Walk {
    fn list(&mut self, list: &List, place: Place<'_>) {
        for pipeline in &list.0 {
            self.pipeline(pipeline, place);
        }
    }

    /// `list` in a shell of its own.
    fn subshell(&mut self, list: &List, place: Place<'_>) {
        self.steps.push(Step::Enter);
        self.list(list, place);
        self.steps.push(Step::Leave);
    }

    fn pipeline(&mut self, pipeline: &Pipeline, place: Place<'_>) {
        if let [command] = pipeline.0.as_slice() {
            return self.command(command, place);
        }
        for (n, command) in pipeline.0.iter().enumerate() {
            let input = if n == 0 { place.input } else { Input::Pipe };
            self.steps.push(Step::Enter);
            self.command(command, Place { input, ..place });
            self.steps.push(Step::Leave);
        }
    }

    fn command(&mut self, command: &Command, place: Place<'_>) {
        let redirects = &command.redirects;
        let input = redirects.iter().rfind(|r| r.descriptor.unwrap_or(0) == 0);
        let input = input.and_then(|redirect| match &redirect.kind {
            RedirectKind::HereString(word) => Some(Input::Text(word)),
            RedirectKind::HereDocument(document) => document.text().map(Input::Text),
            RedirectKind::Input(_) | RedirectKind::ReadWrite(_) => Some(Input::Outside),
            _ => None,
        });
        let place = Place {
            input: input.unwrap_or(place.input),
            ..place
        };
        let inside = Place {
            depth: place.depth + 1,
            ..place
        };
        let names = redirects.iter().filter_map(Redirect::word);
        match &command.kind {
            CommandKind::Simple { assignments, words } => {
                self.substitutions(assignments.iter().chain(words).chain(names), place);
                return self.call(assignments, words, redirects, place);
            }
            CommandKind::NotUnderstood(text) => return self.guess(text, place),
            CommandKind::Subshell(list) => self.subshell(list, inside),
            CommandKind::Group(list) => self.list(list, inside),
            CommandKind::If(lists) => lists.iter().for_each(|list| self.list(list, inside)),
            CommandKind::Loop { variable, words, lists } => {
                self.substitutions(words, place);
                if let Some(variable) = variable.as_deref().filter(|name| steers_programs(name)) {
                    self.steps.push(Step::Call(Call {
                        assignments: vec![Word::literal(&format!("{variable}="))],
                        nested: place.nested,
                        named: true,
                        ..Call::default()
                    }));
                }
                lists.iter().for_each(|list| self.list(list, inside));
            }
            CommandKind::Case { words, branches } => {
                self.substitutions(words, place);
                branches.iter().for_each(|list| self.list(list, inside));
            }
            CommandKind::Condition(words) => self.substitutions(words, place),
            CommandKind::Function { body, .. } => {
                self.steps.push(Step::Function);
                self.command(
                    body,
                    Place {
                        input: Input::Outside,
                        ..inside
                    },
                );
            }
        }
        if !redirects.is_empty() {
            self.substitutions(names, place);
            self.steps.push(Step::Redirect {
                redirects: redirects.clone(),
                nested: place.nested,
            });
        }
    }

    /// The commands that run while the shell expands `words`.
    fn substitutions<'w>(&mut self, words: impl IntoIterator<Item = &'w Word>, place: Place<'_>) {
        for script in words.into_iter().flat_map(Word::scripts) {
            self.subshell(
                script,
                Place {
                    depth: place.depth + 1,
                    ..place
                },
            );
        }
    }

    fn call(&mut self, assignments: &[Word], words: &[Word], redirects: &[Redirect], place: Place<'_>) {
        let program = program(words);
        let alias = match alias(assignments, words) {
            Alias::Runs(words) if place.depth >= MAX_ALIAS_DEPTH => Alias::Unread(words),
            alias => alias,
        };
        if !program.understood || matches!(alias, Alias::Unread(_)) {
            self.steps.push(Step::NotUnderstood);
        }
        // `env -S` holds words of the command inside one of its own.
        let script =
            script(words, &program.words, place.input).or_else(|| script(&program.words, &program.words, place.input));
        self.steps.push(Step::Call(Call {
            assignments: assignments.to_vec(),
            words: words.to_vec(),
            redirects: redirects.to_vec(),
            nested: place.nested,
            named: program.understood && is_named(&program.words) && script.as_ref().is_none_or(|script| script.known),
        }));
        let inside = Place {
            depth: place.depth + 1,
            nested: true,
            input: Input::Outside,
        };
        match alias {
            Alias::Untouched => {}
            Alias::Runs(words) => {
                self.steps.push(Step::Enter);
                self.call(&[], &words, &[], inside);
                self.steps.push(Step::Leave);
            }
            Alias::Unread(words) if words.is_empty() => {}
            Alias::Unread(words) => self.steps.push(Step::Call(Call {
                words,
                nested: true,
                ..Call::default()
            })),
        }
        let Some(script) = script else { return };
        if !script.same_shell {
            self.steps.push(Step::Enter);
        }
        if script.alike {
            self.list(&parse(&script.text, inside.depth), inside);
        } else {
            self.guess(&script.text, inside);
        }
        if !script.same_shell {
            self.steps.push(Step::Leave);
        }
    }

    /// The calls `text` may hold, split without regard to quotes, so that what asks anyway can still say why.
    fn guess(&mut self, text: &str, place: Place<'_>) {
        self.steps.push(Step::NotUnderstood);
        for part in text.split([';', '|', '&', '\n', '(', ')', '`']) {
            let words: Vec<Word> = part
                .split_whitespace()
                .map(|word| word.replace(['\'', '"', '\\'], ""))
                .skip_while(|word| {
                    let word = word.as_str();
                    matches!(
                        word,
                        "" | "{" | "!" | "if" | "then" | "elif" | "else" | "while" | "until" | "do" | "time"
                    )
                })
                .map(|word| Word::literal(&word))
                .collect();
            if !words.is_empty() {
                self.steps.push(Step::Call(Call {
                    words,
                    nested: place.nested,
                    ..Call::default()
                }));
            }
        }
    }
}

/// Whether a loop over the variable `name` may change what programs do, as one over `PATH` does: variables of the
/// environment are written in capitals, but for a few known ones.
fn steers_programs(name: &str) -> bool {
    !name.contains(|c: char| c.is_ascii_lowercase()) || name.ends_with("_proxy") || name.starts_with("npm_config_")
}
