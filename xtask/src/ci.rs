//! `cargo xtask ci`, the run that seals (docs/development.md, "CI and deploy"): the formatter, the fingerprint of the
//! working tree, then every stage of `STAGES`, also after one failed, so one run names every failure. A stage that passed
//! for what it covers is skipped in later runs until that changes. Only content that did not change during the run is
//! sealed.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use crate::coverage::minutes;
use crate::seal::{Content, Git, Seal, fingerprint, mint};
use crate::*;

/// What a stage's result depends on.
enum Covers {
    /// Something outside the content, so it runs every time.
    Outside,
    Everything,
    /// These crates with all they depend on, and `COMMON`.
    Crates(&'static [&'static str]),
}

struct Stage {
    name: &'static str,
    command: &'static [&'static str],
    covers: Covers,
    /// Captures windows, which a locked screen does not allow.
    screen: bool,
}

const STAGES: &[Stage] = &[
    Stage {
        name: "advisories",
        command: &["cargo", "deny", "--locked", "check", "advisories"],
        covers: Covers::Outside,
        screen: false,
    },
    Stage {
        name: "check",
        command: &["make", "check", "ALL=1"],
        covers: Covers::Everything,
        screen: false,
    },
    Stage {
        name: "compat",
        command: &["cargo", "xtask", "compat"],
        covers: Covers::Crates(&["ide-server"]),
        screen: false,
    },
    Stage {
        name: "linux",
        command: &["cargo", "xtask", "linux-server"],
        covers: Covers::Crates(&["ide-server"]),
        screen: false,
    },
    Stage {
        name: "iphone",
        command: &["cargo", "xtask", "companion", "--starts"],
        covers: Covers::Crates(&["ide-companion-ios"]),
        screen: false,
    },
    Stage {
        name: "selftest",
        command: &["cargo", "xtask", "selftest", "--offline", "--except", "inlay-repo"],
        covers: Covers::Everything,
        screen: true,
    },
];

/// What every stage that covers only some crates depends on as well.
const COMMON: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    ".cargo",
    ".siblings",
    "resources",
    "xtask",
];

const LOCKED: &str = "the screen is locked, and the window self-tests cannot capture their windows then; unlock the \
                      Mac and run again, which runs only what is missing";

/// What runs each stage: `caffeinate` keeps the display awake, since the screen locks when it sleeps.
const AWAKE: &[&str] = &["caffeinate", "-di"];

/// The folders of the crates named and of all they depend on, from the workspace root.
type Folders<'a> = &'a dyn Fn(&[&str]) -> Result<Vec<String>, String>;

/// What a run takes from this Mac beside the repository.
struct Here<'a> {
    /// The folder with one empty file per stage and content that passed.
    passed: &'a Path,
    folders: Folders<'a>,
}

pub(crate) fn ci(args: &[String]) -> Result<(), String> {
    flags(args, [])?;
    let here = Here {
        passed: &target_dir().join("ci-passed"),
        folders: &|names| affected::folders(&root(), names),
    };
    ci_in(&mut System, &Git::at(&root()), &here)
}

/// Whether `ioreg -n Root -d1 -a` says the login session's screen is locked.
fn screen_locked(plist: &str) -> bool {
    plist
        .split_once("<key>CGSSessionScreenIsLocked</key>")
        .is_some_and(|(_, rest)| rest.trim_start().starts_with("<true/>"))
}

/// Whether the login session's screen is locked now; false where `ioreg` cannot tell.
pub(crate) fn locked_now() -> bool {
    locked(&mut System).unwrap_or(false)
}

fn locked(sh: &mut dyn Shell) -> Result<bool, String> {
    let session = sh.stdout(Command::new("ioreg").args(["-n", "Root", "-d1", "-a"]))?;
    Ok(screen_locked(&session))
}

fn command(git: &Git, args: &[&str]) -> Command {
    let mut cmd = Command::new(args[0]);
    cmd.args(&args[1..]).current_dir(git.dir());
    cmd
}

/// The file that says `stage` passed for what it covers of the content `fp`; `None` where it runs every time.
fn mark(sh: &mut dyn Shell, git: &Git, here: &Here, stage: &Stage, fp: &str) -> Result<Option<PathBuf>, String> {
    let covered = match stage.covers {
        Covers::Outside => return Ok(None),
        Covers::Everything => fp.to_string(),
        Covers::Crates(names) => {
            let folders = (here.folders)(names)?;
            let mut args = vec!["ls-tree", fp, "--"];
            args.extend(COMMON);
            args.extend(folders.iter().map(String::as_str));
            let mut hasher = DefaultHasher::new();
            git.output(sh, &args)?.hash(&mut hasher);
            format!("{:016x}", hasher.finish())
        }
    };
    Ok(Some(here.passed.join(format!("{}-{covered}", stage.name))))
}

/// What the stages of a run came to.
#[derive(Default)]
struct Outcome {
    failed: Vec<String>,
    timings: Vec<(&'static str, Duration)>,
    /// A stage could not run as it needs an unlocked screen.
    blocked: bool,
}

fn ci_in(sh: &mut dyn Shell, git: &Git, here: &Here) -> Result<(), String> {
    let started = Instant::now();
    sh.run(&mut command(git, &["cargo", "fmt", "--all"]))?;
    let fp = fingerprint(sh, git, Content::WorkingTree)?;
    println!("ci: content {fp}");
    let mut outcome = Outcome::default();
    for stage in STAGES {
        run_stage(sh, git, here, stage, &fp, &mut outcome)?;
    }
    let mut took: Vec<String> = outcome
        .timings
        .iter()
        .map(|(stage, took)| format!("{stage} {}", minutes(*took)))
        .collect();
    took.push(format!("total {}", minutes(started.elapsed())));
    println!("ci: took {}", took.join(", "));
    if !outcome.failed.is_empty() {
        let seal = mint(sh, git, Seal::Red, &fp)?;
        return Err(format!("{}\nsealed red: {seal}", outcome.failed.join("\n")));
    }
    if outcome.blocked {
        return Err(format!("nothing sealed: {LOCKED}"));
    }
    // A red seal outweighs a green one, and what it stood for has passed by now.
    git.output(sh, &["update-ref", "-d", &Seal::Red.reference(&fp)])?;
    let seal = mint(sh, git, Seal::Green, &fp)?;
    println!("ci: sealed green: {seal}");
    Ok(())
}

/// Runs `stage` on the content `fp` unless it passed before, and notes in `outcome` how it ended; an error only where
/// the run cannot go on.
fn run_stage(
    sh: &mut dyn Shell,
    git: &Git,
    here: &Here,
    stage: &Stage,
    fp: &str,
    outcome: &mut Outcome,
) -> Result<(), String> {
    let name = stage.name;
    let mark = mark(sh, git, here, stage, fp)?;
    if mark.as_ref().is_some_and(|mark| mark.exists()) {
        println!("ci: {name}: passed before for this content");
        return Ok(());
    }
    if stage.screen && locked(sh)? {
        println!("ci: {name}: left out, {LOCKED}");
        outcome.blocked = true;
        return Ok(());
    }
    println!("ci: {name}: {}", stage.command.join(" "));
    let step = Instant::now();
    let ran = sh.run(&mut command(git, &[AWAKE, stage.command].concat()));
    outcome.timings.push((name, step.elapsed()));
    let took = minutes(step.elapsed());
    let after = fingerprint(sh, git, Content::WorkingTree)?;
    if after != fp {
        return Err(format!(
            "the content changed during the run, from {fp} to {after}, so it seals nothing; `git status` shows what \
             changed"
        ));
    }
    match ran {
        Ok(()) => {
            println!("ci: {name} passed in {took}");
            if let Some(mark) = mark {
                files::create_dir_all(here.passed)?;
                files::write(mark, "")?;
            }
        }
        Err(_) if stage.screen && locked(sh)? => {
            println!("ci: {name} failed after {took}, but {LOCKED}");
            outcome.blocked = true;
        }
        Err(why) => {
            println!("ci: {name} failed after {took}");
            outcome.failed.push(format!("{name} failed: {why}"));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "ci_tests.rs"]
mod tests;
