//! What a failed command's output suggests to run instead (E348): `git push` without an upstream branch, git's
//! most similar command, a port another program holds, and the "did you mean" of npm and cargo. The suggestion is
//! only ever typed for the user, never run.

/// How many lines at the end of the output are read for a suggestion.
const MOST_LINES: usize = 200;

/// What the output of a failed command suggests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fix {
    /// A command to type in place of the one that failed.
    Command(String),
    /// The command could not listen on this port, as another program holds it.
    Port(u16),
}

/// What `output`, printed by `command` before it failed, suggests; none for output none of the cases fits.
pub fn fix(command: &str, output: &str) -> Option<Fix> {
    let lines: Vec<&str> = output.lines().map(|line| line.trim_end_matches('\r')).collect();
    let lines = &lines[lines.len().saturating_sub(MOST_LINES)..];
    let fix = upstream(lines)
        .or_else(|| similar_git(command, lines))
        .or_else(|| did_you_mean(command, lines))
        .map(Fix::Command)
        .or_else(|| port(lines).map(Fix::Port))?;
    match &fix {
        Fix::Command(text) if text.trim() == command.trim() || !typeable(text) => None,
        _ => Some(fix),
    }
}

/// Whether `text` is one line without control characters, which typing it cannot run or turn into keys.
pub fn typeable(text: &str) -> bool {
    !text.trim().is_empty() && !text.chars().any(char::is_control)
}

/// `git push --set-upstream origin topic`, which git prints for a branch without an upstream; only in that shape,
/// with a remote and a branch of the characters a ref name usually has, as the output may come from anywhere.
fn upstream(lines: &[&str]) -> Option<String> {
    if !lines.iter().any(|line| line.contains("has no upstream branch")) {
        return None;
    }
    lines.iter().find_map(|line| {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            ["git", "push", flag @ ("--set-upstream" | "-u"), remote, branch]
                if ref_name(remote) && ref_name(branch) =>
            {
                Some(format!("git push {flag} {remote} {branch}"))
            }
            _ => None,
        }
    })
}

/// Whether `word` is a plain remote or branch name: letters, digits and `._/-`, not starting with a dash.
fn ref_name(word: &str) -> bool {
    !word.starts_with('-') && word.chars().all(|c| c.is_ascii_alphanumeric() || "._/-".contains(c))
}

/// `git: 'stauts' is not a git command`, followed by `The most similar command is` and `status`.
fn similar_git(command: &str, lines: &[&str]) -> Option<String> {
    let wrong = lines.iter().find_map(|line| {
        let rest = line.trim().strip_prefix("git: '")?;
        let (word, rest) = rest.split_once('\'')?;
        rest.starts_with(" is not a git command").then_some(word)
    })?;
    let at = lines
        .iter()
        .position(|line| line.trim().starts_with("The most similar command"))?;
    let right = first_word_after(lines, at)?;
    replace_word(command, wrong, right)
}

/// npm's `Did you mean this?` and cargo's `Did you mean `build`?` or `a command with a similar name exists`.
fn did_you_mean(command: &str, lines: &[&str]) -> Option<String> {
    for (at, line) in lines.iter().enumerate() {
        let text = without_npm_prefix(line.trim());
        if let Some(right) = backticked_after(text, "Did you mean `")
            .or_else(|| backticked_after(text, "a command with a similar name exists: `"))
        {
            return replace_word(command, cargo_wrong(lines)?, right);
        }
        if text.starts_with("Did you mean this?") || text.starts_with("Did you mean one of these?") {
            let next = lines[at + 1..]
                .iter()
                .map(|line| without_npm_prefix(line.trim()))
                .find(|line| !line.is_empty())?;
            let suggested = next.split(" # ").next().unwrap_or(next).trim();
            let suggested = suggested.strip_prefix("npm ").unwrap_or(suggested);
            let right = suggested.split_whitespace().next()?;
            return replace_word(command, npm_wrong(lines)?, right);
        }
    }
    None
}

fn without_npm_prefix(line: &str) -> &str {
    line.strip_prefix("npm error")
        .or_else(|| line.strip_prefix("npm ERR!"))
        .map_or(line, str::trim)
}

/// The word in `` error: no such command: `biuld` ``.
fn cargo_wrong<'a>(lines: &[&'a str]) -> Option<&'a str> {
    lines
        .iter()
        .find_map(|line| backticked_after(line.trim(), "error: no such command: `"))
}

/// The word in `Unknown command: "isntall"`.
fn npm_wrong<'a>(lines: &[&'a str]) -> Option<&'a str> {
    lines.iter().find_map(|line| {
        let (_, rest) = line.split_once("Unknown command: \"")?;
        rest.split_once('"').map(|(word, _)| word)
    })
}

fn backticked_after<'a>(text: &'a str, before: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(before)?;
    rest.split_once('`')
        .map(|(word, _)| word)
        .filter(|word| !word.is_empty())
}

/// The first word on the first line with text after line `at`.
fn first_word_after<'a>(lines: &[&'a str], at: usize) -> Option<&'a str> {
    lines[at + 1..]
        .iter()
        .find(|line| !line.trim().is_empty())?
        .split_whitespace()
        .next()
}

/// `command` with its first word `wrong` after the program's name replaced by `right`, the rest as it was typed.
fn replace_word(command: &str, wrong: &str, right: &str) -> Option<String> {
    if wrong.is_empty() || right.is_empty() || right.contains(char::is_whitespace) {
        return None;
    }
    let range = words_of(command)
        .skip(1)
        .find(|(_, word)| *word == wrong)
        .map(|(at, word)| at..at + word.len())?;
    let mut out = command.to_string();
    out.replace_range(range, right);
    Some(out)
}

/// The words of `text` that whitespace separates, each with the byte it starts at.
fn words_of(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split(char::is_whitespace)
        .filter(|word| !word.is_empty())
        .map(move |word| (word.as_ptr() as usize - text.as_ptr() as usize, word))
}

/// The port in `EADDRINUSE: address already in use :::3000`, `listen tcp :8080: bind: address already in use` or
/// `Port 5173 is already in use`.
fn port(lines: &[&str]) -> Option<u16> {
    lines.iter().rev().find_map(|line| {
        let lower = line.to_ascii_lowercase();
        if !(lower.contains("eaddrinuse") || lower.contains("already in use")) {
            return None;
        }
        port_in(&lower)
    })
}

fn port_in(line: &str) -> Option<u16> {
    let after_word = line
        .match_indices("port ")
        .find_map(|(at, word)| leading_port(&line[at + word.len()..]));
    after_word.or_else(|| {
        line.match_indices(':')
            .filter_map(|(at, _)| leading_port(&line[at + 1..]))
            .next_back()
    })
}

fn leading_port(text: &str) -> Option<u16> {
    let digits = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    let port: u16 = text
        .get(..digits)
        .filter(|d| (1..=5).contains(&d.len()))?
        .parse()
        .ok()?;
    (port > 0).then_some(port)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(text: &str) -> Option<Fix> {
        Some(Fix::Command(text.into()))
    }

    #[test]
    fn a_push_without_upstream_suggests_the_push_git_names() {
        let output = "fatal: The current branch topic has no upstream branch.\nTo push the current branch and set the \
                      remote as upstream, use\n\n    git push --set-upstream origin topic\n";
        assert_eq!(fix("git push", output), command("git push --set-upstream origin topic"));
    }

    #[test]
    fn git_s_most_similar_command_replaces_the_mistyped_one() {
        let output = "git: 'stauts' is not a git command. See 'git --help'.\n\nThe most similar command is\n\tstatus\n";
        assert_eq!(fix("git stauts -s", output), command("git status -s"));
    }

    #[test]
    fn npm_and_cargo_say_what_they_meant() {
        let npm = "npm error Unknown command: \"isntall\"\nnpm error\nnpm error Did you mean this?\nnpm error   npm \
                   install # Install a package\n";
        assert_eq!(fix("npm isntall left-pad", npm), command("npm install left-pad"));
        let old_npm = "Unknown command: \"tset\"\n\nDid you mean this?\n    test\n";
        assert_eq!(fix("npm tset", old_npm), command("npm test"));
        let cargo = "error: no such command: `biuld`\n\n\tDid you mean `build`?\n";
        assert_eq!(fix("cargo biuld --release", cargo), command("cargo build --release"));
        let newer = "error: no such command: `tets`\n\nhelp: a command with a similar name exists: `test`\n";
        assert_eq!(fix("cargo tets", newer), command("cargo test"));
    }

    #[test]
    fn a_port_in_use_is_found_in_the_common_messages() {
        let node = "Error: listen EADDRINUSE: address already in use :::3000\n    at Server.listen";
        assert_eq!(fix("npm start", node), Some(Fix::Port(3000)));
        let go = "listen tcp 127.0.0.1:8080: bind: address already in use";
        assert_eq!(fix("go run .", go), Some(Fix::Port(8080)));
        let vite = "Error: Port 5173 is already in use";
        assert_eq!(fix("vite --strictPort", vite), Some(Fix::Port(5173)));
        assert_eq!(fix("cargo run", "Address already in use (os error 48)"), None);
    }

    #[test]
    fn a_replaced_word_keeps_the_rest_of_the_line_as_typed() {
        let output = "git: 'stauts' is not a git command.\n\nThe most similar command is\n\tstatus\n";
        assert_eq!(
            fix("git  stauts -m 'two  spaces'", output),
            command("git  status -m 'two  spaces'")
        );
    }

    #[test]
    fn only_a_plain_push_with_upstream_is_taken_from_the_output() {
        let with = |line: &str| format!("fatal: The current branch topic has no upstream branch.\n\n    {line}\n");
        assert_eq!(
            fix("git push", &with("git push -u origin feature/a-1")),
            command("git push -u origin feature/a-1")
        );
        assert_eq!(
            fix("git push", &with("git push --set-upstream origin topic; rm -rf ~")),
            None
        );
        assert_eq!(fix("git push", &with("git push --set-upstream origin $(id)")), None);
        assert_eq!(fix("git push", &with("git push --set-upstream origin --force")), None);
    }

    #[test]
    fn a_suggestion_that_would_press_keys_or_repeat_the_command_is_none() {
        let output = "git: 'x' is not a git command\nThe most similar command is\n\tx\n";
        assert_eq!(fix("git x", output), None);
        assert!(!typeable("git status\nrm -rf ~"));
        assert!(!typeable("git status\u{1b}[A"));
        assert!(typeable("git status -s"));
        assert_eq!(fix("ls", "ls: x: No such file or directory"), None);
    }
}
