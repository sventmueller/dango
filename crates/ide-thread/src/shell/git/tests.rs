//! Git's options are read as git reads them.

use std::path::Path;
use std::process::{Command, Stdio};

use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};

use crate::shell::{Destructive, Reading, destructive_git};

#[test]
fn a_letter_inside_a_value_is_no_option() {
    for (command, why) in [
        ("git clean -fd -enode_modules", Some(Destructive::Clean)),
        ("git clean -fdenode_modules", Some(Destructive::Clean)),
        ("git clean -f -e -n", Some(Destructive::Clean)),
        ("git clean -f --exclude --dry-run", Some(Destructive::Clean)),
        ("git clean -f -- -n", Some(Destructive::Clean)),
        ("git clean -nf --no-dry-run", Some(Destructive::Clean)),
        ("git clean -f $OPTIONS -n", Some(Destructive::Clean)),
        ("git clean -f -e $PATTERN -n", Some(Destructive::Clean)),
        ("git clean -f -Zn", Some(Destructive::Clean)),
        ("git clean -nfd", None),
        ("git clean -fd --dry", None),
        ("git clean -f -e \"$PATTERN\" -n", None),
        ("git clean -efoo", None),
        ("git clean -e -f", None),
        ("git clean -- -f", None),
        ("git clean -f --no-force", None),
        ("git push -o ref=f origin", None),
        ("git push -oforce origin", None),
        ("git push -o -f origin", None),
        ("git push --repo --force", None),
        ("git push --push-option +x origin", None),
        ("git push origin -- -f", None),
        ("git push --force --no-force", None),
        ("git push --no-force-with-lease origin", None),
        ("git push -uf -o ci.skip origin", Some(Destructive::ForcePush)),
        ("git push origin main -f", Some(Destructive::ForcePush)),
        ("git push origin -- +main", Some(Destructive::ForcePush)),
        ("git push --force-with origin", Some(Destructive::ForcePush)),
        ("git reset -- --hard", None),
        ("git reset --pathspec-from-file --hard", None),
        ("git reset -q --h", Some(Destructive::ResetHard)),
        ("git reset HEAD --hard", Some(Destructive::ResetHard)),
        ("git -c clean.requireForce=false clean -d", Some(Destructive::Clean)),
        (
            "git --config-env=Clean.RequireForce=X clean -d",
            Some(Destructive::Clean),
        ),
        ("git -c clean.requireForce=false clean -dn", None),
        ("git -c clean.requireForce=true clean -d", None),
        ("git stash -m drop", None),
        ("git stash -um clear", None),
        ("git stash -- drop", None),
        ("git stash drop -q", Some(Destructive::StashDrop)),
        ("git --shallow-file x stash clear", Some(Destructive::StashClear)),
        ("git --help push -f", None),
        ("env -S 'git reset --hard'", Some(Destructive::ResetHard)),
        ("env -S \"bash -c 'git reset --hard'\"", Some(Destructive::ResetHard)),
    ] {
        assert_eq!(destructive_git(command), why, "{command}");
    }
}

#[test]
fn a_message_only_the_shell_knows_is_no_unknown_subcommand() {
    assert!(Reading::of("git stash -m \"$MESSAGE\"").is_known());
    assert!(!Reading::of("git stash -q \"$SUB\"").is_known());
    assert!(!Reading::of("git -c a={b,push} status").is_known());
}

#[test]
fn an_alias_of_the_command_line_is_read_as_what_it_runs() {
    for (command, why) in [
        ("git -c alias.x='reset --hard' x", Some(Destructive::ResetHard)),
        ("git -c ALIAS.X='reset --hard' x", Some(Destructive::ResetHard)),
        ("git -c alias.x=reset x --hard", Some(Destructive::ResetHard)),
        ("git -c alias.x='!git push -f' x", Some(Destructive::ForcePush)),
        ("git -c alias.x='!git push' x -f", Some(Destructive::ForcePush)),
        (
            "git -c alias.x=y -c alias.y='stash clear' x",
            Some(Destructive::StashClear),
        ),
        ("sudo -u me git -c alias.x='clean -fd' x", Some(Destructive::Clean)),
        ("sh -c \"git -c alias.x='clean -fd' x\"", Some(Destructive::Clean)),
        (
            "git -c clean.requireForce=false -c alias.x=clean x",
            Some(Destructive::Clean),
        ),
        ("git -c alias.x='reset --soft' x", None),
        ("git -c alias.x='!git status' x 'a b'", None),
    ] {
        let reading = Reading::of(command);
        assert_eq!(reading.destructive(), why, "{command}");
        assert!(reading.is_understood(), "{command}");
    }
}

#[test]
fn what_may_define_an_alias_unseen_is_not_understood() {
    for command in [
        "git -c alias.x=\"$RUN\" x",
        "git -c \"$SETTING\" x",
        "git -c alias.x='reset --ha\\rd' x",
        "git -c alias.x='reset --hard' submodule foreach 'git x'",
        "git -c alias.x='!git y' -c alias.y='reset --hard' x",
        "git -c alias.x.command='reset --hard' x",
        "git -c include.path=/tmp/aliases x",
        "git --config-env=alias.x=RUN x",
        "git --config-env alias.x=RUN x",
        "GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=alias.x GIT_CONFIG_VALUE_0='reset --hard' git x",
        "env GIT_CONFIG_PARAMETERS=\"'alias.x=reset --hard'\" git x",
        "export GIT_CONFIG_PARAMETERS=\"'alias.x'='reset --hard'\"; git x",
        "GIT_CONFIG_GLOBAL=/tmp/aliases git x",
        "git config alias.x 'reset --hard' && git x",
        "git config --global alias.x reset",
        "git config set alias.x '!f() { git reset; }; f'",
    ] {
        let reading = Reading::of(command);
        assert!(!reading.is_understood(), "{command}");
        assert!(reading.always_asks().is_some(), "{command}");
    }
    let chain: String = (0..500).map(|n| format!(" -c alias.a{n}=a{}", n + 1)).collect();
    assert!(!Reading::of(&format!("git{chain} a0")).is_understood());
}

#[test]
fn settings_and_aliases_of_the_user_ask_no_more_than_before() {
    for command in [
        "git co main",
        "git -c user.name=\"$NAME\" commit -m x",
        "git -c core.pager=cat -c color.ui=false log",
        "git --config-env=http.extraHeader=TOKEN fetch",
        "GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=safe.directory GIT_CONFIG_VALUE_0='*' git status",
        "GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git init",
        "git config --get alias.x",
        "git config get alias.x",
        "git config alias.x",
        "git config --unset alias.x",
        "git config user.name x",
    ] {
        let reading = Reading::of(command);
        assert_eq!(reading.always_asks(), None, "{command}");
        assert!(reading.is_known(), "{command}");
    }
}

/// Runs git in `dir` without the settings of the user or the system.
fn git(dir: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CEILING_DIRECTORIES", dir.parent().unwrap_or(dir))
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .expect("git runs");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

proptest! {
    #![proptest_config(Config { cases: 96, rng_seed: RngSeed::Fixed(0x0c1e_a900), ..Config::default() })]

    #[test]
    fn clean_deletes_only_what_is_read_as_deleting(
        options in prop::collection::vec(
            prop::sample::select(vec![
                "-f", "-fd", "-n", "-fn", "-nq", "-e", "-fe", "-en", "-fenode", "-ef", "-x", "--force", "--forc", "--no-force",
                "--dry-run", "--dry", "--no-dry-run", "--exclude", "--exclude=n", "--excl", "--quiet", "--no-quiet", "--",
                "--end-of-options", "file", "n", "-Z", "--force=1",
            ]),
            0..5,
        ),
    ) {
        let dir = ide_core::testing::scratch("git-clean");
        git(dir.path(), &["init", "--quiet"]);
        prop_assert!(dir.join(".git").is_dir(), "never cleans a repository around it");
        std::fs::write(dir.join("file"), "untracked")?;
        let arguments: Vec<&str> = std::iter::once("clean").chain(options).collect();
        let said = git(dir.path(), &arguments);

        let read = Reading::of_arguments(std::iter::once("git").chain(arguments.iter().copied())).destructive();
        if !dir.join("file").exists() {
            prop_assert_eq!(read, Some(Destructive::Clean), "{:?}", arguments);
        }
        if said.contains("Would remove") {
            prop_assert_eq!(read, None, "{:?}", arguments);
        }
    }
}
