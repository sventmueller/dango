//! One run of a checker, on a thread of its own.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use ide_process::complete::{self, Failure, Limits};
use ide_process::{Ending, Kind, Supervisor, tool};
use lsp_types::Diagnostic;
use splat_i18n::tf;

use super::parse::Printed;
use super::positions::{Roots, diagnostics};
use super::{Job, Linter, MARKDOWNLINT_CLI2};

/// The most a checker may print to either stream.
const OUTPUT: usize = 16 * 1024 * 1024;

/// How long a check of single files and one of a whole project may take.
const FILES: Duration = Duration::from_secs(60);
const PROJECT: Duration = Duration::from_secs(600);

/// How a run ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Ran {
    /// The findings by file; a file that was checked and is not listed has none.
    Found(BTreeMap<PathBuf, Vec<Diagnostic>>),
    /// It could not check, for this reason.
    Failed(String),
    /// Neither the project nor the PATH has the program.
    Missing,
    /// A later save made it pointless.
    Cancelled,
}

/// Runs the checker of `job` with the environment `env`, the login shell's with node, in a trusted folder. Blocks until
/// it ends; call it off the main thread.
pub fn run(supervisor: &Supervisor, env: &[(String, String)], job: &Job) -> Ran {
    let linter = job.place.linter;
    if job.cancel.is_cancelled() {
        return Ran::Cancelled;
    }
    let Some(first) = job.files.first() else {
        return Ran::Found(BTreeMap::new());
    };
    let Some(program) = linter.program(first, &job.root, tool::var(env, "PATH")) else {
        return Ran::Missing;
    };
    // Stylelint finds nothing in a folder named through a symbolic link.
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let (real_dir, real_root) = (real(&job.place.dir), real(&job.root));
    let files: Vec<PathBuf> = job.files.iter().map(|file| real(file)).collect();
    let mut command = Command::new(&program);
    command
        .args(arguments(linter, &program, &real_dir, &files))
        .current_dir(&real_dir)
        .env_clear()
        .envs(env.iter().map(|(key, value)| (key, value)));
    let run = complete::Run {
        supervisor,
        limits: Limits {
            deadline: if linter.whole_project() { PROJECT } else { FILES },
            stdout: OUTPUT,
            stderr: OUTPUT,
        },
        cancel: Some(&job.cancel),
    };
    let finished = match run.command(command, Kind::Tool, linter.name(), None) {
        Ok(finished) => finished,
        Err(Failure::Cancelled) => return Ran::Cancelled,
        Err(Failure::Timeout) => {
            return Ran::Failed(tf("{} wurde nicht rechtzeitig fertig", &[linter.name()]));
        }
        Err(Failure::TooLarge { .. }) => return Ran::Failed(tf("{} hat zu viel ausgegeben", &[linter.name()])),
        Err(Failure::Start(error) | Failure::Input(error) | Failure::Output(error)) => {
            return Ran::Failed(tf("{} startet nicht: {}", &[linter.name(), &error.to_string()]));
        }
    };
    let printed = Printed {
        code: match finished.ending {
            Ending::Code(code) => Some(code),
            _ => None,
        },
        stdout: &String::from_utf8_lossy(&finished.stdout),
        stderr: &finished.stderr.text,
        cut: finished.stderr.truncated,
    };
    match linter.read(&printed) {
        Ok(findings) => Ran::Found(diagnostics(
            linter,
            findings,
            &Roots {
                real_dir: &real_dir,
                real_root: &real_root,
                root: &job.root,
                config: &job.config,
            },
        )),
        Err(why) => Ran::Failed(why.0),
    }
}

/// The arguments that make `program` check `files` in `dir` and print what it found in a form for programs.
fn arguments(linter: Linter, program: &Path, dir: &Path, files: &[PathBuf]) -> Vec<String> {
    let fixed: &[&str] = match linter {
        Linter::SwiftLint => &["lint", "--reporter", "json", "--quiet", "--force-exclude"],
        // PHP's own limit of 128 MB is too small for most projects.
        Linter::PhpStan => &[
            "analyse",
            "--error-format=json",
            "--no-progress",
            "--no-interaction",
            "--memory-limit=1G",
        ],
        Linter::GolangciLint => &[
            "run",
            "--output.json.path=stdout",
            "--show-stats=false",
            "--path-mode=abs",
            "--allow-parallel-runners",
        ],
        Linter::Stylelint => &["--formatter", "json", "--allow-empty-input"],
        Linter::Markdownlint if program.ends_with(MARKDOWNLINT_CLI2) => &["--no-globs"],
        Linter::Markdownlint => &["--json"],
    };
    let mut arguments: Vec<String> = fixed.iter().map(ToString::to_string).collect();
    if linter.whole_project() {
        return arguments;
    }
    arguments.extend(files.iter().map(|file| match file.strip_prefix(dir) {
        // The colon makes it a name in place of a pattern.
        Ok(inside) if program.ends_with(MARKDOWNLINT_CLI2) => format!(":{}", inside.display()),
        _ => file.display().to_string(),
    }));
    arguments
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::Place;
    use crate::installed::tests::script;

    fn job(root: &Path, linter: Linter, file: &str) -> Job {
        Job {
            place: Place {
                linter,
                dir: root.to_path_buf(),
            },
            config: root.join("config"),
            root: root.to_path_buf(),
            files: vec![root.join(file)],
            id: 1,
            cancel: ide_core::Cancel::new(),
        }
    }

    fn path(root: &Path) -> Vec<(String, String)> {
        vec![("PATH".into(), format!("{}:/usr/bin:/bin", root.join("path").display()))]
    }

    #[test]
    fn the_findings_of_a_run_come_back_under_the_projects_own_path() {
        let root = ide_core::testing::scratch("checks-run");
        std::fs::write(root.join("a.md"), "see http://example.com\n").unwrap();
        script(
            &root.join("path/markdownlint-cli2"),
            "[ \"$1 $2\" = '--no-globs :a.md' ] || exit 2\necho 'a.md:1:5 error MD034/no-bare-urls Bare URL used' >&2\nexit 1",
        );
        let ran = run(
            &Supervisor::new(),
            &path(&root),
            &job(&root, Linter::Markdownlint, "a.md"),
        );
        let Ran::Found(found) = ran else {
            panic!("{ran:?}");
        };
        let only = &found[&root.join("a.md")][0];
        assert_eq!((only.range.start.character, only.range.end.character), (4, 8));
        assert_eq!(only.source.as_deref(), Some("markdownlint"));
    }

    #[test]
    fn a_missing_program_a_failed_one_and_a_cancelled_one_are_told_apart() {
        let root = ide_core::testing::scratch("checks-run-fails");
        std::fs::write(root.join("a.css"), "a {}\n").unwrap();
        let stylelint = job(&root, Linter::Stylelint, "a.css");
        let ran = || run(&Supervisor::new(), &path(&root), &stylelint);
        assert_eq!(ran(), Ran::Missing);
        script(
            &root.join("path/stylelint"),
            "echo 'Error: No configuration provided' >&2; exit 78",
        );
        assert_eq!(ran(), Ran::Failed("Error: No configuration provided".into()));
        stylelint.cancel.cancel();
        assert_eq!(ran(), Ran::Cancelled);
    }

    #[test]
    fn a_whole_project_is_checked_without_naming_files() {
        let files = [PathBuf::from("/p/a.php")];
        let of = |linter, program: &str| arguments(linter, Path::new(program), Path::new("/p"), &files);
        assert!(!of(Linter::PhpStan, "phpstan").iter().any(|a| a.contains("a.php")));
        assert_eq!(
            of(Linter::Markdownlint, "/x/markdownlint-cli2"),
            ["--no-globs", ":a.php"]
        );
        assert_eq!(of(Linter::Markdownlint, "/x/markdownlint"), ["--json", "/p/a.php"]);
    }
}
