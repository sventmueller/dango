use std::sync::Barrier;

use super::*;

const SETTLED: Duration = Duration::from_secs(10);

fn entry(line: &str, folder: &str, previous: Option<&str>, started: u64) -> Entry {
    Entry {
        line: line.into(),
        folder: folder.into(),
        branch: Some("main".into()),
        previous: previous.map(Into::into),
        exit_code: Some(0),
        started,
    }
}

#[test]
fn the_history_survives_a_restart() {
    let dir = ide_core::testing::scratch("suggest-history");
    let path = dir.join("history.sqlite");
    let mut history = History::open(&path);
    history.record(entry("cargo test", "/p", None, now()));
    assert!(history.settle(SETTLED));
    drop(history);
    let history = History::open(&path);
    assert!(history.settle(SETTLED));
    assert_eq!(history.len(), 1);
    assert_eq!(history.search("cargo", 5), ["cargo test"]);
}

#[test]
fn a_run_a_panic_kept_out_of_the_indices_is_suggested_after_the_repair() {
    let history = History::in_memory();
    std::thread::scope(|scope| {
        let halfway = scope.spawn(|| {
            let mut memory = history.memory.lock().unwrap();
            let run = memory.shared(entry("cargo build", "/p", None, now()));
            memory.entries.push_back(run);
            panic!("before the indices took the run");
        });
        assert!(halfway.join().is_err());
    });
    let here = Context {
        folder: "/p".into(),
        branch: Some("main".into()),
        previous: None,
        exit_code: Some(0),
    };
    assert_eq!(history.suggest("cargo b", &here).as_deref(), Some("cargo build"));
    assert!(!history.memory.is_poisoned());
    assert_eq!(history.len(), 1);
}

/// Opening reads nothing on the calling thread, the main one in the app: the file's commands come in from the disk
/// lane, after those recorded meanwhile, which are written after them.
#[test]
fn the_file_is_read_on_the_disk_lane_and_joins_what_was_recorded_meanwhile() {
    let dir = ide_core::testing::scratch("suggest-history-lane");
    let path = dir.join("history.sqlite");
    let mut first = History::open(&path);
    for line in ["ls", "pwd", "make"] {
        first.record(entry(line, "/p", None, now()));
    }
    assert!(first.settle(SETTLED));
    drop(first);
    let gate = Arc::new(Barrier::new(2));
    let held = gate.clone();
    DISK.try_run(move || {
        held.wait();
    })
    .unwrap();
    let mut history = History::open(&path);
    assert!(history.is_empty(), "nothing is read before the disk lane gets to it");
    history.record(entry("cargo build", "/p", None, now()));
    gate.wait();
    assert!(history.settle(SETTLED));
    assert_eq!(history.search("", 10), ["cargo build", "make", "pwd", "ls"]);
    drop(history);
    let again = History::open(&path);
    assert!(again.settle(SETTLED));
    assert_eq!(again.len(), 4, "the one recorded meanwhile is in the file once");
}

#[test]
fn the_file_keeps_only_the_newest_and_a_failed_write_says_so() {
    let dir = ide_core::testing::scratch("suggest-history-prune");
    let mut connection = connect(&dir.join("history.sqlite")).unwrap();
    let batch: Vec<Entry> = (0..10).map(|n| entry(&format!("echo {n}"), "/p", None, n)).collect();
    write(&mut connection, &batch).unwrap();
    assert_eq!(prune(&connection, 4).unwrap(), 6);
    let kept: Vec<String> = read(&connection, 100).unwrap().into_iter().map(|e| e.line).collect();
    assert_eq!(kept, ["echo 6", "echo 7", "echo 8", "echo 9"]);
    assert_eq!(prune(&connection, 4).unwrap(), 0);
    connection.execute_batch("DROP TABLE commands;").unwrap();
    assert!(write(&mut connection, &batch).is_err());
}

fn overfill() -> (History, Duration) {
    let mut history = History::in_memory();
    let now = now();
    let started = Instant::now();
    for n in 0..(IN_MEMORY + 100_000) as u64 {
        history.record(entry(&format!("echo {n}"), "/p", None, now - 300_000 + n));
    }
    (history, started.elapsed())
}

#[test]
fn a_full_history_forgets_its_oldest() {
    let (history, _) = overfill();
    assert_eq!(history.len(), IN_MEMORY);
    assert!(history.search("echo 99999", 1).is_empty(), "forgotten");
    assert_eq!(history.search("echo 149999", 1), ["echo 149999"]);
}

/// Once the history is full each command forgets the oldest at once, rather than moving all the others up.
#[test]
#[ignore = "a timing budget (E25), run by make perf on an idle Mac"]
fn budget_a_full_history_forgets_its_oldest_at_once() {
    let (history, took) = overfill();
    ide_core::perf::durations("ide-suggest: 150 000 commands into a full history", &[took]);
    assert!(took < Duration::from_secs(3), "{took:?}");
    assert_eq!(history.len(), IN_MEMORY);
}

#[test]
fn suggestions_prefer_this_folder_and_the_next_command_follows_the_previous() {
    let mut history = History::in_memory();
    let now = now();
    history.record(entry("git status", "/a", None, now - 100));
    history.record(entry("git stash", "/b", None, now - 50));
    history.record(entry("git add -A", "/a", Some("git status"), now - 40));
    history.record(entry("git commit", "/a", Some("git add -A"), now - 30));
    history.record(entry("git commit", "/a", Some("git add -A"), now - 20));
    let here = Context {
        folder: "/a".into(),
        branch: Some("main".into()),
        previous: Some("git add -A".into()),
        exit_code: Some(0),
    };
    assert_eq!(history.suggest("git st", &here).as_deref(), Some("git status"));
    assert_eq!(history.next_command(&here).as_deref(), Some("git commit"));
    assert_eq!(history.suggest("", &here), None);
    assert_eq!(history.suggest("git status", &here), None, "nothing to add");
}

/// Every run weighed one by one, newest first, as the history ranked before it kept its runs by line: each line's
/// score.
fn weighed_one_by_one(
    entries: &[Entry],
    context: &Context,
    now: u64,
    accept: impl Fn(&str) -> bool,
) -> HashMap<String, f64> {
    let mut scores: HashMap<String, f64> = HashMap::new();
    for entry in entries.iter().rev().take(WEIGHED) {
        if !accept(&entry.line) {
            continue;
        }
        let age = now.saturating_sub(entry.started) as f64;
        let mut weight = 0.5f64.powf(age / (7.0 * 24.0 * 3600.0));
        if entry.folder == context.folder {
            weight *= 3.0;
        }
        if entry.branch.is_some() && entry.branch == context.branch {
            weight *= 1.5;
        }
        if entry.previous.is_some() && entry.previous == context.previous {
            weight *= 2.0;
        }
        if entry.exit_code.is_some_and(|code| code != 0) {
            weight *= 0.3;
        }
        *scores.entry(entry.line.clone()).or_insert(0.0) += weight;
    }
    scores
}

fn best_of(scores: &HashMap<String, f64>) -> Option<String> {
    scores
        .iter()
        .max_by(|a, b| a.1.total_cmp(b.1).then_with(|| b.0.len().cmp(&a.0.len())))
        .map(|(line, _)| line.clone())
}

/// Whether `scores` are `expected` but for one factor that every score shares, the time the weights are kept at.
fn in_proportion(scores: &[(String, f64)], expected: &HashMap<String, f64>) -> bool {
    let share = scores
        .first()
        .and_then(|(line, score)| Some(score / expected.get(line)?));
    scores.len() == expected.len()
        && scores.iter().all(|(line, score)| {
            expected
                .get(line)
                .zip(share)
                .is_some_and(|(expected, share)| (score / expected / share - 1.0).abs() < 1e-9)
        })
}

/// The index weighs every line as weighing every run did, past the runs it weighs and the commands it keeps.
#[test]
fn the_index_ranks_as_weighing_every_run_did() {
    let lines: Vec<String> = [
        "git status",
        "git stash",
        "git switch",
        "git show",
        "ls -la",
        "ls",
        "make test",
    ]
    .iter()
    .map(ToString::to_string)
    .chain((0..40).map(|n| format!("git st{n}")))
    .collect();
    let mut dice = ide_core::testing::Dice::new(7);
    let mut next = |below: usize| dice.below(below);
    let now = now();
    let count = IN_MEMORY + 5_000;
    let mut history = History::in_memory();
    let mut all = Vec::new();
    for n in 0..count {
        let previous = match next(10) {
            0..=6 => Some("cd x".to_string()),
            7 | 8 => Some(lines[next(lines.len())].clone()),
            _ => None,
        };
        let entry = Entry {
            line: lines[next(lines.len())].clone(),
            folder: format!("/p/{}", next(6)).into(),
            branch: [Some("main".to_string()), Some("dev".to_string()), None][next(3)].clone(),
            previous,
            exit_code: [Some(0), Some(0), Some(1), None][next(4)],
            started: now - (count - n) as u64 * 97,
        };
        all.push(entry.clone());
        history.record(entry);
    }
    let kept = &all[all.len() - IN_MEMORY..];
    let memory = history.memory.lock_ignoring_poison();
    for folder in ["/p/0", "/p/3", "/elsewhere"] {
        for previous in [Some("cd x"), Some("git status"), Some("ls"), None] {
            let context = Context {
                folder: folder.into(),
                branch: Some("dev".into()),
                previous: previous.map(Into::into),
                exit_code: Some(0),
            };
            for prefix in ["g", "git s", "git st", "git st1", "l", "ls", "m", "x"] {
                let expected =
                    weighed_one_by_one(kept, &context, now, |line| line.starts_with(prefix) && line != prefix);
                let scores = memory.recent.scores_starting(prefix, &context);
                assert!(
                    in_proportion(&scores, &expected),
                    "{prefix} in {folder} after {previous:?}"
                );
                assert_eq!(memory.recent.best_starting(prefix, &context), best_of(&expected));
            }
            let Some(previous) = previous else { continue };
            let followers: Vec<Entry> = kept
                .iter()
                .filter(|entry| {
                    entry.previous.as_deref() == Some(previous) && entry.exit_code.is_none_or(|code| code == 0)
                })
                .cloned()
                .collect();
            let expected = weighed_one_by_one(&followers, &context, now, |line| line != previous);
            let index = &memory.followers[previous].index;
            let scores: Vec<(String, f64)> = index
                .scores_starting("", &context)
                .into_iter()
                .filter(|(line, _)| line != previous)
                .collect();
            assert!(in_proportion(&scores, &expected), "after {previous} in {folder}");
            assert_eq!(index.best_except(previous, &context), best_of(&expected));
        }
    }
}

const TOKEN: &str = "ghp_abcdefghijklmnopqrstuvwxyz0123456789";
const BEARER: &str = "Zm9vYmFyYmF6cXV4MTIz";

/// Whether any file in `dir`, the database, its journal and its log, holds `secret`.
fn on_disk(dir: &Path, secret: &str) -> bool {
    std::fs::read_dir(dir).unwrap().flatten().any(|file| {
        std::fs::read(file.path()).is_ok_and(|bytes| bytes.windows(secret.len()).any(|part| part == secret.as_bytes()))
    })
}

/// A command's secrets reach neither the file nor the memory, and a suggestion ends before a masked one, so that taking
/// it never types the mask.
#[test]
fn secrets_are_masked_before_they_are_kept_and_a_suggestion_stops_at_one() {
    let dir = ide_core::testing::scratch("suggest-history-secrets");
    let path = dir.join("history.sqlite");
    let export = format!("export GITHUB_TOKEN={TOKEN}");
    let curl = format!("curl -H \"Authorization: Bearer {BEARER}\" https://example.com/api");
    let mut history = History::open(&path);
    history.record(entry(&export, "/p", None, now()));
    history.record(entry(&curl, "/p", Some(&export), now()));
    assert!(history.settle(SETTLED));
    assert!(history.search(TOKEN, 5).is_empty() && history.search(BEARER, 5).is_empty());
    drop(history);
    assert!(!on_disk(&dir, TOKEN), "the token is in the file");
    assert!(!on_disk(&dir, BEARER), "the bearer token is in the file");
    let history = History::open(&path);
    assert!(history.settle(SETTLED));
    let masked = ide_core::redact::MASK;
    assert_eq!(history.search("export", 5), [format!("export GITHUB_TOKEN={masked}")]);
    let here = Context {
        folder: "/p".into(),
        branch: Some("main".into()),
        previous: Some(export),
        exit_code: Some(0),
    };
    assert_eq!(
        history.suggest("export G", &here).as_deref(),
        Some("export GITHUB_TOKEN=")
    );
    assert_eq!(
        history.suggest("export GITHUB_TOKEN=", &here),
        None,
        "nothing to add before the secret"
    );
    assert_eq!(
        history.next_command(&here).as_deref(),
        Some("curl -H \"Authorization: Bearer "),
        "what follows is learnt from the masked command"
    );
}

/// A file an older version wrote holds its commands as they ran; the first start that reads it masks their secrets in
/// it, with nothing of them left in the file's free pages or its log.
#[test]
fn commands_an_older_version_stored_unmasked_are_masked_in_the_file() {
    let dir = ide_core::testing::scratch("suggest-history-older");
    let path = dir.join("history.sqlite");
    {
        let mut connection = connect(&path).unwrap();
        let older = [
            entry(&format!("export GITHUB_TOKEN={TOKEN}"), "/p", None, now()),
            entry("ls", "/p", Some(&format!("export GITHUB_TOKEN={TOKEN}")), now()),
            entry("make", "/p", Some("ls"), now()),
        ];
        write(&mut connection, &older).unwrap();
        connection.pragma_update(None, "user_version", 0).unwrap();
    }
    assert!(on_disk(&dir, TOKEN));
    let history = History::open(&path);
    assert!(history.settle(SETTLED));
    assert_eq!(history.len(), 3);
    assert!(history.search(TOKEN, 5).is_empty());
    drop(history);
    assert!(!on_disk(&dir, TOKEN), "the older rows still hold the token");
}

#[test]
fn a_command_that_cannot_be_read_hides_no_other_and_keeps_the_file_from_counting_as_masked() {
    let dir = ide_core::testing::scratch("suggest-history-unread");
    let path = dir.join("history.sqlite");
    let mut connection = connect(&path).unwrap();
    let older = [
        entry(&format!("export GITHUB_TOKEN={TOKEN}"), "/p", None, now()),
        entry("ls", "/p", None, now()),
    ];
    write(&mut connection, &older).unwrap();
    connection
        .execute(
            "INSERT INTO commands (line, folder, started) VALUES (x'ff', '/p', 1)",
            [],
        )
        .unwrap();
    connection.pragma_update(None, "user_version", 0).unwrap();
    assert_eq!(mask_stored(&mut connection).unwrap(), 1);
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 0);
    let lines: Vec<String> = read(&connection, 10)
        .unwrap()
        .into_iter()
        .map(|entry| entry.line.to_string())
        .collect();
    assert_eq!(lines.len(), 2);
    assert!(!lines[0].contains(TOKEN) && lines[1] == "ls", "{lines:?}");
}

/// The memory holds each line, folder and branch once however many runs have it, the line a run followed being the same
/// string as that line's own runs, and lets go of it with the last run kept that has it.
#[test]
fn each_distinct_string_is_held_once_and_goes_with_its_last_run() {
    let mut history = History::in_memory();
    let now = now();
    for n in 0..1000u64 {
        history.record(entry("make", "/p", Some("make"), now - 200_000 + n));
    }
    {
        let memory = history.memory.lock_ignoring_poison();
        assert_eq!(memory.texts.len(), 2, "the line and the branch");
        assert_eq!(memory.folders.len(), 1);
        let (first, last) = (&memory.entries[0], &memory.entries[999]);
        assert!(Arc::ptr_eq(&first.folder, &last.folder));
        assert!(Arc::ptr_eq(&first.line, &last.line));
        assert!(Arc::ptr_eq(&first.line, first.previous.as_ref().unwrap()));
    }
    for n in 0..IN_MEMORY as u64 {
        history.record(entry(
            &format!("echo {n}"),
            &format!("/q/{n}"),
            Some("ls"),
            now - 100_000 + n,
        ));
    }
    let memory = history.memory.lock_ignoring_poison();
    assert_eq!(memory.entries.len(), IN_MEMORY);
    assert_eq!(memory.folders.len(), IN_MEMORY, "`/p` went with its runs");
    assert_eq!(
        memory.texts.len(),
        IN_MEMORY + 2,
        "the lines, `main` and `ls`; `make` went"
    );
}
