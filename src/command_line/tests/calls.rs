//! The script as the shell runs it, with an `open` of the test's in place of the system's that plays the app.

use std::path::PathBuf;
use std::process::{Command, Output};

use ide_core::testing::{Scratch, scratch};

use ide_window_model::calls::request::{Request, Wanted, read};

/// A folder with the command, a project to call it in and an `open` that runs `app`, whose `$3` is what it is handed.
struct Shell(Scratch);

impl Shell {
    fn new(name: &str, app: &str) -> Shell {
        let dir = scratch(name);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::create_dir_all(dir.join("project/folder")).unwrap();
        for file in ["a b.txt", "c'd.txt", "-x"] {
            std::fs::write(dir.join("project").join(file), file).unwrap();
        }
        let calls = ide_core::shell_quote::quote(&super::calls_folder().to_string_lossy());
        let ours = ide_core::shell_quote::quote(&dir.join("calls/commands").to_string_lossy());
        let command = super::script("local.example").replace(&calls, &ours);
        assert!(command.contains(&ours));
        std::fs::write(dir.join("cmd"), command).unwrap();
        ide_core::testing::script(&dir.join("bin"), "open", app);
        Shell(dir)
    }

    fn call(&self, args: &[&str]) -> Output {
        Command::new("/bin/sh")
            .arg(self.0.join("cmd"))
            .args(args)
            .current_dir(self.project())
            .env("PATH", format!("{}:/usr/bin:/bin", self.0.join("bin").display()))
            .env("LOG", self.0.join("log"))
            .env("CALL", self.0.join("call"))
            .output()
            .unwrap()
    }

    fn project(&self) -> PathBuf {
        self.0.join("project")
    }

    fn calls(&self) -> PathBuf {
        self.0.join("calls/commands")
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.0.join("log")).unwrap_or_default()
    }

    /// The call the test's `open` kept.
    fn kept(&self) -> Request {
        let calls = self.0.join("call/commands");
        read(&calls.join("one/request"), &calls).unwrap().unwrap()
    }

    fn left(&self) -> usize {
        std::fs::read_dir(self.calls()).map_or(0, Iterator::count)
    }
}

const LOGS: &str = "printf '%s\\n' \"$*\" >>\"$LOG\"\n";
/// Keeps the call for the test to read and answers it with `$1`'s stand-in.
const KEEPS: &str = "mkdir -p \"$CALL/commands\" && cp -R \"${3%/request}\" \"$CALL/commands/one\"\n";

fn error_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).trim().to_string()
}

#[test]
fn paths_open_one_by_one_from_the_folder_of_the_call() {
    let shell = Shell::new("cmd-paths", LOGS);
    assert!(shell.call(&["a b.txt", "/etc", "--", "-x"]).status.success());
    assert!(shell.call(&[]).status.success());
    let project = shell.project();
    let project = project.display();
    assert_eq!(
        shell.log(),
        format!(
            "-b local.example {project}/a b.txt\n-b local.example /etc\n-b local.example {project}/-x\n\
             -b local.example {project}\n"
        )
    );
    assert_eq!(shell.left(), 0);
}

#[test]
fn a_call_that_cannot_work_ends_with_2_and_reaches_no_app() {
    let shell = Shell::new("cmd-wrong", LOGS);
    for (args, says) in [
        (&["--wait"][..], "takes a file"),
        (&["--wait", "folder"], "is a folder"),
        (&["--wait", "gone"], "is no file"),
        (&["--wait", "/dev/null"], "is no file"),
        (&["--diff", "a b.txt"], "takes two files"),
        (&["--diff", "a b.txt", "gone"], "is no file"),
        (&["--nonsense"], "unknown option --nonsense"),
    ] {
        let output = shell.call(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(error_of(&output).contains(says), "{args:?}: {}", error_of(&output));
    }
    let help = shell.call(&["--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("$GIT_EDITOR"));
    assert_eq!(shell.log(), "");
}

#[test]
fn a_waiting_call_ends_as_the_app_answers_and_leaves_nothing_behind() {
    let shell = Shell::new(
        "cmd-waits",
        &format!(
            "{KEEPS}(echo $$ >\"${{3%request}}answer\"; sleep 0.5; echo \"$$ 0 \" >\"${{3%request}}answer\") &\nwait"
        ),
    );
    let output = shell.call(&["a b.txt", "--wait", "c'd.txt"]);
    assert!(output.status.success(), "{}", error_of(&output));
    assert_eq!(shell.left(), 0);
    let request = shell.kept();
    assert!(request.waits);
    assert_eq!(request.from, shell.project());
    let Wanted::Files(files) = request.wanted else {
        panic!("{:?}", request.wanted)
    };
    assert_eq!(
        files,
        [shell.project().join("a b.txt"), shell.project().join("c'd.txt")]
    );
}

#[test]
fn a_comparison_hands_over_both_files_and_a_missing_side() {
    let shell = Shell::new("cmd-diff", &format!("{KEEPS}echo \"$$ 0 \" >\"${{3%request}}answer\""));
    assert!(shell.call(&["-d", "/dev/null", "a b.txt"]).status.success());
    let request = shell.kept();
    assert!(!request.waits);
    let files = [PathBuf::from("/dev/null"), shell.project().join("a b.txt")];
    assert_eq!(request.wanted, Wanted::Comparison(files));
}

#[test]
fn the_app_s_refusal_and_its_end_end_the_call_with_1() {
    let shell = Shell::new("cmd-refused", "echo \"$$ 1 it did not open\" >\"${3%request}answer\"");
    let output = shell.call(&["--wait", "a b.txt"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(error_of(&output).ends_with("it did not open"));
    let shell = Shell::new("cmd-ended", "echo $$ >\"${3%request}answer\"");
    let output = shell.call(&["--wait", "a b.txt"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(error_of(&output).ends_with("ended before it answered"));
    assert_eq!(shell.left(), 0);
}

#[test]
fn an_answer_the_app_takes_back_ends_the_call_with_1() {
    let shell = Shell::new(
        "cmd-taken-back",
        "echo $PPID >\"${3%request}answer\"\n(sleep 0.5; rm \"${3%request}answer\") >/dev/null 2>&1 &\n",
    );
    let output = shell.call(&["--wait", "a b.txt"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(error_of(&output).ends_with("could not write its answer"));
    assert_eq!(shell.left(), 0);
}
