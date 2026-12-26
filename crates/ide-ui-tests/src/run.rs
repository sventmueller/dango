//! Running a test tool for the Tests panel: through the supervisor as a process of the kind `Test`, which the activity
//! view shows and can stop, with the login shell's environment, in a trusted folder only (E22). Output is gathered as
//! it comes; a run is read again while it goes, on a worker, each time only what came since.

use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use ide_core::LockIgnoringPoison;
use ide_process::{Ending, Kind, ProcessId, Supervisor};
use ide_test::{NoList, Reading, Report, Test, Tool};
use splat_i18n::t;

pub(crate) use there::{Fetch, There, start_there};

mod there;

/// How long an ended run waits for the rest of its output, which a process it left behind can hold open for good.
const REST_OF_OUTPUT: Duration = Duration::from_secs(2);

/// A started run: its process and what it printed so far.
pub(crate) struct Running {
    /// The panel's name for the run.
    pub(crate) key: u64,
    pub(crate) id: ProcessId,
    pub(crate) output: Arc<Mutex<String>>,
    /// Held by the threads that read what the run prints, and gone once they have all of it.
    pub(crate) readers: Weak<()>,
    pub(crate) results: Option<PathBuf>,
    /// It lists tests rather than running them.
    pub(crate) listing: bool,
    /// How far the run was read, while no poll has it on the worker.
    pub(crate) progress: Option<Progress>,
    /// Every report of the run so far, by its place in the run's reading.
    pub(crate) reports: Vec<Option<Report>>,
    /// The board's revision of the run's tool right after the run's reports were last applied.
    pub(crate) applied: Option<u64>,
    /// The user stopped it, so the tests it ends report failures that are no outcome of theirs.
    pub(crate) stopped: bool,
    /// What keeps a run on a remote workspace's server going, which ends it there once dropped.
    #[expect(dead_code, reason = "held for its drop, which ends the run there")]
    pub(crate) there: Option<there::Kept>,
}

/// How far a run's output or results file was read.
#[derive(Default)]
pub(crate) struct Progress {
    reading: Option<Reading>,
    read: usize,
    /// How and when the process was first seen to have ended, while the rest of its output is awaited.
    ended: Option<(Ending, Instant)>,
}

/// What a poll takes to the worker for one run.
pub(crate) struct Look {
    pub(crate) key: u64,
    id: ProcessId,
    tool: Tool,
    root: PathBuf,
    listing: bool,
    output: Arc<Mutex<String>>,
    readers: Weak<()>,
    results: Option<PathBuf>,
    progress: Progress,
}

/// What the worker found of a run.
pub(crate) struct Polled {
    pub(crate) key: u64,
    /// How the run ended; `None` while it goes.
    pub(crate) ending: Option<Ending>,
    /// The tests an ended listing named.
    pub(crate) tests: Option<Vec<Test>>,
    /// The results file was written anew, so the reports of the run start over.
    pub(crate) restarted: bool,
    /// The reports that changed, by their place in the run's reading.
    pub(crate) reports: Vec<(usize, Report)>,
    /// All the run printed, once it ended.
    pub(crate) output: Option<String>,
    /// Why its results could not be read, once it ended.
    pub(crate) unread: Option<String>,
    pub(crate) progress: Progress,
}

/// Starts `command` with `env`, the login shell's environment, after writing the files it needs; `label` names it in
/// the activity view. It writes files and starts a process, so it runs off the main thread.
pub(crate) fn start(
    key: u64,
    command: &ide_test::Command,
    env: &[(String, String)],
    label: &str,
    listing: bool,
) -> std::io::Result<Running> {
    for (path, content) in &command.files {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, content)?;
    }
    let program = resolve(&command.program, env);
    let mut process = Command::new(program);
    process
        .args(&command.args)
        .current_dir(&command.cwd)
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .envs(command.env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut spawned = Supervisor::global().spawn(process, Kind::Test, label)?;
    let output = Arc::new(Mutex::new(String::new()));
    let reader = Arc::new(());
    let readers = Arc::downgrade(&reader);
    for pipe in [
        spawned.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>),
        spawned.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    {
        let (output, reader) = (output.clone(), reader.clone());
        ide_ui_common::util::spawn("test-output", move || {
            gather(pipe, &output);
            drop(reader);
        })
        .map_err(|why| std::io::Error::other(why.0))?;
    }
    Ok(Running {
        key,
        id: spawned.id,
        output,
        readers,
        results: command.results.clone(),
        listing,
        progress: Some(Progress::default()),
        reports: Vec::new(),
        applied: None,
        stopped: false,
        there: None,
    })
}

fn gather(mut pipe: Box<dyn Read + Send>, output: &Mutex<String>) {
    let show = |bytes: &[u8]| output.lock_ignoring_poison().push_str(&String::from_utf8_lossy(bytes));
    let mut buffer = [0u8; 8192];
    let mut bytes = Vec::new();
    while let Ok(n) = pipe.read(&mut buffer) {
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&buffer[..n]);
        let rest = bytes.split_off(whole_characters(&bytes));
        show(&bytes);
        bytes = rest;
    }
    show(&bytes);
}

/// How much of `bytes` comes before a character whose end is still to be read.
fn whole_characters(bytes: &[u8]) -> usize {
    let tail = bytes.len().saturating_sub(3);
    let start = bytes[tail..].iter().rposition(|byte| byte & 0xC0 != 0x80);
    start
        .map(|at| tail + at)
        .filter(|at| std::str::from_utf8(&bytes[*at..]).is_err_and(|error| error.error_len().is_none()))
        .unwrap_or(bytes.len())
}

/// `program` as found on the login shell's PATH, or as it is where it is a path or not found.
fn resolve(program: &str, env: &[(String, String)]) -> PathBuf {
    if program.contains('/') {
        return PathBuf::from(program);
    }
    ide_process::tool::which(program, ide_process::tool::var(env, "PATH")).unwrap_or_else(|| PathBuf::from(program))
}

impl Running {
    /// What the worker needs to read the run of `tool` in `root` further; `None` while a poll has it.
    pub(crate) fn look(&mut self, tool: Tool, root: &Path) -> Option<Look> {
        Some(Look {
            key: self.key,
            id: self.id,
            tool,
            root: root.to_path_buf(),
            listing: self.listing,
            output: self.output.clone(),
            readers: self.readers.clone(),
            results: self.results.clone(),
            progress: self.progress.take()?,
        })
    }
}

/// Reads a run further, on a worker: whether it ended, and what it said since the last look; a listing once it ended.
pub(crate) fn look(look: Look) -> Polled {
    let Look {
        key,
        id,
        tool,
        root,
        listing,
        output,
        readers,
        results,
        mut progress,
    } = look;
    let ending = ended(id, &readers, &mut progress);
    let done = ending.is_some();
    let mut polled = Polled {
        key,
        ending,
        tests: None,
        restarted: false,
        reports: Vec::new(),
        output: None,
        unread: None,
        progress: Progress::default(),
    };
    if listing {
        if done {
            let said = match &results {
                Some(file) => std::fs::read_to_string(file),
                None => Ok(output.lock_ignoring_poison().clone()),
            };
            match said {
                Ok(said) => match tool.listed(&root, &said) {
                    Ok(tests) => polled.tests = Some(tests),
                    Err(error) if matches!(polled.ending, Some(Ending::Code(0))) => {
                        polled.unread = Some(match error {
                            NoList::Unreadable(error) => error.to_string(),
                            NoList::Missing => t("Die Ausgabe enthält keine Liste von Tests.").to_string(),
                        });
                    }
                    // A tool that failed says itself why it listed none.
                    Err(_) => {}
                },
                Err(error) => polled.unread = unread(polled.ending, &error),
            }
        }
    } else {
        let new = match &results {
            Some(file) => from_file(file, &mut progress, done, &mut polled.restarted).unwrap_or_else(|error| {
                polled.unread = unread(polled.ending, &error);
                String::new()
            }),
            None => from_output(&output, &mut progress),
        };
        let reading = progress.reading.get_or_insert_with(|| Reading::new(tool, &root));
        reading.feed(&new);
        if done {
            reading.end();
            let unread = reading.unread().map(str::to_string);
            polled.unread = polled.unread.or(unread);
        }
        polled.reports = reading.changed();
    }
    if done {
        polled.output = Some(tool.readable(&output.lock_ignoring_poison()));
    }
    polled.progress = progress;
    polled
}

/// How the run `id` ended, once its `readers` have all it printed too or [`REST_OF_OUTPUT`] is over.
fn ended(id: ProcessId, readers: &Weak<()>, progress: &mut Progress) -> Option<Ending> {
    let (ending, since) = match progress.ended {
        Some(seen) => seen,
        None => (Supervisor::global().wait(id, Duration::ZERO)?, Instant::now()),
    };
    progress.ended = Some((ending, since));
    (readers.strong_count() == 0 || since.elapsed() >= REST_OF_OUTPUT).then_some(ending)
}

/// Why the results of a run that ended with `ending` are missing. While it runs its file may still come, and a tool
/// that failed says itself why it wrote none.
fn unread(ending: Option<Ending>, error: &std::io::Error) -> Option<String> {
    let ending = ending?;
    let never_written = error.kind() == std::io::ErrorKind::NotFound && !matches!(ending, Ending::Code(0));
    (!never_written).then(|| ide_core::explain::Explain::explain(error))
}

fn from_output(output: &Mutex<String>, progress: &mut Progress) -> String {
    let output = output.lock_ignoring_poison();
    let new = output.get(progress.read..).unwrap_or_default().to_string();
    progress.read = output.len();
    new
}

/// What the results file holds past what was read: whole lines only while the run goes on, as the tool may be in the
/// middle of one. A file shorter than what was read was written anew, so its reading starts over.
fn from_file(file: &Path, progress: &mut Progress, done: bool, restarted: &mut bool) -> std::io::Result<String> {
    ide_core::main_guard::blocking("reading a test run's results");
    let mut opened = std::fs::File::open(file)?;
    let length = opened.metadata().map_or(0, |m| m.len());
    if length < progress.read as u64 {
        *progress = Progress {
            ended: progress.ended,
            ..Progress::default()
        };
        *restarted = true;
    }
    let mut bytes = Vec::new();
    opened.seek(std::io::SeekFrom::Start(progress.read as u64))?;
    opened.read_to_end(&mut bytes)?;
    if !done {
        let whole = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |end| end + 1);
        bytes.truncate(whole);
    }
    progress.read += bytes.len();
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The reports of `running` that say what became of their tests: none of the failures once the user stopped it.
pub(crate) fn outcomes(running: &Running, mut reports: Vec<(usize, Report)>) -> Vec<(usize, Report)> {
    if running.stopped {
        reports.retain(|(_, report)| report.state() != ide_test::State::Failed);
    }
    reports
}

pub(crate) fn stop(process: ProcessId) {
    Supervisor::global().stop(process, Duration::from_secs(2));
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENV: [(&str, &str); 1] = [("PATH", "/usr/bin:/bin")];

    /// `script` run by `sh` in `root` as `tool` runs, with its results in `results` where it writes them there.
    fn command(root: &Path, script: &str, results: Option<PathBuf>) -> ide_test::Command {
        ide_test::Command {
            program: "sh".into(),
            args: vec!["-c".into(), script.into()],
            cwd: root.to_path_buf(),
            env: vec![("GREETING".into(), "hello".into())],
            results,
            files: vec![(root.join("conf/plugin.txt"), "written first".into())],
        }
    }

    /// Reads the run of `tool` in `root` until it ends, as the panel's polls do: every report that changed, in order,
    /// and the poll that saw the end.
    fn poll_to_end(running: &mut Running, tool: Tool, root: &Path) -> (Vec<(usize, Report)>, Polled) {
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut reports = Vec::new();
        loop {
            let taken = running.look(tool, root).expect("no poll has the run");
            assert!(running.look(tool, root).is_none(), "one poll at a time");
            let mut polled = look(taken);
            reports.append(&mut polled.reports);
            if polled.ending.is_some() {
                return (reports, polled);
            }
            running.progress = Some(std::mem::take(&mut polled.progress));
            assert!(Instant::now() < deadline, "the run did not end");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn env() -> Vec<(String, String)> {
        ENV.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect()
    }

    /// The last report of the test `name` among `reports`, in words.
    fn last(reports: &[(usize, Report)], name: &str) -> String {
        let found = reports.iter().rev().find(|(_, report)| report.id.name == name);
        format!("{:?}", found.map(|(_, report)| report))
    }

    #[test]
    fn a_run_is_read_from_its_output_as_it_goes() {
        let root = ide_core::testing::scratch("tests-run-output");
        let script = r#"cat conf/plugin.txt; echo " $GREETING"
echo '     Running unittests src/lib.rs (/t/deps/sample-0123456789abcdef)'
echo 'running 2 tests'
echo 'test tests::adds ... ok'
echo 'test tests::slow ... ignored'
sleep 0.3"#;
        let mut running = start(7, &command(&root, script, None), &env(), "cargo test", false).expect("the run");
        let (reports, ended) = poll_to_end(&mut running, Tool::Cargo, &root);
        assert_eq!(ended.key, 7);
        assert_eq!(ended.ending, Some(Ending::Code(0)));
        assert!(ended.tests.is_none(), "a run lists nothing");
        let output = ended.output.expect("all it printed");
        assert!(output.starts_with("written first hello\n"), "{output}");
        assert!(last(&reports, "tests::adds").contains("Passed"), "{reports:?}");
        assert!(last(&reports, "tests::slow").contains("Skipped"), "{reports:?}");
    }

    #[test]
    fn a_run_with_a_results_file_is_read_from_it_in_whole_lines() {
        let root = ide_core::testing::scratch("tests-run-file");
        let results = root.join("results.jsonl");
        let script = r#"printf '%s\n' '{"Action":"run","Package":"example.com/p","Test":"TestAdds"}' > results.jsonl
printf '%s' '{"Action":"pass","Package":"example.com/p","Test":"TestAdds"' >> results.jsonl
sleep 0.3
printf '%s\n' ',"Elapsed":0}' >> results.jsonl
sleep 0.3"#;
        let mut running = start(8, &command(&root, script, Some(results)), &env(), "go test", false).expect("the run");
        let (reports, ended) = poll_to_end(&mut running, Tool::Go, &root);
        assert_eq!(ended.ending, Some(Ending::Code(0)));
        assert!(!ended.restarted);
        assert!(last(&reports, "TestAdds").contains("Passed"), "{reports:?}");
    }

    #[test]
    fn a_listing_names_its_tests_once_it_ended_and_a_run_can_be_stopped() {
        let root = ide_core::testing::scratch("tests-run-list");
        let script = r#"echo '     Running unittests src/lib.rs (/t/deps/sample-0123456789abcdef)'
echo 'tests::adds: test'
echo 'tests::nested::inner: test'
sleep 0.3"#;
        let mut running = start(9, &command(&root, script, None), &env(), "cargo test --list", true).expect("the run");
        let (reports, ended) = poll_to_end(&mut running, Tool::Cargo, &root);
        assert!(reports.is_empty(), "a listing reports no outcomes");
        let names: Vec<String> = ended.tests.expect("the tests").into_iter().map(|t| t.id.name).collect();
        assert_eq!(names, ["tests::adds", "tests::nested::inner"]);

        let endless = r#"echo '     Running unittests src/lib.rs (/t/deps/sample-0123456789abcdef)'
echo 'test tests::fails ... FAILED'
trap "echo 'test tests::slow ... FAILED'; exit 101" TERM
sleep 30 & wait"#;
        let mut endless = start(10, &command(&root, endless, None), &env(), "endless", false).expect("the run");
        let mut before = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(20);
        while !last(&before, "tests::fails").contains("Failed") {
            assert!(
                Instant::now() < deadline,
                "the failure before the stop never came: {before:?}"
            );
            let mut polled = look(endless.look(Tool::Cargo, &root).expect("no poll has the run"));
            before.extend(outcomes(&endless, std::mem::take(&mut polled.reports)));
            endless.progress = Some(polled.progress);
            std::thread::sleep(Duration::from_millis(20));
        }
        endless.stopped = true;
        stop(endless.id);
        let (after, stopped) = poll_to_end(&mut endless, Tool::Cargo, &root);
        assert_ne!(stopped.ending, Some(Ending::Code(0)), "a stopped run did not pass");
        assert!(
            last(&after, "tests::slow").contains("Failed"),
            "stopping fails the test that ran: {after:?}"
        );
        assert!(
            !last(&outcomes(&endless, after), "tests::slow").contains("Failed"),
            "but that is no outcome of the test"
        );
    }

    #[test]
    fn an_ended_run_waits_for_the_rest_of_its_output_within_a_limit() {
        let reader = Arc::new(());
        let readers = Arc::downgrade(&reader);
        let seen = |since| Progress {
            ended: Some((Ending::Code(0), since)),
            ..Progress::default()
        };
        let now = Instant::now();
        let id = ProcessId(u64::MAX);
        assert_eq!(ended(id, &readers, &mut seen(now)), None, "a reader is not done");
        let long_ago = now.checked_sub(REST_OF_OUTPUT).unwrap();
        assert_eq!(
            ended(id, &readers, &mut seen(long_ago)),
            Some(Ending::Code(0)),
            "a process left behind may hold the output open for good"
        );
        drop(reader);
        assert_eq!(ended(id, &readers, &mut seen(now)), Some(Ending::Code(0)));
    }

    #[test]
    fn a_character_across_two_reads_stays_whole() {
        for text in [
            format!("{}ä\n", "a".repeat(8191)),
            format!("{}🎉", "a".repeat(8189)),
            "end".into(),
        ] {
            let output = Mutex::new(String::new());
            gather(Box::new(std::io::Cursor::new(text.clone().into_bytes())), &output);
            assert_eq!(*output.lock().unwrap(), text);
        }
        assert_eq!(
            whole_characters(b"a\xff"),
            2,
            "a byte no character has is not waited for"
        );
        assert_eq!(whole_characters(b"a\xc3"), 1);
    }

    #[test]
    fn a_program_is_found_on_the_path_a_child_sees() {
        let env = [
            ("PATH".to_string(), "/nonexistent".to_string()),
            ("PATH".to_string(), "/usr/bin:/bin".to_string()),
        ];
        assert_eq!(
            resolve("sh", &env),
            PathBuf::from("/bin/sh"),
            "the last PATH of the list wins"
        );
        assert_eq!(resolve("./gradlew", &env), PathBuf::from("./gradlew"));
        assert_eq!(resolve("no-such-tool", &env), PathBuf::from("no-such-tool"));
    }

    #[test]
    fn missing_results_are_told_once_the_run_ended_unless_the_tool_failed_before_writing_them() {
        let missing = std::io::Error::from(std::io::ErrorKind::NotFound);
        let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert_eq!(unread(None, &denied), None, "while it runs the file may still come");
        assert_eq!(unread(Some(Ending::Code(101)), &missing), None);
        assert!(unread(Some(Ending::Code(0)), &missing).is_some());
        assert!(unread(Some(Ending::Code(101)), &denied).is_some());
    }
}
