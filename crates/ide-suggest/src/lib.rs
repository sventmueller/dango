//! Command suggestions (E8, F88, F93, F94, F210), all on this Mac. The instant stage answers within the 2 ms a key may
//! take, from memory alone: every command the shell ran with its folder, branch, the command before it and its exit
//! code, kept in SQLite (A5) and in memory, ranked by how often and how lately a command ran, more so in the same
//! folder and branch and after the same command; the subcommands, options and values of the bundled Fig specs; and
//! the folder and file names the delayed stage listed. The delayed stage works in a pool with a time limit: specs not
//! parsed yet, folders not listed yet or changed since, dynamic sources such as git branches, scripts, targets, hosts
//! and containers, and the next command from a typo, a missing program or the project's state.

mod complete;
mod delayed;
mod disk;
mod files;
mod folders;
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzzing;
mod highlight;
mod history;
mod installed;
mod next_command;
mod paths;
mod programs;
mod rank;
mod rules;
mod run;
mod sources;
mod spec;
mod words;

pub use complete::{Candidate, Completion, Kind, Wanted, complete};
pub use delayed::{TIME_LIMIT, cancel, complete_later, complete_with_sources, next_later};
pub use disk::touches as disk_touches;
pub use files::ssh_hosts;
pub use highlight::{Highlight, MOST_NAME_BYTES, MOST_NAMES, Part, Runnable, Span, highlight};
pub use history::History;
pub use next_command::{Next, Reason, next_without_input};
pub use paths::complete_path;
pub use programs::{Programs, install_programs};
pub use rank::Context;
pub use run::Entry;
pub use spec::{Arg, Opt, SPECS_FILE, Spec, Suggestion, use_specs};

/// Parses the spec of `command` ahead, as the field does on a pool thread once the first word is typed, so that the
/// instant stage finds it parsed.
pub fn warm_spec(command: &str) {
    use ide_core::LockRepairing;
    const LOADED: &str = "the specs being parsed ahead";
    static LOADING: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    if spec::cached(command).is_some() || !spec::exists(command) {
        return;
    }
    let mut loading = LOADING.lock_or_reset(LOADED);
    if loading.iter().any(|name| name == command) {
        return;
    }
    loading.push(command.to_string());
    drop(loading);
    let command = command.to_string();
    let spawned = std::thread::Builder::new().name("suggest-spec".into()).spawn({
        let command = command.clone();
        move || {
            spec::load(&command);
            LOADING.lock_or_reset(LOADED).retain(|name| *name != command);
        }
    });
    if let Err(error) = spawned {
        LOADING.lock_or_reset(LOADED).retain(|name| *name != command);
        ide_core::diag::report("loading a completion spec", error);
    }
}
