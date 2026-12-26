//! A test run on a remote workspace's server (E216): the tool's command with the copy's paths turned into the ones
//! there runs through the workspace's master connection, its output and results file come back as they grow, with the
//! paths there turned into the copy's, so marks, the tree and clicks land on the copy's files (E214).

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ide_core::LockIgnoringPoison;
use ide_process::Kind;
use ide_ui_remote::PathsHere;
use ide_ui_remote::{Mirror, Start};

use super::{Progress, Running};

/// What a run on the server needs, taken from the workspace on the main thread.
pub(crate) struct There {
    pub(crate) mirror: Mirror,
    pub(crate) paths: PathsHere,
    /// The copy's folder as the window holds it, which the tool's command names.
    pub(crate) root: PathBuf,
}

/// The most of a coverage report that comes back from the server, in bytes.
const REPORT_LIMIT: usize = 32 << 20;

/// A coverage report a run writes there, which comes back at the end of the run's output; nothing of it is written on
/// this Mac, least of all into the copy.
pub(crate) struct Fetch {
    /// The report there, in the run's own folder there, which goes with the run.
    pub(crate) report: String,
    /// Hears the run's key and the report with the copy's paths once the run's output ended; it is empty where the run
    /// wrote none.
    pub(crate) arrived: Box<dyn FnOnce(u64, String) + Send>,
}

/// The session's input of a run there, whose end ends the run there, and the results file here it fills.
pub(crate) struct Kept {
    _input: std::process::ChildStdin,
    results: Option<PathBuf>,
}

impl Drop for Kept {
    fn drop(&mut self) {
        if let Some(results) = &self.results
            && let Err(error) = ide_core::atomic_write::remove(results)
        {
            ide_core::diag::report("removing the results of a test run", error);
        }
    }
}

/// Starts `command`, made for the copy, on the server, its coverage report coming back where it `fetch`es one;
/// nothing of this Mac's environment goes along. It starts a process, so it runs off the main thread.
pub(crate) fn start_there(
    key: u64,
    command: &ide_test::Command,
    there: &There,
    label: &str,
    listing: bool,
    fetch: Option<Fetch>,
) -> std::io::Result<Running> {
    let folder = there
        .mirror
        .there(&there.root)
        .ok_or_else(|| std::io::Error::other("the folder there is not known yet"))?;
    let to_there = |text: &str| to_there(text, &there.root, &folder);
    let results = command.results.as_ref().map(|file| file.to_string_lossy().into_owned());
    let scratch = results
        .as_deref()
        .or_else(|| command.files.first().map(|(file, _)| file.to_str().unwrap_or_default()))
        .and_then(Mirror::scratch_of);
    let (program, args) = with_venv(
        to_there(&command.program),
        command.args.iter().map(|arg| to_there(arg)).collect(),
    );
    let marker = fetch
        .as_ref()
        .map(|_| format!("dango-coverage-{}", ide_remote::askpass::token()));
    let (program, args) = match (&fetch, &marker) {
        (Some(fetch), Some(marker)) => with_report(program, args, marker, &fetch.report),
        _ => (program, args),
    };
    let start = Start {
        dir: command.cwd.clone(),
        program,
        args,
        env: command
            .env
            .iter()
            .map(|(name, value)| (name.clone(), to_there(value)))
            .collect(),
        scratch,
        files: command
            .files
            .iter()
            .map(|(file, content)| (file.to_string_lossy().into_owned(), content.clone()))
            .collect(),
        follow: results,
        input: false,
    };
    let started = there.mirror.start_there(&start, Kind::Test, label)?;
    let here = command
        .results
        .as_ref()
        .map(|_| std::env::temp_dir().join(format!("dango-tests-there-{key}-{}", ide_remote::askpass::token())));
    let output = Arc::new(Mutex::new(String::new()));
    let paths = there.paths.clone();
    let shown = output.clone();
    let reader = Arc::new(());
    let readers = Arc::downgrade(&reader);
    let results_reader = reader.clone();
    ide_ui_common::util::spawn("test-output", move || {
        let mut report = Report::new(marker);
        each_line(started.stdout, &paths, |line| {
            if let Some(output) = report.take(line) {
                shown.lock_ignoring_poison().push_str(output);
            }
        });
        drop(reader);
        if let Some(fetch) = fetch {
            (fetch.arrived)(key, report.text);
        }
    })
    .map_err(|why| std::io::Error::other(why.0))?;
    let (paths, file) = (there.paths.clone(), here.clone());
    ide_ui_common::util::spawn("test-results", move || {
        each_line(started.stderr, &paths, |line| {
            if let Some(file) = &file
                && let Err(error) = ide_health::log_file::append(file, line.trim_end_matches('\n'), u64::MAX)
            {
                ide_core::diag::report("keeping the results of a test run on the server", error);
            }
        });
        drop(results_reader);
    })
    .map_err(|why| std::io::Error::other(why.0))?;
    Ok(Running {
        key,
        id: started.id,
        output,
        readers,
        results: here.clone(),
        listing,
        progress: Some(Progress::default()),
        reports: Vec::new(),
        applied: None,
        stopped: false,
        there: Some(Kept {
            _input: started.stdin,
            results: here,
        }),
    })
}

/// The program and arguments that run `program` there: `python3` as the project's virtual environment there where it
/// has one, which the copy leaves out, as pytest does on this Mac.
fn with_venv(program: String, args: Vec<String>) -> (String, Vec<String>) {
    if program != "python3" {
        return (program, args);
    }
    let mut all = vec![
        "-c".to_string(),
        "for p in .venv/bin/python venv/bin/python;do [ -x \"$p\" ]&&exec \"$p\" \"$@\";done;exec python3 \"$@\""
            .to_string(),
        "python".to_string(),
    ];
    all.extend(args);
    ("/bin/sh".to_string(), all)
}

/// The program and arguments that run `program` and then print `marker` and at most [`REPORT_LIMIT`] bytes of the
/// file `report` there, ending as `program` did, while its folder there is still there.
fn with_report(program: String, args: Vec<String>, marker: &str, report: &str) -> (String, Vec<String>) {
    let script =
        format!("r=$1;shift;\"$@\";c=$?;printf '%s\\n' \"$0\";head -c {REPORT_LIMIT} \"$r\" 2>/dev/null;exit $c");
    let mut all = vec![
        "-c".to_string(),
        script,
        marker.to_string(),
        report.to_string(),
        program,
    ];
    all.extend(args);
    ("/bin/sh".to_string(), all)
}

/// A run's output split at the marker [`with_report`] prints: before it the run's output, after it the report.
struct Report {
    marker: Option<String>,
    found: bool,
    text: String,
}

impl Report {
    fn new(marker: Option<String>) -> Report {
        Report {
            marker,
            found: false,
            text: String::new(),
        }
    }

    /// The part of `line` that is the run's output; the rest belongs to the report, kept up to [`REPORT_LIMIT`].
    fn take<'a>(&mut self, line: &'a str) -> Option<&'a str> {
        if self.found {
            if self.text.len() + line.len() <= REPORT_LIMIT {
                self.text.push_str(line);
            }
            return None;
        }
        let Some(marker) = self.marker.as_deref() else {
            return Some(line);
        };
        let Some(output) = line.strip_suffix('\n').unwrap_or(line).strip_suffix(marker) else {
            return Some(line);
        };
        self.found = true;
        Some(output).filter(|output| !output.is_empty())
    }
}

/// `text` with the copy's folder `root` named as the folder there, for the arguments a tool got for the copy.
fn to_there(text: &str, root: &Path, folder: &Path) -> String {
    let root = root.to_string_lossy();
    match text.strip_prefix(root.as_ref()) {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{}{rest}", folder.display()),
        _ => {
            let text = text.replace(&format!("{root}/"), &format!("{}/", folder.display()));
            match text.strip_suffix(root.as_ref()) {
                Some(option) if option.ends_with('=') => format!("{option}{}", folder.display()),
                _ => text,
            }
        }
    }
}

/// Hands each whole line of `pipe`, its paths there turned into the copy's, to `take`; the last one also without its
/// line end.
fn each_line(pipe: impl Read, paths: &PathsHere, mut take: impl FnMut(&str)) {
    let mut reader = BufReader::new(pipe);
    let mut line = Vec::new();
    while reader.read_until(b'\n', &mut line).is_ok_and(|read| read > 0) {
        take(&paths.line(&String::from_utf8_lossy(&line)));
        line.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_copys_paths_in_a_tools_arguments_name_the_folder_there() {
        let (root, folder) = (Path::new("/Caches/k/app"), Path::new("/srv/app"));
        assert_eq!(to_there("/Caches/k/app", root, folder), "/srv/app");
        assert_eq!(
            to_there("/Caches/k/app/pkg/a_test.go", root, folder),
            "/srv/app/pkg/a_test.go"
        );
        assert_eq!(
            to_there("--root=/Caches/k/app/src", root, folder),
            "--root=/srv/app/src"
        );
        assert_eq!(to_there("--cov=/Caches/k/app", root, folder), "--cov=/srv/app");
        assert_eq!(to_there("--cov=/Caches/k/ap", root, folder), "--cov=/Caches/k/ap");
        assert_eq!(to_there("/Caches/k/application", root, folder), "/Caches/k/application");
        assert_eq!(to_there("./...", root, folder), "./...");
    }

    #[test]
    fn python_is_the_projects_virtual_environment_there_where_it_has_one() {
        let dir = ide_core::testing::scratch("tests-there-venv");
        let run = |dir: &Path| {
            let (program, args) = with_venv("python3".into(), vec!["-c".into(), "print(1)".into()]);
            let out = std::process::Command::new(program)
                .args(args)
                .current_dir(dir)
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        std::fs::create_dir_all(dir.join(".venv/bin")).unwrap();
        std::fs::write(dir.join(".venv/bin/python"), "#!/bin/sh\necho venv \"$@\"\n").unwrap();
        std::fs::set_permissions(
            dir.join(".venv/bin/python"),
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
        assert_eq!(run(&dir), "venv -c print(1)");
        assert_eq!(
            with_venv("go".into(), vec!["test".into()]),
            ("go".into(), vec!["test".into()])
        );
    }

    fn there(bench: &ide_remote_testing::Bench) -> There {
        There {
            mirror: bench.mirror.clone(),
            paths: PathsHere::new([bench.server.to_string_lossy().into_owned()], &bench.root),
            root: bench.root.clone(),
        }
    }

    #[test]
    fn a_run_there_gets_the_paths_there_and_hands_back_its_output_and_results_with_the_copys() {
        let bench = ide_remote_testing::Bench::new("tests-there-run");
        bench.allowed();
        let there = there(&bench);
        let scratch = bench.mirror.scratch_there();
        let results = PathBuf::from(format!("{scratch}/results.jsonl"));
        let root = bench.root.to_string_lossy().into_owned();
        let command = ide_test::Command {
            program: "/bin/sh".into(),
            args: vec![
                "-c".into(),
                "echo \"ran $1 in $(pwd -P)\"; printf '%s\\n' \"$FILE\" >>\"$RESULTS\"".into(),
                "sh".into(),
                format!("{root}/pkg"),
            ],
            cwd: bench.root.clone(),
            env: vec![
                ("FILE".into(), format!("{root}/pkg/a_test.go")),
                ("RESULTS".into(), results.to_string_lossy().into_owned()),
            ],
            results: Some(results.clone()),
            files: vec![(results, String::new())],
        };
        let running = start_there(7, &command, &there, "go test", false, None).unwrap();
        assert_eq!(running.key, 7);
        assert!(running.progress.is_some());
        let ending = ide_process::Supervisor::global().wait(running.id, std::time::Duration::from_secs(20));
        assert_eq!(ending, Some(ide_process::Ending::Code(0)));
        let output = running.output.clone();
        ide_remote_testing::until("the output came back", || output.lock_ignoring_poison().ends_with('\n'));
        assert_eq!(
            *output.lock_ignoring_poison(),
            format!("ran {root}/pkg in {}\n", bench.server.display())
        );
        let here = running.results.clone().expect("a results file here");
        ide_remote_testing::until("the results came back", || {
            std::fs::read_to_string(&here).is_ok_and(|text| text.contains("a_test.go"))
        });
        assert_eq!(
            std::fs::read_to_string(&here).unwrap().trim(),
            format!("{root}/pkg/a_test.go")
        );
        drop(running);
        assert!(!here.exists(), "the results file here goes with the run");
    }

    #[test]
    fn a_coverage_report_comes_back_after_the_output_with_the_copys_paths() {
        let bench = ide_remote_testing::Bench::new("tests-there-coverage");
        bench.allowed();
        let scratch = bench.mirror.scratch_there();
        let report = format!("{scratch}/coverage/cargo.info");
        let server = bench.server.to_string_lossy().into_owned();
        let command = ide_test::Command {
            program: "/bin/sh".into(),
            args: vec![
                "-c".into(),
                "echo ran; printf 'SF:%s/src/lib.rs\\nDA:1,1\\nend_of_record\\n' \"$1\" >\"$2\"; exit 3".into(),
                "sh".into(),
                server,
                report.clone(),
            ],
            cwd: bench.root.clone(),
            env: Vec::new(),
            results: None,
            files: vec![(PathBuf::from(&report), String::new())],
        };
        let (sent, arrived) = std::sync::mpsc::channel();
        let fetch = Fetch {
            report,
            arrived: Box::new(move |key, text| {
                let _ = sent.send((key, text));
            }),
        };
        let running = start_there(9, &command, &there(&bench), "cargo test", false, Some(fetch)).unwrap();
        let ending = ide_process::Supervisor::global().wait(running.id, std::time::Duration::from_secs(20));
        assert_eq!(
            ending,
            Some(ide_process::Ending::Code(3)),
            "the run ends as the tool did"
        );
        let (key, text) = arrived.recv_timeout(std::time::Duration::from_secs(20)).unwrap();
        assert_eq!(key, 9);
        assert_eq!(
            text,
            format!("SF:{}/src/lib.rs\nDA:1,1\nend_of_record\n", bench.root.display())
        );
        assert_eq!(
            *running.output.lock_ignoring_poison(),
            "ran\n",
            "the report is no output"
        );
    }

    #[test]
    fn the_report_starts_at_the_marker_even_after_output_without_a_line_end() {
        let mut report = Report::new(Some("M".into()));
        assert_eq!(report.take("ok\n"), Some("ok\n"));
        assert_eq!(report.take("lastM\n"), Some("last"));
        assert_eq!(report.take("SF:a\n"), None);
        assert_eq!(report.text, "SF:a\n");
        let mut bare = Report::new(Some("M".into()));
        assert_eq!(bare.take("M\n"), None, "the marker is no output");
        let mut none = Report::new(None);
        assert_eq!(none.take("M\n"), Some("M\n"), "a run without a report has no marker");
        assert!(none.text.is_empty());
    }

    #[test]
    fn nothing_runs_there_before_the_copy_knows_the_folder_there_and_the_user_said_yes() {
        let bench = ide_remote_testing::Bench::new("tests-there-refused");
        let command = ide_test::Command {
            program: "go".into(),
            args: vec!["test".into(), "./...".into()],
            cwd: bench.root.clone(),
            env: Vec::new(),
            results: None,
            files: Vec::new(),
        };
        let unknown = start_there(1, &command, &there(&bench), "go test", true, None)
            .err()
            .unwrap();
        assert_eq!(unknown.to_string(), "the folder there is not known yet");
        bench.synced();
        let refused = start_there(1, &command, &there(&bench), "go test", true, None)
            .err()
            .unwrap();
        assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn output_comes_line_by_line_with_the_paths_of_the_copy() {
        let paths = PathsHere::new(["/srv/app".to_string()], Path::new("/Caches/k/app"));
        let mut lines = Vec::new();
        each_line(&b"ok\n    /srv/app/a_test.go:3: no\nlast"[..], &paths, |line| {
            lines.push(line.to_string())
        });
        assert_eq!(lines, ["ok\n", "    /Caches/k/app/a_test.go:3: no\n", "last"]);
    }
}
