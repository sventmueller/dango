//! The shell integration in the shells of this Mac: the marks, folders and names they report to the terminal.

use std::path::Path;

use ide_terminal::{Mark, Options, ShellReport};

use crate::common::{Harness, temporary};

#[test]
fn zsh_integration_marks_commands_and_still_reads_the_users_startup_files() {
    let home = temporary("zsh-home");
    std::fs::write(home.join(".zshenv"), "export MARK_ENV=1\n").unwrap();
    std::fs::write(home.join(".zprofile"), "export MARK_PROFILE=1\n").unwrap();
    std::fs::write(
        home.join(".zshrc"),
        "export MARK_RC=1\nPS1='%# '\nprecmd() { USER_PRECMD=1 }\n",
    )
    .unwrap();
    let scripts = temporary("zsh-scripts");
    let options = Options {
        program: ide_terminal::Program::LoginShell("/bin/zsh".into()),
        shell_integration: Some(scripts.to_path_buf()),
        ..Options::new(&*home)
    };
    let mut harness = Harness::start(options, &home);
    assert!(
        harness.wait_until(|h| h.saw_mark(&Mark::Prompt)),
        "{:?}",
        harness.session.visible_text()
    );
    harness
        .session
        .write("echo \"marks:$MARK_ENV$MARK_PROFILE$MARK_RC$USER_PRECMD:${ZDOTDIR-unset}\"; (exit 3)\n");
    assert!(
        harness.wait_until(|h| h.saw_mark(&Mark::CommandFinished { exit_code: Some(3) })),
        "{:?}",
        harness.events
    );
    assert!(
        harness.screen_line("marks:1111:unset"),
        "{:?}",
        harness.session.visible_text()
    );
    let zsh_line = "echo \"marks:$MARK_ENV$MARK_PROFILE$MARK_RC$USER_PRECMD:${ZDOTDIR-unset}\"; (exit 3)";
    assert!(
        harness.saw_mark(&Mark::CommandStarted {
            command: Some(zsh_line.into())
        }),
        "{:?}",
        harness.events
    );
    let cwd = harness.marks.iter().find_map(|mark| match mark {
        Mark::WorkingDirectory(directory) => Some(directory.clone()),
        _ => None,
    });
    let cwd = cwd.expect("zsh reports its directory");
    assert_eq!(cwd.path, *home);
    assert!(cwd.is_local());
}

fn bash_integration(bash: &str) {
    let home = temporary("bash-home");
    std::fs::write(home.join(".bash_profile"), "export MARK_PROFILE=1\n. ~/.bashrc\n").unwrap();
    let rc = "export MARK_RC=1\nPS1='$ '\nPROMPT_COMMAND='USER_PC=$((USER_PC+1))'\ntrap 'USER_TRAP=$((USER_TRAP+1))' DEBUG\n";
    std::fs::write(home.join(".bashrc"), rc).unwrap();
    let scripts = temporary("bash-scripts");
    let options = Options {
        program: ide_terminal::Program::LoginShell(bash.into()),
        shell_integration: Some(scripts.to_path_buf()),
        ..Options::new(&*home)
    };
    let mut harness = Harness::start(options, &home);
    assert!(
        harness.wait_until(|h| h.saw_mark(&Mark::Prompt)),
        "{:?}",
        harness.session.visible_text()
    );
    harness.session.write("trap_before=$USER_TRAP; pc_before=$USER_PC\n");
    harness.session.write(
        "echo \"marks:$MARK_PROFILE$MARK_RC:$((USER_TRAP > trap_before)):$((USER_PC > pc_before))\"; (exit 4)\n",
    );
    assert!(
        harness.wait_until(|h| h.saw_mark(&Mark::CommandFinished { exit_code: Some(4) })),
        "{:?}",
        harness.events
    );
    assert!(
        harness.screen_line("marks:11:1:1"),
        "{:?}",
        harness.session.visible_text()
    );
    assert!(
        harness
            .marks
            .iter()
            .any(|mark| matches!(mark, Mark::CommandStarted { command: Some(line) } if line.contains("marks:"))),
        "{:?}",
        harness.events
    );
    harness.events.clear();
    harness.marks.clear();
    harness.session.write("\n");
    assert!(harness.wait_until(|h| h.saw_mark(&Mark::Prompt)));
    assert!(
        !harness
            .marks
            .iter()
            .any(|mark| matches!(mark, Mark::CommandFinished { .. })),
        "an empty line is no command: {:?}",
        harness.events
    );
    assert!(
        harness
            .marks
            .iter()
            .any(|mark| matches!(mark, Mark::WorkingDirectory(d) if d.path == *home))
    );
}

#[test]
fn bash_3_integration_marks_commands_and_keeps_the_users_prompt_command_and_debug_trap() {
    bash_integration("/bin/bash");
}

#[test]
fn bash_5_integration_marks_commands_and_keeps_the_users_prompt_command_and_debug_trap() {
    let bash = "/opt/homebrew/bin/bash";
    if !std::path::Path::new(bash).exists() {
        eprintln!("skipped: no {bash}");
        return;
    }
    bash_integration(bash);
}

#[test]
fn bash_3_reports_a_folder_with_umlauts() {
    let home = temporary("bash-umlauts");
    let folder = home.join("Größe a");
    std::fs::create_dir(&folder).unwrap();
    let scripts = temporary("bash-umlauts-scripts");
    let options = Options {
        program: ide_terminal::Program::LoginShell("/bin/bash".into()),
        shell_integration: Some(scripts.to_path_buf()),
        ..Options::new(&folder)
    };
    let mut harness = Harness::start(options, &home);
    assert!(
        harness.wait_until(|h| h
            .marks
            .iter()
            .any(|mark| matches!(mark, Mark::WorkingDirectory(d) if d.path == folder))),
        "{:?}",
        harness.marks
    );
}

#[test]
fn bash_does_not_report_the_command_before_for_one_the_history_leaves_out() {
    let home = temporary("bash-ignorespace");
    std::fs::write(home.join(".bash_profile"), "HISTCONTROL=ignorespace\nPS1='$ '\n").unwrap();
    let scripts = temporary("bash-ignorespace-scripts");
    let options = Options {
        program: ide_terminal::Program::LoginShell("/bin/bash".into()),
        shell_integration: Some(scripts.to_path_buf()),
        ..Options::new(&*home)
    };
    let mut harness = Harness::start(options, &home);
    assert!(harness.wait_until(|h| h.saw_mark(&Mark::Prompt)));
    harness.session.write("echo first\n");
    assert!(harness.wait_until(|h| h.screen_line("first")));
    harness.session.write(" false\n");
    assert!(harness.wait_until(|h| h.saw_mark(&Mark::CommandFinished { exit_code: Some(1) })));
    let first = Mark::CommandStarted {
        command: Some("echo first".into()),
    };
    assert_eq!(harness.marks.iter().filter(|mark| **mark == first).count(), 1);
}

#[test]
fn bash_takes_no_command_of_an_earlier_session_for_the_first_one() {
    let home = temporary("bash-first");
    std::fs::write(home.join(".bash_history"), "echo old\n").unwrap();
    std::fs::write(home.join(".bash_profile"), "HISTCONTROL=ignorespace\nPS1='$ '\n").unwrap();
    let scripts = temporary("bash-first-scripts");
    let options = Options {
        program: ide_terminal::Program::LoginShell("/bin/bash".into()),
        shell_integration: Some(scripts.to_path_buf()),
        ..Options::new(&*home)
    };
    let mut harness = Harness::start(options, &home);
    assert!(harness.wait_until(|h| h.saw_mark(&Mark::Prompt)));
    harness.session.write(" false\n");
    assert!(harness.wait_until(|h| h.saw_mark(&Mark::CommandFinished { exit_code: Some(1) })));
    let old = Mark::CommandStarted {
        command: Some("echo old".into()),
    };
    assert!(!harness.saw_mark(&old), "{:?}", harness.marks);
}

/// Runs `shell` with `startup` in its startup file `file`, which puts a folder with an `ssh` into the `PATH` whose
/// other host reports a `PATH` and a folder of its own, and checks that the shell's own count again after it.
fn reports_again_after_ssh(shell: &str, file: &str, startup: &str) {
    if !Path::new(shell).exists() {
        eprintln!("skipped: no {shell}");
        return;
    }
    let home = temporary("after-ssh");
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let ssh = bin.join("ssh");
    std::fs::write(
        &ssh,
        "#!/bin/sh\n[ \"$1\" = -G ] && exit 0\nprintf '\\033]633;P;TermPath=/remote\\007\\033]7;file://elsewhere/remote\\007'\nexit 3\n",
    )
    .unwrap();
    std::fs::set_permissions(&ssh, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let startup_file = home.join(file);
    std::fs::create_dir_all(startup_file.parent().unwrap()).unwrap();
    std::fs::write(&startup_file, startup).unwrap();
    let scripts = temporary("after-ssh-scripts");
    let options = Options {
        program: ide_terminal::Program::LoginShell(shell.into()),
        shell_integration: Some(scripts.to_path_buf()),
        ..Options::new(&*home)
    };
    let mut harness = Harness::start(options, &home);
    assert!(harness.wait_until(|h| h.saw_mark(&Mark::Input)), "{:?}", harness.marks);
    harness.session.write("ssh host\n");
    let local_again = |h: &Harness| {
        let path = h.marks.iter().rev().find_map(|mark| match mark {
            Mark::Shell(ShellReport::Path(path)) => Some(path.as_str()),
            _ => None,
        });
        let folder = h.marks.iter().rev().find_map(|mark| match mark {
            Mark::WorkingDirectory(folder) => Some(folder),
            _ => None,
        });
        path.is_some_and(|path| path.contains("/usr/bin")) && folder.is_some_and(|folder| folder.path == *home)
    };
    assert!(
        harness.wait_until(|h| h.saw_mark(&Mark::CommandFinished { exit_code: Some(3) }) && local_again(h)),
        "{shell}: {:?}",
        harness.marks
    );
}

#[test]
fn a_shell_reports_its_own_path_and_folder_again_after_an_ssh_session() {
    reports_again_after_ssh("/bin/zsh", ".zshrc", "PATH=$HOME/bin:$PATH\n");
    reports_again_after_ssh("/bin/bash", ".bash_profile", "PATH=$HOME/bin:$PATH\n");
    reports_again_after_ssh(
        "/opt/homebrew/bin/fish",
        ".config/fish/config.fish",
        "set -gx PATH $HOME/bin $PATH\n",
    );
}
