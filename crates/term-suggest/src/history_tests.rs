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
    let dir = term_base::testing::scratch("suggest-history");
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

/// Opening reads nothing on the calling thread, the main one in the app: the file's commands come in from the disk
/// lane, after those recorded meanwhile, which are written after them.
#[test]
fn the_file_is_read_on_the_disk_lane_and_joins_what_was_recorded_meanwhile() {
    let dir = term_base::testing::scratch("suggest-history-lane");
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
    let dir = term_base::testing::scratch("suggest-history-prune");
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

/// Once the history is full each command forgets the oldest at once, rather than moving all the others up.
#[test]
fn a_full_history_forgets_its_oldest_at_once() {
    let mut history = History::in_memory();
    let now = now();
    let started = Instant::now();
    for n in 0..(IN_MEMORY + 100_000) as u64 {
        history.record(entry(&format!("echo {n}"), "/p", None, now - 300_000 + n));
    }
    assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
    assert_eq!(history.len(), IN_MEMORY);
    assert!(history.search("echo 99999", 1).is_empty(), "forgotten");
    assert_eq!(history.search("echo 149999", 1), ["echo 149999"]);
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
    let mut seed: u64 = 7;
    let mut next = |below: usize| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(seed >> 33).unwrap_or(0) % below
    };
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
                .filter(|entry| entry.follows() == Some(previous))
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
