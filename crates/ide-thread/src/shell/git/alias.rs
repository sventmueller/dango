//! What git runs for an alias that the command line itself defines, and where it changes what aliases mean unseen.

use super::super::program::script_text;
use super::super::syntax::Word;
use super::super::wrapper::split;
use super::{MAX_GIT_WORDS, is_git, subcommand};

/// The characters git and the shell read differently in the text of an alias.
const READ_DIFFERENTLY: [char; 16] = [
    '#', '$', '`', ';', '&', '|', '<', '>', '(', ')', '{', '}', '*', '?', '\\', '\n',
];

/// How a command deals with aliases.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::shell) enum Alias {
    /// It defines none, as far as the command line shows.
    Untouched,
    /// It runs an alias of its own, which stands for these words.
    Runs(Vec<Word>),
    /// It defines aliases in a way that leaves open what they run; the words are a guess.
    Unread(Vec<Word>),
}

/// What a setting given on the command line means for aliases.
enum Setting {
    Other,
    Alias {
        name: String,
        value: String,
    },
    /// It may define an alias, but not which or what it runs.
    Unread,
}

/// How the command with these assignments and words deals with aliases.
pub(in crate::shell) fn alias(assignments: &[Word], words: &[Word]) -> Alias {
    if assignments.iter().chain(words).any(configures_by_environment) {
        return Alias::Unread(Vec::new());
    }
    let mut calls = words
        .iter()
        .enumerate()
        .filter(|(_, word)| is_git(word))
        .take(MAX_GIT_WORDS)
        .map(|(at, _)| of_call(&words[at..]))
        .filter(|alias| *alias != Alias::Untouched);
    match (calls.next(), calls.next()) {
        (None, _) => Alias::Untouched,
        (Some(alias), None) => alias,
        (Some(Alias::Runs(words) | Alias::Unread(words)), Some(_)) => Alias::Unread(words),
        (Some(Alias::Untouched), Some(_)) => Alias::Untouched,
    }
}

/// How the git call `words`, which starts with `git`, deals with aliases.
fn of_call(words: &[Word]) -> Alias {
    let Some(at) = subcommand(&words[1..]).map(|at| at + 1) else {
        return Alias::Untouched;
    };
    let (options, called, rest) = (&words[1..at], &words[at], &words[at + 1..]);
    let called = called.text();
    if called == "config"
        && let Some(value) = defined_for_later(rest)
    {
        return Alias::Unread(guess(&value.text()));
    }
    let mut kept = Vec::new();
    let mut runs = None;
    let mut others = false;
    let mut left = options.iter();
    while let Some(option) = left.next() {
        let text = option.text();
        let (setting, value) = if text == "-c" {
            let value = left.next();
            (value.map_or(Setting::Other, setting), value)
        } else if text == "--config-env" {
            let value = left.next();
            (value.map_or(Setting::Other, from_environment), value)
        } else if let Some(named) = text.strip_prefix("--config-env=") {
            (from_environment(&Word::literal(named)), None)
        } else {
            (Setting::Other, None)
        };
        match setting {
            Setting::Unread => return Alias::Unread(Vec::new()),
            Setting::Alias { name, value } if name.eq_ignore_ascii_case(&called) => {
                runs = Some(value);
                continue;
            }
            Setting::Alias { .. } => others = true,
            Setting::Other => {}
        }
        kept.push(option.clone());
        kept.extend(value.cloned());
    }
    match runs {
        Some(text) => expansion(&text, &words[0], kept, rest, others),
        // Nothing here calls the alias, but a hook or a script that git starts may.
        None if others => Alias::Unread(Vec::new()),
        None => Alias::Untouched,
    }
}

/// What an alias with the text `text` runs when it is called with `rest` behind git's options `options`.
fn expansion(text: &str, git: &Word, options: Vec<Word>, rest: &[Word], others: bool) -> Alias {
    if let Some(script) = text.strip_prefix('!') {
        let script = std::iter::once(script.to_string()).chain(rest.iter().map(quoted));
        let script = script.collect::<Vec<_>>().join(" ");
        let words = vec![Word::literal("sh"), Word::literal("-c"), Word::literal(&script)];
        // Every git the script starts knows the other aliases too.
        return if others {
            Alias::Unread(words)
        } else {
            Alias::Runs(words)
        };
    }
    if text.contains(READ_DIFFERENTLY) {
        return Alias::Unread(guess(text));
    }
    let mut words = vec![git.clone()];
    words.extend(options);
    words.extend(split(text));
    words.extend(rest.iter().cloned());
    Alias::Runs(words)
}

/// The words an alias with the text `text` may run, so that the question can say what is at stake.
fn guess(text: &str) -> Vec<Word> {
    let (first, text) = match text.strip_prefix('!') {
        Some(script) => (None, script),
        None => (Some(Word::literal("git")), text),
    };
    let words = text
        .split_whitespace()
        .map(|word| Word::literal(&word.replace(['\'', '"', '\\'], "")));
    first.into_iter().chain(words).collect()
}

/// The word as a script writes it to get the same value.
fn quoted(word: &Word) -> String {
    match word.value() {
        Some(value) => format!("'{}'", value.replace('\'', r"'\''")),
        None => script_text(word),
    }
}

/// What the argument `word` of `-c` sets.
fn setting(word: &Word) -> Setting {
    match key(word) {
        None => Setting::Unread,
        Some(key) => match kind(&key) {
            Kind::Other => Setting::Other,
            Kind::File => Setting::Unread,
            Kind::Alias(name) => match word.value().as_deref().and_then(|text| text.split_once('=')) {
                // A name with a dot is the newer form `alias.<name>.command`.
                Some((_, value)) if !name.contains('.') => Setting::Alias {
                    name: name.to_string(),
                    value: value.trim().to_string(),
                },
                _ => Setting::Unread,
            },
        },
    }
}

/// What the argument `word` of `--config-env` sets, whose value stands in a variable.
fn from_environment(word: &Word) -> Setting {
    match key(word).as_deref().map(kind) {
        Some(Kind::Other) => Setting::Other,
        _ => Setting::Unread,
    }
}

/// The name in front of the `=` in `word`, if it is known without running anything.
fn key(word: &Word) -> Option<String> {
    if word.has_braces() {
        return None;
    }
    let text = word.text();
    let key = text.split('=').next().unwrap_or_default();
    // An expansion is part of the text as written, `$` or a backtick first.
    (!word.expands() || (text.contains('=') && !key.contains(['$', '`']))).then(|| key.to_string())
}

enum Kind<'a> {
    Alias(&'a str),
    /// It names a file with more settings.
    File,
    Other,
}

/// What the setting `key` is about.
fn kind(key: &str) -> Kind<'_> {
    match key.trim().split_once('.') {
        Some((section, name)) if section.eq_ignore_ascii_case("alias") => Kind::Alias(name),
        Some((section, _)) if ["include", "includeif"].contains(&section.to_ascii_lowercase().as_str()) => Kind::File,
        _ => Kind::Other,
    }
}

/// The text of the alias that `git config` with the words `rest` writes for later calls.
fn defined_for_later(rest: &[Word]) -> Option<&Word> {
    let reads = |word: &Word| {
        let text = word.text();
        ["--get", "--unset", "--list", "--remove-section"]
            .iter()
            .any(|option| text.starts_with(option))
    };
    let at = rest
        .iter()
        .position(|word| matches!(kind(&word.text()), Kind::Alias(_)))?;
    let before = &rest[..at];
    let asks = before
        .first()
        .is_some_and(|word| ["get", "unset", "list"].contains(&word.text().as_str()));
    if asks || before.iter().any(reads) {
        return None;
    }
    rest.get(at + 1)
}

/// Whether `word` assigns a variable git takes settings from, and an alias may be among them.
fn configures_by_environment(word: &Word) -> bool {
    let text = word.text();
    let Some((name, value)) = text.split_once('=') else {
        return false;
    };
    let name = name.trim_end_matches('+');
    let unseen = word.expands() || word.has_braces();
    match name {
        "GIT_CONFIG_PARAMETERS" => {
            let value = value.to_ascii_lowercase();
            unseen || value.contains("alias.") || value.contains("include")
        }
        "GIT_CONFIG_GLOBAL" | "GIT_CONFIG_SYSTEM" => !matches!(value, "" | "/dev/null"),
        _ => name.starts_with("GIT_CONFIG_KEY_") && (unseen || !matches!(kind(value), Kind::Other)),
    }
}
