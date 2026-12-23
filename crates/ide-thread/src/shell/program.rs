//! Whether a command's program is known, and the script a shell or `eval` gets.

use super::syntax::{Part, Word};

/// The file name of the program `word` names.
pub(super) fn base_name(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

/// Where a command's standard input comes from.
#[derive(Debug, Clone, Copy)]
pub(super) enum Input<'a> {
    /// The terminal, a file or whatever the command line itself has.
    Outside,
    /// The command before it in the pipeline.
    Pipe,
    /// A here-document or here-string.
    Text(&'a Word),
}

/// The commands another shell or `eval` runs for a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Script {
    /// The commands, with a placeholder for each command substitution, whose own commands are read already.
    pub(super) text: String,
    /// Whether the text is known without running anything.
    pub(super) known: bool,
    /// Whether the shell that reads it does so as bash does.
    pub(super) alike: bool,
    /// Whether it runs in the shell itself, so that a changed folder stays.
    pub(super) same_shell: bool,
}

/// The script the command with these words runs, whose program without wrappers is `program` and which reads `input`:
/// that of `eval`, of a shell's `-c`, or of a shell that reads its standard input.
pub(super) fn script(words: &[Word], program: &[Word], input: Input<'_>) -> Option<Script> {
    if let Some(at) = words.iter().position(|word| word.text() == "eval") {
        let rest = &words[at + 1..];
        let texts: Vec<String> = rest.iter().map(script_text).collect();
        return Some(Script {
            text: texts.join(" "),
            known: rest.iter().all(|word| word.value().is_some()),
            alike: true,
            same_shell: true,
        });
    }
    let at = words.iter().position(|word| is_shell(&word.text()))?;
    let shell = words[at].text();
    let shell = base_name(&shell);
    let call = ShellCall::read(shell, &words[at + 1..]);
    let runs = program.first().is_some_and(|word| is_shell(&word.text()));
    let text = match (call.script, input) {
        (Some(script), _) => Some(script),
        (None, _) if call.file || !runs => None,
        (None, Input::Text(word)) => Some(word),
        // What the pipe brings runs as commands nobody has seen.
        (None, Input::Pipe) => return Some(Script::unseen()),
        (None, Input::Outside) => None,
    };
    let Some(word) = text else {
        return (call.doubtful && runs).then(Script::unseen);
    };
    let text = script_text(word);
    Some(Script {
        known: !call.doubtful && word.value().is_some(),
        alike: !call.foreign && reads_alike(shell, &text),
        text,
        same_shell: false,
    })
}

impl Script {
    /// A script of which nothing is known.
    fn unseen() -> Script {
        Script {
            text: String::new(),
            known: false,
            alike: true,
            same_shell: false,
        }
    }
}

/// How a shell is called.
#[derive(Default)]
struct ShellCall<'a> {
    /// The word `-c` names.
    script: Option<&'a Word>,
    /// Whether it runs a script file.
    file: bool,
    /// Whether an expansion among the options may be an option itself.
    doubtful: bool,
    /// Whether it has options this reader does not know the meaning of.
    foreign: bool,
}

impl<'a> ShellCall<'a> {
    /// Reads the words behind the shell `shell`. `-c` takes the first word behind all options, and `-o` in a group of
    /// options takes the next word for itself, as in `bash -euo pipefail -c '…'`.
    fn read(shell: &str, words: &'a [Word]) -> ShellCall<'a> {
        let mut call = ShellCall::default();
        let (mut runs, mut stdin) = (false, false);
        let mut rest = words.iter();
        while let Some(word) = rest.next() {
            let text = word.text();
            if word.may_vanish() {
                call.doubtful = true;
                continue;
            }
            let operand = if text == "-" || text == "--" {
                rest.next()
            } else if let Some(long) = text.strip_prefix("--") {
                if matches!(long, "rcfile" | "init-file" | "emulate") {
                    rest.next();
                }
                // fish runs what these name.
                call.foreign |= long.starts_with("command") || long.starts_with("init-command");
                continue;
            } else if text.len() > 1 && text.starts_with(['-', '+']) {
                let options = &text[1..];
                runs |= options.contains('c');
                stdin |= options.contains('s');
                if shell == "fish" {
                    if options.ends_with('c') {
                        call.script = rest.next();
                        call.foreign |= rest.next().is_some_and(|next| next.text().starts_with('-'));
                        return call;
                    }
                    call.foreign |= options.contains(['c', 'C']);
                    continue;
                }
                for _ in 0..values(shell, options) {
                    rest.next();
                }
                continue;
            } else {
                Some(word)
            };
            if runs {
                call.script = operand;
            } else {
                call.file = !stdin && operand.is_some_and(|file| !is_standard_input(&file.text()));
            }
            break;
        }
        call
    }
}

/// How many of the next words the group of options `options` of the shell `shell` takes.
fn values(shell: &str, options: &str) -> usize {
    match shell {
        // The rest of the group is the option's name.
        "zsh" => usize::from(options.find('o').is_some_and(|at| at + 1 == options.len())),
        "bash" | "sh" => options.matches(['o', 'O']).count(),
        _ => options.matches('o').count(),
    }
}

fn is_standard_input(file: &str) -> bool {
    matches!(file, "/dev/stdin" | "/dev/fd/0")
}

fn is_shell(word: &str) -> bool {
    matches!(base_name(word), "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish")
}

/// Whether the shell `shell` reads the quotes in `text` as bash does.
fn reads_alike(shell: &str, text: &str) -> bool {
    match shell {
        // fish knows escapes inside single quotes.
        "fish" => !text.contains('\\'),
        // dash has no `$'…'`, so an escaped quote in it ends the text there.
        "sh" | "dash" => !(text.contains("$'") && text.contains("\\'")),
        _ => true,
    }
}

/// The word as another shell reads it: a placeholder variable stands for each command substitution, whose commands are
/// read where the word is.
pub(super) fn script_text(word: &Word) -> String {
    word.parts
        .iter()
        .map(|part| match part {
            Part::Expansion { scripts, .. } if !scripts.is_empty() => "$_",
            Part::Expansion { source, .. } => source.as_str(),
            Part::Plain(text) | Part::Quoted(text) => text.as_str(),
        })
        .collect()
}

/// Whether the program of a command, and the subcommand when it is git, are known without running anything.
pub(super) fn is_named(program: &[Word]) -> bool {
    let Some((name, args)) = program.split_first() else {
        return true;
    };
    match name.value() {
        None => false,
        Some(name) if base_name(&name) == "git" => super::git::is_named(args),
        Some(_) => true,
    }
}
