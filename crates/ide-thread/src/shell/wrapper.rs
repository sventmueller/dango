//! The programs that run the command behind their own options, such as `sudo` and `env`, each with the options it takes
//! on macOS or from GNU, util-linux and the BSDs.

use std::collections::VecDeque;

use super::grammar::parse;
use super::options::Grammar;
use super::program::{base_name, script_text};
use super::syntax::{CommandKind, Part, Word};

struct Wrapper {
    /// Its names, those Homebrew gives the GNU variants included.
    names: &'static [&'static str],
    options: Grammar,
    /// How many operands stand before the command.
    operands: usize,
    /// What it takes besides the options getopt knows.
    also: Also,
}

#[derive(PartialEq, Eq)]
enum Also {
    Nothing,
    /// `-5`, `--5` and `-+5`, as `nice` takes its number.
    Numbers,
    /// A lone `-` that ends the options, as `env` has it.
    Dash,
    /// Assignments between the options, and the host behind an `-h` of its own, as `sudo` has it.
    AssignmentsAndHost,
}

/// A wrapper without any options, which the others are written as changes of.
const PLAIN: Wrapper = Wrapper {
    names: &[],
    options: Grammar {
        flags: &[],
        attached: &[],
        valued: &[],
        negates: false,
    },
    operands: 0,
    also: Also::Nothing,
};

const WRAPPERS: &[Wrapper] = &[
    Wrapper {
        names: &["sudo"],
        options: Grammar {
            flags: &[
                "-A --askpass",
                "-B --bell",
                "-b --background",
                "-E",
                "-e --edit",
                "-H --set-home",
                "--help",
                "-i --login",
                "-K --remove-timestamp",
                "-k --reset-timestamp",
                "-l --list",
                "-N --no-update",
                "-n --non-interactive",
                "-P --preserve-groups",
                "-S --stdin",
                "-s --shell",
                "-V --version",
                "-v --validate",
            ],
            attached: &["-h", "--preserve-env"],
            valued: &[
                "-a --auth-type",
                "-C --close-from",
                "-c --login-class",
                "-D --chdir",
                "-g --group",
                "--host",
                "-p --prompt",
                "-R --chroot",
                "-r --role",
                "-T --command-timeout",
                "-t --type",
                "-U --other-user",
                "-u --user",
            ],
            negates: false,
        },
        also: Also::AssignmentsAndHost,
        ..PLAIN
    },
    Wrapper {
        names: &["doas"],
        options: Grammar {
            flags: &["-L", "-n", "-s"],
            valued: &["-a", "-C", "-u"],
            ..PLAIN.options
        },
        ..PLAIN
    },
    Wrapper {
        names: &["command"],
        options: Grammar {
            flags: &["-p", "-V", "-v"],
            ..PLAIN.options
        },
        ..PLAIN
    },
    Wrapper {
        names: &["builtin"],
        ..PLAIN
    },
    Wrapper {
        names: &["exec"],
        options: Grammar {
            flags: &["-c", "-l"],
            valued: &["-a"],
            ..PLAIN.options
        },
        ..PLAIN
    },
    Wrapper {
        names: &["nohup", "gnohup"],
        options: Grammar {
            flags: &["--help", "--version"],
            ..PLAIN.options
        },
        ..PLAIN
    },
    Wrapper {
        names: &["time", "gtime"],
        options: Grammar {
            flags: &[
                "-a --append",
                "-h",
                "--help",
                "-l",
                "-p --portability",
                "-q --quiet",
                "-V --version",
                "-v --verbose",
            ],
            valued: &["-f --format", "-o --output"],
            ..PLAIN.options
        },
        ..PLAIN
    },
    Wrapper {
        names: &["nice", "gnice"],
        options: Grammar {
            flags: &["--help", "--version"],
            valued: &["-n --adjustment"],
            ..PLAIN.options
        },
        also: Also::Numbers,
        ..PLAIN
    },
    Wrapper {
        names: &["env", "genv"],
        options: Grammar {
            flags: &[
                "-0 --null",
                "-i --ignore-environment",
                "-v --debug",
                "--list-signal-handling",
                "--help",
                "--version",
            ],
            attached: &["--block-signal", "--default-signal", "--ignore-signal"],
            valued: &[
                "-a --argv0",
                "-C --chdir",
                "--env0-from",
                "-P",
                "-S --split-string",
                "-u --unset",
            ],
            negates: false,
        },
        also: Also::Dash,
        ..PLAIN
    },
    Wrapper {
        names: &["timeout", "gtimeout"],
        options: Grammar {
            flags: &[
                "-f --foreground",
                "-h --help",
                "-p --preserve-status",
                "-v --verbose",
                "--version",
            ],
            valued: &["-k --kill-after", "-s --signal"],
            ..PLAIN.options
        },
        operands: 1,
        ..PLAIN
    },
    Wrapper {
        names: &["xargs", "gxargs"],
        options: Grammar {
            flags: &[
                "-0 --null",
                "-o --open-tty",
                "-p --interactive",
                "-r --no-run-if-empty",
                "-t --verbose",
                "-x --exit",
                "--show-limits",
                "--help",
                "--version",
            ],
            attached: &["-e --eof", "-i --replace", "-l --max-lines"],
            valued: &[
                "-a --arg-file",
                "-d --delimiter",
                "-E",
                "-I",
                "-J",
                "-L",
                "-n --max-args",
                "-P --max-procs",
                "--process-slot-var",
                "-R",
                "-S",
                "-s --max-chars",
            ],
            negates: false,
        },
        ..PLAIN
    },
    Wrapper {
        names: &["stdbuf", "gstdbuf"],
        options: Grammar {
            flags: &["--help", "--version"],
            valued: &["-e --error", "-i --input", "-o --output"],
            ..PLAIN.options
        },
        ..PLAIN
    },
    Wrapper {
        names: &["setsid"],
        options: Grammar {
            flags: &["-c --ctty", "-f --fork", "-h --help", "-V --version", "-w --wait"],
            ..PLAIN.options
        },
        ..PLAIN
    },
    Wrapper {
        names: &["caffeinate"],
        options: Grammar {
            flags: &["-d", "-h", "-i", "-m", "-s", "-u"],
            valued: &["-t", "-w"],
            ..PLAIN.options
        },
        ..PLAIN
    },
];

/// What a command runs behind its wrappers.
pub(super) struct Program {
    /// The program and its arguments; a guess where the wrappers' options are not understood.
    pub(super) words: Vec<Word>,
    /// Whether every wrapper takes the options it is given.
    pub(super) understood: bool,
}

/// The program and its arguments of one command's words `all`: without variable assignments in front and wrappers such
/// as `sudo` or `env` with their options.
pub(super) fn program(all: &[Word]) -> Program {
    let mut rest: VecDeque<Word> = all.iter().cloned().collect();
    let mut understood = true;
    while let Some(word) = rest.front().map(Word::text) {
        if is_assignment(&word) {
            rest.pop_front();
            continue;
        }
        let name = base_name(&word);
        let Some(wrapper) = WRAPPERS.iter().find(|wrapper| wrapper.names.contains(&name)) else {
            break;
        };
        rest.pop_front();
        understood &= wrapper.skip_options(&mut rest);
        for _ in 0..wrapper.operands {
            rest.pop_front();
        }
    }
    Program {
        words: rest.into(),
        understood,
    }
}

impl Wrapper {
    /// Takes the wrapper's options with their values from the front of `rest`; whether it takes all of them.
    fn skip_options(&self, rest: &mut VecDeque<Word>) -> bool {
        let mut understood = true;
        while let Some(option) = rest.front().map(script_text) {
            let assigns = self.also == Also::AssignmentsAndHost && is_assignment(&option);
            if !assigns && (!option.starts_with('-') || (option == "-" && self.also != Also::Dash)) {
                break;
            }
            rest.pop_front();
            if assigns || (self.also == Also::Numbers && is_number(&option)) {
                continue;
            }
            if matches!(option.as_str(), "-" | "--") {
                break;
            }
            let options = self.options.read(&option);
            understood &= !options.unknown;
            let host = self.also == Also::AssignmentsAndHost
                && option == "-h"
                && rest.front().is_some_and(|next| !next.text().starts_with('-'));
            let next = (options.wants_next || host).then(|| rest.pop_front()).flatten();
            if options.given.last().is_some_and(|given| given.is("--split-string")) {
                let line = options.value.or_else(|| next.as_ref().map(script_text));
                let line = line.unwrap_or_default();
                // `env` reads escapes the shell does not have, such as `\_` for a blank.
                understood &= !line.contains('\\');
                for word in split(&line).into_iter().rev() {
                    rest.push_front(word);
                }
            }
        }
        understood
    }
}

fn is_assignment(word: &str) -> bool {
    word.contains('=') && !word.starts_with(['-', '/', '='])
}

/// Whether `option` is a number as `nice` takes it, behind a `-` that may stand before a sign.
fn is_number(option: &str) -> bool {
    let number = option.strip_prefix('-').unwrap_or(option);
    let digits = number.strip_prefix(['-', '+']).unwrap_or(number);
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

/// The words of `line`, or one word nobody knows the value of when it is more than one simple command.
pub(super) fn split(line: &str) -> Vec<Word> {
    let mut pipelines = parse(line, 0).0;
    if let (Some(pipeline), true) = (pipelines.pop(), pipelines.is_empty())
        && let [command] = pipeline.0.as_slice()
        && let CommandKind::Simple { assignments, words } = &command.kind
        && command.redirects.is_empty()
    {
        return assignments.iter().chain(words).cloned().collect();
    }
    vec![Word {
        parts: vec![Part::Expansion {
            source: line.to_string(),
            quoted: false,
            scripts: Vec::new(),
        }],
    }]
}

#[cfg(test)]
mod tests;
