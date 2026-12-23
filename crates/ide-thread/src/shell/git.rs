//! The git commands that destroy work git cannot bring back (E27).

mod alias;

use super::Destructive;
use super::options::Grammar;
use super::syntax::Word;
pub(super) use alias::{Alias, alias};

/// How many words named `git` of one command are each read as the start of a git call, such as the second in
/// `sudo -u git git reset --hard`.
const MAX_GIT_WORDS: usize = 16;

/// The options git takes before its subcommand with their value as the next word. Git compares these whole: it neither
/// takes them shortened nor several in one word.
const GIT_OPTIONS_WITH_VALUE: [&str; 9] = [
    "-C",
    "-c",
    "--git-dir",
    "--work-tree",
    "--namespace",
    "--config-env",
    "--attr-source",
    "--shallow-file",
    "--super-prefix",
];

/// The options that make git answer about itself, whatever follows.
const GIT_ANSWERS: [&str; 4] = ["-h", "--help", "-v", "--version"];

const PUSH: Grammar = Grammar {
    flags: &[
        "-v --verbose",
        "-q --quiet",
        "--all --branches",
        "--mirror",
        "-d --delete",
        "--tags",
        "-n --dry-run",
        "--porcelain",
        "-f --force",
        "--force-if-includes",
        "--thin",
        "-u --set-upstream",
        "--progress",
        "--prune",
        "--verify",
        "--follow-tags",
        "--atomic",
        "-4 --ipv4",
        "-6 --ipv6",
    ],
    attached: &["--force-with-lease", "--signed"],
    valued: &[
        "--repo",
        "--recurse-submodules",
        "--receive-pack --exec",
        "-o --push-option",
    ],
    negates: true,
};

const RESET: Grammar = Grammar {
    flags: &[
        "-q --quiet",
        "--refresh",
        "--mixed",
        "--soft",
        "--hard",
        "--merge",
        "--keep",
        "-p --patch",
        "--auto-advance",
        "-N --intent-to-add",
        "--pathspec-file-nul",
    ],
    attached: &["--recurse-submodules"],
    valued: &["-U --unified", "--inter-hunk-context", "--pathspec-from-file"],
    negates: true,
};

const CLEAN: Grammar = Grammar {
    flags: &[
        "-q --quiet",
        "-n --dry-run",
        "-f --force",
        "-i --interactive",
        "-d",
        "-x",
        "-X",
    ],
    attached: &[],
    valued: &["-e --exclude"],
    negates: true,
};

/// The options of `git stash` with or without its subcommand `push`, and those of the subcommands beside them.
const STASH: Grammar = Grammar {
    flags: &[
        "-p --patch",
        "-S --staged",
        "-k --keep-index",
        "-q --quiet",
        "-u --include-untracked",
        "--only-untracked",
        "-a --all",
        "--index",
        "--auto-advance",
        "--pathspec-file-nul",
    ],
    attached: &[],
    valued: &[
        "-m --message",
        "-U --unified",
        "--inter-hunk-context",
        "--pathspec-from-file",
    ],
    negates: true,
};

/// How a command with these words destroys work, if a git call stands anywhere in them, such as behind `xargs`.
pub(super) fn destructive_part(words: &[Word]) -> Option<Destructive> {
    words
        .iter()
        .enumerate()
        .filter(|(_, word)| is_git(word))
        // Each candidate reads the words after it, so a line of nothing but `git` would cost the square of its length.
        .take(MAX_GIT_WORDS)
        .find_map(|(at, _)| destructive_call(&words[at + 1..]))
}

fn is_git(word: &Word) -> bool {
    let text = word.text();
    text == "git" || text.ends_with("/git")
}

/// Where the subcommand stands in the words after `git`, if they run one.
fn subcommand(words: &[Word]) -> Option<usize> {
    let mut at = 0;
    loop {
        let text = words.get(at)?.text();
        if GIT_ANSWERS.contains(&text.as_str()) {
            return None;
        }
        if !text.starts_with('-') {
            return Some(at);
        }
        at += if GIT_OPTIONS_WITH_VALUE.contains(&text.as_str()) {
            2
        } else {
            1
        };
    }
}

/// Whether the global options `options` set `clean.requireForce`, without which `git clean` deletes with no `--force`.
fn lifts_force(options: &[Word]) -> bool {
    options.iter().any(|word| {
        let text = word.text().to_ascii_lowercase();
        text.contains("clean.requireforce") && !text.ends_with("=true")
    })
}

/// How the git command with the words after `git` destroys work, if it does.
fn destructive_call(words: &[Word]) -> Option<Destructive> {
    let at = subcommand(words)?;
    let rest = &words[at + 1..];
    match words[at].text().as_str() {
        "push" => {
            let arguments = PUSH.arguments(rest);
            let forced = ["--force", "--force-with-lease", "--force-if-includes", "--mirror"]
                .iter()
                .any(|name| arguments.sets(name));
            let forces = |operand: &&Word| {
                let refspec = operand.text();
                refspec.starts_with('+') && refspec.len() > 1
            };
            (forced || arguments.operands.iter().any(forces)).then_some(Destructive::ForcePush)
        }
        "reset" => RESET.arguments(rest).names("--hard").then_some(Destructive::ResetHard),
        "clean" => {
            let arguments = CLEAN.arguments(rest);
            let only_shows = arguments.certain && arguments.sets("--dry-run");
            let deletes = arguments.sets("--force") || lifts_force(&words[..at]);
            (deletes && !only_shows).then_some(Destructive::Clean)
        }
        "stash" => match STASH.arguments(rest).subcommand?.text().as_str() {
            "drop" => Some(Destructive::StashDrop),
            "clear" => Some(Destructive::StashClear),
            _ => None,
        },
        _ => None,
    }
}

/// Whether the subcommand of a git call with the words `args` is known without running anything.
pub(super) fn is_named(args: &[Word]) -> bool {
    let at = subcommand(args);
    if args[..at.unwrap_or(args.len())].iter().any(Word::has_braces) {
        return false;
    }
    let Some(at) = at else { return true };
    let rest = &args[at + 1..];
    match args[at].value().as_deref() {
        None => false,
        Some("stash") => (STASH.arguments(rest).subcommand).is_none_or(|word| word.value().is_some()),
        // Braces may hold the option that makes the command destructive.
        Some("push" | "reset" | "clean") => !rest.iter().any(Word::has_braces),
        Some(_) => true,
    }
}

#[cfg(test)]
mod tests;
