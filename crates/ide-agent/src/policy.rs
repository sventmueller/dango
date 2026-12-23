//! Which calls run on their own, which ask the user first and which are refused (E27, E19): by the thread's profile
//! and approval mode, the rules the user stored for the project, and the sandbox. Destructive git commands and commands
//! that could not be understood always ask, whatever the mode or the rules; a few commands are refused whatever anyone allowed (E358); a command that
//! asks for more than the sandbox gives always asks (E359).

mod forbidden;
mod widen;

pub use forbidden::Forbidden;
pub(crate) use forbidden::{Places, forbidden};
use ide_core::unknown::{readable, readable_value};
pub use ide_thread::shell::Destructive;
use ide_thread::shell::syntax::Word;
use ide_thread::shell::{AlwaysAsk, Reading, Step};
use serde::{Deserialize, Deserializer, Serialize};
pub use widen::{Grant, Widen};

/// Which tools the model is offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    /// Tools that read: files, search, diagnostics, the web. "Nur fragen".
    Ask,
    /// Also editing files and running commands. "Schreiben".
    Write,
}

/// How much runs without asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Approval {
    /// Everything but reading in the project asks; new threads start here.
    Manual,
    /// Edits in the project run on their own; commands and web requests ask.
    Edits,
    /// Everything runs on their own, except destructive git commands, commands that could not be understood and language
    /// server commands.
    All,
}

/// A permission the user stored for a project.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Rule {
    /// Commands that start with these words, each part of a chained command alike.
    Command {
        /// The words, such as `cargo test`.
        prefix: String,
    },
    /// Edits and writes in the project.
    Edits,
    /// Web requests to this host.
    Fetch {
        /// The host, such as `docs.rs`.
        host: String,
    },
}

/// What a call does, as far as the decision needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Action {
    /// Reads at a path; `inside` when it lies in the project or an allowed folder.
    Read {
        /// The path as the user reads it.
        path: String,
        /// Whether it lies in the project or an allowed folder.
        inside: bool,
    },
    Write {
        /// The path as the user reads it.
        path: String,
        /// Whether it lies in the project or an allowed folder.
        inside: bool,
    },
    Command(String),
    /// Runs a command line with more rights than the sandbox gives.
    Widened {
        command: String,
        widen: Widen,
    },
    /// Runs a command line whose only destructive git discards the work of a checkpointed workspace, which the
    /// checkpoint brings back (E173, C47).
    Discard(String),
    Fetch {
        host: String,
    },
    /// Applies a language server's code action whose server command may change anything the server reaches: it asks
    /// even where edits run on their own, and no stored rule covers it.
    ServerCommand {
        command: String,
        /// The file the action is for, as the user reads it.
        path: String,
        /// Whether it lies in the project or an allowed folder.
        inside: bool,
    },
    /// Changes nothing outside the thread, such as the to-do list.
    Internal,
}

/// What happens to a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Verdict {
    Allow,
    /// The user decides first.
    Ask {
        /// The rule the user may store instead of answering each time; none for calls that always ask.
        rule: Option<Rule>,
        /// Why it asks, beyond the call itself.
        reason: Option<Reason>,
        /// The path outside the project that made it ask.
        blocked_path: Option<String>,
        /// Whether no answer may be preselected as allowing.
        risky: bool,
        /// The rights beyond the sandbox the call asks for, which the user may grant for the thread unless a `reason`
        /// asks as well.
        widen: Option<Widen>,
    },
    Deny(Refusal),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// The thread may only read.
    ReadOnly,
    /// The thread's sandbox has no network.
    NoNetwork,
    /// The path lies outside the project and the folders the thread's sandbox allows.
    OutsideSandbox(String),
    /// The command is refused whatever the approvals say (E358).
    Forbidden(Forbidden),
    /// A work order's sandbox gives no more than it has.
    NoWidening,
    /// The path lies in a git folder, which the agent's tools never write (E357).
    GitFolder(String),
    /// The path holds credentials or keys, which the agent's tools never read (E357).
    Secret(String),
}

impl Refusal {
    /// What the model reads.
    pub(crate) fn for_model(&self) -> String {
        match self {
            Refusal::ReadOnly => "this thread may only read".into(),
            Refusal::NoNetwork => "the thread's sandbox has no network".into(),
            Refusal::OutsideSandbox(path) => {
                format!("{path} lies outside the project and the folders the thread's sandbox allows")
            }
            Refusal::Forbidden(why) => why.for_model(),
            Refusal::NoWidening => {
                "a work order's sandbox gets no network and no further folders; run the command without network and \
                 write_paths"
                    .into()
            }
            Refusal::GitFolder(path) => {
                format!("{path} lies in a git folder, which the agent's tools never write; the user commits")
            }
            Refusal::Secret(path) => format!("{path} holds credentials or keys, which the agent's tools never read"),
        }
    }
}

/// Why a call asks, beyond the call itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Outside,
    /// The command destroys work that git cannot bring back.
    Destructive(Destructive),
    /// The command could not be understood, so nobody knows what it runs.
    NotUnderstood,
}

impl From<AlwaysAsk> for Reason {
    fn from(why: AlwaysAsk) -> Reason {
        match why {
            AlwaysAsk::Destructive(why) => Reason::Destructive(why),
            AlwaysAsk::NotUnderstood => Reason::NotUnderstood,
        }
    }
}

/// Reads a profile; one this version does not know gives the fewest rights.
fn known_profile<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Profile, D::Error> {
    readable_value(deserializer).map(|profile| profile.unwrap_or(Profile::Ask))
}

/// Reads an approval mode; one this version does not know asks the most.
fn known_approval<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Approval, D::Error> {
    readable_value(deserializer).map(|approval| approval.unwrap_or(Approval::Manual))
}

/// The thread's settings that decide.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    #[serde(deserialize_with = "known_profile")]
    pub profile: Profile,
    #[serde(deserialize_with = "known_approval")]
    pub approval: Approval,
    /// Whether the thread's sandbox is on: no paths beyond the project and the allowed folders, no network.
    pub sandbox: bool,
    /// The rules stored for the project.
    #[serde(deserialize_with = "readable")]
    pub rules: Vec<Rule>,
    /// Whether the thread works on a Software Factory order, whose sandbox is never widened.
    #[serde(default)]
    pub order: bool,
    /// The rights beyond the sandbox the user granted for this thread; they end with it (E359).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grants: Vec<Grant>,
}

impl Policy {
    /// The policy of a work order's session (docs/phase-13.md, E173): the sandbox on, so what lies outside the
    /// project and its allowed folders and the network are refused, and everything else runs without asking but
    /// destructive git commands; a builder writes, a reader gets the tools of "Nur fragen". No stored rule applies.
    pub fn order(builds: bool) -> Policy {
        Policy {
            profile: if builds { Profile::Write } else { Profile::Ask },
            approval: Approval::All,
            sandbox: true,
            rules: Vec::new(),
            order: true,
            grants: Vec::new(),
        }
    }

    /// What happens to a call that does `action` in the project and home folder of `places`: the commands refused
    /// for good first, before any approval, stored rule or grant is looked at.
    pub(crate) fn verdict(&self, action: &Action, places: &Places) -> Verdict {
        let command = match action {
            Action::Command(command) | Action::Discard(command) | Action::Widened { command, .. } => command,
            _ => return self.decide(action),
        };
        match forbidden(command, places) {
            Some(why) => Verdict::Deny(Refusal::Forbidden(why)),
            None => self.decide(action),
        }
    }

    /// What happens to a call that does `action`, by the approvals alone.
    pub(crate) fn decide(&self, action: &Action) -> Verdict {
        match action {
            Action::Internal => Verdict::Allow,
            Action::Read { inside: true, .. } => Verdict::Allow,
            Action::Read { path, inside: false } => self.outside(path, None),
            Action::Write { path, inside } => {
                if self.profile == Profile::Ask {
                    return Verdict::Deny(Refusal::ReadOnly);
                }
                if !inside {
                    return self.outside(path, None);
                }
                if self.approval != Approval::Manual || self.rules.contains(&Rule::Edits) {
                    Verdict::Allow
                } else {
                    ask(Some(Rule::Edits), None, None, false)
                }
            }
            Action::ServerCommand { path, inside, .. } => {
                if self.profile == Profile::Ask {
                    return Verdict::Deny(Refusal::ReadOnly);
                }
                if !inside {
                    return self.outside(path, None);
                }
                // The server command asks in every mode, as no approval of edits covers what it does (E361).
                ask(None, None, None, false)
            }
            Action::Command(command) => self.command(command),
            Action::Widened { command, widen } => self.widened(command, widen),
            Action::Discard(command) => self.discard(command),
            Action::Fetch { host } => {
                if self.sandbox {
                    return Verdict::Deny(Refusal::NoNetwork);
                }
                let stored = self.rules.contains(&Rule::Fetch { host: host.clone() });
                if self.approval == Approval::All || stored {
                    Verdict::Allow
                } else {
                    ask(Some(Rule::Fetch { host: host.clone() }), None, None, false)
                }
            }
        }
    }

    fn outside(&self, path: &str, rule: Option<Rule>) -> Verdict {
        if self.sandbox {
            return Verdict::Deny(Refusal::OutsideSandbox(path.to_string()));
        }
        if self.approval == Approval::All {
            return Verdict::Allow;
        }
        ask(rule, Some(Reason::Outside), Some(path.to_string()), false)
    }

    fn command(&self, command: &str) -> Verdict {
        if self.profile == Profile::Ask {
            return Verdict::Deny(Refusal::ReadOnly);
        }
        let reading = Reading::of(command);
        match reading.always_asks() {
            Some(why) => ask(None, Some(why.into()), None, true),
            None => self.harmless(&reading),
        }
    }

    /// A command that asks for more than the sandbox gives: refused in an order, judged as any command where the
    /// sandbox is off or the thread's grants cover it, otherwise a question that no mode or stored rule answers.
    fn widened(&self, command: &str, widen: &Widen) -> Verdict {
        if self.profile == Profile::Ask {
            return Verdict::Deny(Refusal::ReadOnly);
        }
        if self.order {
            return Verdict::Deny(Refusal::NoWidening);
        }
        if !self.sandbox || widen.grant.within(&self.grants) {
            return self.command(command);
        }
        let always = Reading::of(command).always_asks();
        Verdict::Ask {
            rule: None,
            reason: always.map(Reason::from),
            blocked_path: None,
            risky: always.is_some(),
            widen: Some(widen.clone()),
        }
    }

    /// A command that discards only the checkpointed workspace's own work: it runs where everything runs on its own,
    /// as in a work order; elsewhere it asks as any destructive command does.
    fn discard(&self, command: &str) -> Verdict {
        if self.profile == Profile::Ask {
            return Verdict::Deny(Refusal::ReadOnly);
        }
        if self.approval == Approval::All {
            return Verdict::Allow;
        }
        self.command(command)
    }

    /// A command that is understood and destroys nothing git cannot bring back.
    fn harmless(&self, reading: &Reading) -> Verdict {
        if self.approval == Approval::All {
            return Verdict::Allow;
        }
        let prefixes: Vec<&str> = self
            .rules
            .iter()
            .filter_map(|rule| match rule {
                Rule::Command { prefix } => Some(prefix.as_str()),
                _ => None,
            })
            .collect();
        let mut calls = reading.calls().filter(|call| !call.nested).peekable();
        let covered = reading.is_known()
            && calls.peek().is_some()
            && calls.all(|call| {
                // An assignment such as `PATH=…` may change which program the words name.
                call.assignments.is_empty() && prefixes.iter().any(|prefix| starts_with_words(&call.words, prefix))
            });
        if covered {
            Verdict::Allow
        } else {
            ask(suggested_rule(reading), None, None, false)
        }
    }
}

/// Whether every destructive part of `command` is a `git reset --hard` or `git clean` of the folder it runs in: git
/// named directly, not through a shell or `eval`, pointed at no other repository or tree, and no part changing the
/// folder, or what `git` means, first. False when nothing in it is destructive.
pub(crate) fn discards_only_own_work(command: &str) -> bool {
    let reading = Reading::of(command);
    if !reading.is_known() || reading.steps().contains(&Step::Function) {
        return false;
    }
    let mut found = false;
    for call in reading.calls() {
        let words = call.texts();
        let program = words
            .iter()
            .find(|word| !matches!(word.as_str(), "command" | "builtin"))
            .map(String::as_str);
        if matches!(program, Some("cd" | "pushd")) {
            return false;
        }
        let assigned: Vec<String> = call.assignments.iter().map(Word::text).collect();
        match call.destructive() {
            // Exported or set here, these point every later git at another repository.
            None if assigned.iter().chain(&words).any(|word| places_git(word)) => return false,
            None => {}
            Some(Destructive::ResetHard | Destructive::Clean)
                if !call.nested && !assigned.iter().chain(&words).any(|word| elsewhere(word)) =>
            {
                found = true;
            }
            Some(_) => return false,
        }
    }
    found
}

/// Whether `word` points git at another repository or tree, or hands the command to a shell.
fn elsewhere(word: &str) -> bool {
    let name = word.rsplit('/').next().unwrap_or(word);
    matches!(
        name,
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" | "eval" | "env" | "xargs"
    ) || word == "-C"
        || word.to_ascii_lowercase().contains("core.worktree")
        || word.starts_with("--git-dir")
        || word.starts_with("--work-tree")
        || places_git(word)
}

/// Whether `word` assigns a variable that points git at another repository or tree.
fn places_git(word: &str) -> bool {
    ["GIT_DIR=", "GIT_WORK_TREE=", "GIT_COMMON_DIR="]
        .iter()
        .any(|prefix| word.starts_with(prefix))
}

fn ask(rule: Option<Rule>, reason: Option<Reason>, blocked_path: Option<String>, risky: bool) -> Verdict {
    Verdict::Ask {
        rule,
        reason,
        blocked_path,
        risky,
        widen: None,
    }
}

/// The rule to offer for the command `reading`, if it is a single one whose program is known: the program and, where the
/// next word is a subcommand, that word too.
fn suggested_rule(reading: &Reading) -> Option<Rule> {
    let mut calls = reading.calls().filter(|call| !call.nested);
    let (Some(call), None, true) = (calls.next(), calls.next(), reading.is_known()) else {
        return None;
    };
    let mut words = call.words.iter().map(Word::value);
    // A stored prefix is split at blanks, so it cannot name a program with one.
    let program = words.next()??;
    if program.is_empty() || program.contains(char::is_whitespace) {
        return None;
    }
    let prefix = match words.next().flatten() {
        Some(sub)
            if sub.starts_with(|c: char| c.is_ascii_alphabetic())
                && !sub.contains('/')
                && !sub.contains(char::is_whitespace) =>
        {
            format!("{program} {sub}")
        }
        _ => program,
    };
    Some(Rule::Command { prefix })
}

fn starts_with_words(words: &[Word], prefix: &str) -> bool {
    let prefix: Vec<&str> = prefix.split_whitespace().collect();
    !prefix.is_empty()
        && words.len() >= prefix.len()
        && words
            .iter()
            .zip(&prefix)
            .all(|(word, wanted)| word.value().as_deref() == Some(*wanted))
}

#[cfg(test)]
mod tests;
