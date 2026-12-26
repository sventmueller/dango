use std::path::Path;

use super::*;
use crate::shell::fake::{Fake, scratch};

const FP: &str = "0123456789abcdef0123456789abcdef01234567";
const SELFTEST: &str = "caffeinate -di cargo xtask selftest --offline --except inlay-repo";
const ADVISORIES: &str = "caffeinate -di cargo deny --locked check advisories";
/// A release only warns of a bundle over its budget, so the run that seals has to fail for it.
const SIZE: &str = "caffeinate -di cargo xtask size --if-built";
const CHECK: &str = "caffeinate -di make check ALL=1";
const COMPAT: &str = "caffeinate -di cargo xtask compat";

fn session(locked: bool) -> String {
    let value = if locked { "<true/>" } else { "<false/>" };
    format!("<dict>\n\t<key>CGSSessionScreenIsLocked</key>\n\t\t{value}\n</dict>\n")
}

/// A shell whose screen is locked at the nth look when `locks` says so at n or its last entry, whose stages fail when
/// their line is in `failing`, and whose working tree changes once `drift` ran.
fn shell(
    locks: &'static [bool],
    failing: &'static [&'static str],
    drift: &'static str,
) -> Fake<impl FnMut(&Command, &str) -> (i32, String)> {
    let mut drifted = false;
    let mut looks = 0;
    Fake::new(move |_: &Command, line: &str| {
        if line == drift {
            drifted = true;
        }
        match line {
            "ioreg -n Root -d1 -a" => {
                looks += 1;
                (0, session(locks[(looks - 1).min(locks.len() - 1)]))
            }
            l if l.ends_with("write-tree") && drifted => (0, FP.replace('0', "f")),
            l if l.ends_with("write-tree") => (0, format!("{FP}\n")),
            l if l.contains("commit-tree") => (0, "c0ffee\n".into()),
            l if failing.contains(&l) => (2, String::new()),
            _ => (0, String::new()),
        }
    })
}

/// Runs with the stages that passed before noted in `passed`.
fn run(sh: &mut dyn Shell, passed: &Path) -> Result<(), String> {
    let here = Here {
        passed,
        folders: &|names| Ok(names.iter().map(|name| format!("crates/{name}")).collect()),
    };
    ci_in(sh, &Git::at(Path::new("/repo")), &here)
}

fn stages(commands: &[String]) -> Vec<&str> {
    commands
        .iter()
        .map(String::as_str)
        .filter(|line| line.starts_with("caffeinate"))
        .collect()
}

fn sealed(commands: &[String], colour: &str) -> bool {
    let seal = format!("git -C /repo update-ref refs/ci-seals/{colour}/{FP} c0ffee");
    commands.contains(&seal)
}

#[test]
fn a_complete_run_formats_first_runs_every_stage_and_seals_green() {
    let passed = scratch("ci-complete");
    let mut sh = shell(&[false], &[], "");
    assert_eq!(run(&mut sh, &passed), Ok(()));
    assert_eq!(sh.commands[0], "cargo fmt --all");
    assert_eq!(
        stages(&sh.commands),
        [
            ADVISORIES,
            SIZE,
            CHECK,
            COMPAT,
            "caffeinate -di cargo xtask linux-server",
            "caffeinate -di cargo xtask companion --starts",
            SELFTEST,
        ]
    );
    assert!(sealed(&sh.commands, "green") && !sealed(&sh.commands, "red"));
    let cleared = format!("git -C /repo update-ref -d refs/ci-seals/red/{FP}");
    assert!(sh.commands.contains(&cleared), "a red seal of this content ends");
    files::remove_dir_all(&passed).unwrap();
}

#[test]
fn one_run_names_every_failure_and_the_next_runs_only_what_is_missing() {
    let passed = scratch("ci-resume");
    let mut sh = shell(&[false], &[CHECK, SELFTEST], "");
    let failed = run(&mut sh, &passed).unwrap_err();
    assert!(
        failed.contains("check failed: ") && failed.contains("selftest failed: "),
        "{failed}"
    );
    assert!(sealed(&sh.commands, "red") && !sealed(&sh.commands, "green"));
    assert_eq!(stages(&sh.commands).len(), 7);

    let mut sh = shell(&[false], &[], "");
    assert_eq!(run(&mut sh, &passed), Ok(()));
    assert_eq!(stages(&sh.commands), [ADVISORIES, SIZE, CHECK, SELFTEST]);
    assert!(sealed(&sh.commands, "green"));
    files::remove_dir_all(&passed).unwrap();
}

#[test]
fn a_change_beside_a_stages_crates_does_not_run_it_again() {
    let passed = scratch("ci-covers");
    let trees = |changed: &'static str, server: &'static str| {
        Fake::new(move |_: &Command, line: &str| match line {
            "ioreg -n Root -d1 -a" => (0, session(false)),
            l if l.ends_with("write-tree") => (0, changed.to_string()),
            l if l.contains("ls-tree") && l.contains("crates/ide-server") => (0, server.to_string()),
            l if l.contains("commit-tree") => (0, "c0ffee\n".into()),
            _ => (0, String::new()),
        })
    };
    run(&mut trees(FP, "server 1"), &passed).unwrap();
    let other = "ffffffffffffffffffffffffffffffffffffffff";
    let mut sh = trees(other, "server 1");
    run(&mut sh, &passed).unwrap();
    let ran = stages(&sh.commands);
    assert!(ran.contains(&CHECK) && !ran.contains(&COMPAT), "{ran:?}");
    let mut sh = trees(other, "server 2");
    run(&mut sh, &passed).unwrap();
    let ran = stages(&sh.commands);
    assert!(!ran.contains(&CHECK) && ran.contains(&COMPAT), "{ran:?}");
    files::remove_dir_all(&passed).unwrap();
}

#[test]
fn a_locked_screen_leaves_out_only_the_window_tests_and_seals_nothing() {
    assert!(screen::screen_locked(&session(true)) && !screen::screen_locked(&session(false)));
    assert!(!screen::screen_locked("<dict></dict>"), "no key, no lock");
    let passed = scratch("ci-locked");
    let mut sh = shell(&[true], &[], "");
    assert_eq!(run(&mut sh, &passed), Err(format!("nothing sealed: {LOCKED}")));
    let ran = stages(&sh.commands);
    assert!(ran.contains(&CHECK) && !ran.contains(&SELFTEST), "{ran:?}");
    assert!(!sealed(&sh.commands, "green") && !sealed(&sh.commands, "red"));

    let mut sh = shell(&[false], &[], "");
    run(&mut sh, &passed).unwrap();
    assert_eq!(stages(&sh.commands), [ADVISORIES, SIZE, SELFTEST]);
    files::remove_dir_all(&passed).unwrap();
}

#[test]
fn window_tests_that_fail_once_the_screen_locked_seal_nothing() {
    let passed = scratch("ci-locks");
    let mut sh = shell(&[false, true], &[SELFTEST], "");
    assert_eq!(run(&mut sh, &passed), Err(format!("nothing sealed: {LOCKED}")));
    assert!(!sealed(&sh.commands, "red"));
    files::remove_dir_all(&passed).unwrap();
}

#[test]
fn content_that_changed_during_the_run_ends_it_and_notes_nothing() {
    let passed = scratch("ci-drift");
    let mut sh = shell(&[false], &[], CHECK);
    let refused = run(&mut sh, &passed).unwrap_err();
    assert!(refused.starts_with("the content changed during the run"), "{refused}");
    assert_eq!(stages(&sh.commands), [ADVISORIES, SIZE, CHECK]);
    assert!(!sealed(&sh.commands, "green") && !sealed(&sh.commands, "red"));
    assert_eq!(std::fs::read_dir(&passed).map_or(0, Iterator::count), 0);
    files::remove_dir_all(&passed).unwrap();
}

#[test]
fn a_failing_formatter_seals_nothing() {
    let passed = scratch("ci-format");
    let mut sh = shell(&[false], &["cargo fmt --all"], "");
    assert!(run(&mut sh, &passed).unwrap_err().contains("cargo"));
    assert_eq!(sh.commands.len(), 1);
    files::remove_dir_all(&passed).unwrap();
}
