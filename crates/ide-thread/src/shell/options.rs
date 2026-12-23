//! How programs read the options among their arguments, by the rules of getopt, which git keeps as well: letters in one
//! word, values attached or in the next word, long options cut short, and `--` as the end.

use super::syntax::{Part, Word};

/// The options a program takes, each written with all its names, such as `-f --force`.
pub(super) struct Grammar {
    /// Those without a value.
    pub(super) flags: &'static [&'static str],
    /// Those that take a value only from their own word, as in `--color=always`.
    pub(super) attached: &'static [&'static str],
    /// Those that need a value, from their own word or else the next one.
    pub(super) valued: &'static [&'static str],
    /// Whether `--no-` before the name of a long option takes it back, as git has it.
    pub(super) negates: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Takes {
    Nothing,
    Attached,
    Value,
}

/// An option as given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Given {
    names: &'static str,
    /// Whether it is set, not taken back with `--no-`.
    on: bool,
}

impl Given {
    pub(super) fn is(&self, name: &str) -> bool {
        self.names.split(' ').any(|own| own == name)
    }
}

/// The options in one word.
#[derive(Debug, Default)]
pub(super) struct Options {
    pub(super) given: Vec<Given>,
    /// The value of the last one, where it is attached.
    pub(super) value: Option<String>,
    /// Whether the last one takes the next word as its value.
    pub(super) wants_next: bool,
    /// Whether the word holds something the program does not take.
    pub(super) unknown: bool,
}

/// The arguments of a program that takes options anywhere before `--`.
pub(super) struct Arguments<'w> {
    given: Vec<Given>,
    pub(super) operands: Vec<&'w Word>,
    /// The first operand, unless it stands behind `--`.
    pub(super) subcommand: Option<&'w Word>,
    /// Whether all options are known, and no word can become another option when the shell expands it.
    pub(super) certain: bool,
}

impl Arguments<'_> {
    /// Whether the option `name` is among them, also when it is taken back later.
    pub(super) fn names(&self, name: &str) -> bool {
        self.given.iter().any(|given| given.on && given.is(name))
    }

    /// Whether the option `name` is set in the end.
    pub(super) fn sets(&self, name: &str) -> bool {
        self.given
            .iter()
            .rfind(|given| given.is(name))
            .is_some_and(|given| given.on)
    }
}

impl Grammar {
    fn options(&self) -> impl Iterator<Item = (&'static str, Takes)> {
        let taking = |names: &'static [&'static str], takes| names.iter().map(move |names| (*names, takes));
        taking(self.flags, Takes::Nothing)
            .chain(taking(self.attached, Takes::Attached))
            .chain(taking(self.valued, Takes::Value))
    }

    /// The options in `word`, which starts with `-` and is more than that.
    pub(super) fn read(&self, word: &str) -> Options {
        match word.strip_prefix("--") {
            Some(long) => self.long(long),
            None => self.letters(&word[1..]),
        }
    }

    fn long(&self, word: &str) -> Options {
        let (name, value) = match word.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (word, None),
        };
        let Some((given, takes)) = self.named(name) else {
            return Options {
                unknown: true,
                ..Options::default()
            };
        };
        let takes = if given.on { takes } else { Takes::Nothing };
        Options {
            given: vec![given],
            wants_next: takes == Takes::Value && value.is_none(),
            unknown: takes == Takes::Nothing && value.is_some(),
            value,
        }
    }

    /// The long option `name` stands for: the one of that name, or else the only one that starts with it.
    fn named(&self, name: &str) -> Option<(Given, Takes)> {
        let mut starting: Vec<(Given, Takes)> = Vec::new();
        for (names, takes) in self.options() {
            for own in names.split(' ').filter_map(|own| own.strip_prefix("--")) {
                let negated = self.negates.then(|| format!("no-{own}"));
                for (own, on) in [(Some(own), true), (negated.as_deref(), false)] {
                    let found = (Given { names, on }, takes);
                    match own {
                        Some(own) if own == name => return Some(found),
                        Some(own) if own.starts_with(name) && !starting.contains(&found) => starting.push(found),
                        _ => {}
                    }
                }
            }
        }
        match starting.as_slice() {
            [only] => Some(*only),
            _ => None,
        }
    }

    fn letters(&self, word: &str) -> Options {
        let mut read = Options::default();
        for (at, letter) in word.char_indices() {
            let is_it = |names: &str| {
                names
                    .split(' ')
                    .any(|own| own.strip_prefix('-').is_some_and(|own| own.chars().eq([letter])))
            };
            let Some((names, takes)) = self.options().find(|(names, _)| is_it(names)) else {
                read.unknown = true;
                continue;
            };
            read.given.push(Given { names, on: true });
            if takes != Takes::Nothing {
                let value = &word[at + letter.len_utf8()..];
                read.wants_next = takes == Takes::Value && value.is_empty();
                read.value = (!value.is_empty()).then(|| value.to_string());
                break;
            }
        }
        read
    }

    /// The arguments `words` of a program that takes options anywhere before `--`.
    pub(super) fn arguments<'w>(&self, words: &'w [Word]) -> Arguments<'w> {
        let mut arguments = Arguments {
            given: Vec::new(),
            operands: Vec::new(),
            subcommand: None,
            certain: true,
        };
        let mut rest = words.iter();
        while let Some(word) = rest.next() {
            let text = word.text();
            if matches!(text.as_str(), "--" | "--end-of-options") {
                break;
            }
            arguments.certain &= !word.expands() && !word.has_braces();
            if text.len() < 2 || !text.starts_with('-') {
                arguments.operands.push(word);
                continue;
            }
            let options = self.read(&text);
            arguments.certain &= !options.unknown;
            arguments.given.extend(options.given);
            if options.wants_next {
                arguments.certain &= rest.next().is_none_or(stays_one_word);
            }
        }
        arguments.subcommand = arguments.operands.first().copied();
        arguments.operands.extend(rest);
        arguments
    }
}

/// Whether the shell makes exactly one word of `word`.
fn stays_one_word(word: &Word) -> bool {
    let splits = |part: &Part| matches!(part, Part::Expansion { quoted: false, .. });
    !word.has_braces() && !word.parts.iter().any(splits)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRAMMAR: Grammar = Grammar {
        flags: &["-n --dry-run", "-f --force", "--force-all", "-x"],
        attached: &["-c --color"],
        valued: &["-e --exclude", "-u --user"],
        negates: true,
    };

    /// The names of the options in `word`, those taken back with a `!`, then what is attached and what is missing.
    fn read(word: &str) -> String {
        let options = GRAMMAR.read(word);
        let mut parts: Vec<String> = (options.given.iter())
            .map(|given| format!("{}{}", if given.on { "" } else { "!" }, given.names))
            .collect();
        parts.extend(options.value.map(|value| format!("[{value}]")));
        parts.extend(options.wants_next.then(|| "[next]".to_string()));
        parts.extend(options.unknown.then(|| "?".to_string()));
        parts.join(", ")
    }

    #[test]
    fn letters_share_a_word_until_one_takes_the_rest_as_its_value() {
        for (word, expected) in [
            ("-nf", "-n --dry-run, -f --force"),
            ("-fenode", "-f --force, -e --exclude, [node]"),
            ("-fe", "-f --force, -e --exclude, [next]"),
            ("-xc", "-x, -c --color"),
            ("-cn", "-c --color, [n]"),
            ("-fqn", "-f --force, -n --dry-run, ?"),
        ] {
            assert_eq!(read(word), expected, "{word}");
        }
    }

    #[test]
    fn long_options_are_cut_short_negated_and_given_values_as_they_allow() {
        for (word, expected) in [
            ("--dry", "-n --dry-run"),
            ("--force", "-f --force"),
            ("--force-a", "--force-all"),
            ("--forc", "?"),
            ("--no-dry-run", "!-n --dry-run"),
            ("--no-dr", "!-n --dry-run"),
            ("--exclude", "-e --exclude, [next]"),
            ("--excl=a=b", "-e --exclude, [a=b]"),
            ("--no-exclude", "!-e --exclude"),
            ("--color", "-c --color"),
            ("--color=always", "-c --color, [always]"),
            ("--force=x", "-f --force, [x], ?"),
            ("--other", "?"),
        ] {
            assert_eq!(read(word), expected, "{word}");
        }
    }
}
