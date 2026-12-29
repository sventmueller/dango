use std::path::Path;

use ide_ci::Auth;
use ide_companion::Device;

use super::*;
use crate::testing::{Server, identity};

/// The iPhone without a command.
fn by() -> By<'static> {
    By {
        key: None,
        actor: ide_thread::actor::Actor::of(ide_thread::actor::PHONE),
        sent: None,
        spoken: false,
    }
}

#[test]
fn a_job_id_names_its_run_and_job() {
    assert_eq!(job_ids("12-34"), Ok((12, 34)));
    let gone = Explained(t("Den CI-Lauf gibt es nicht mehr. Bitte neu laden.").to_owned());
    assert_eq!(job_ids("12"), Err(gone.clone()));
    assert_eq!(job_ids("a-1"), Err(gone.clone()));
    assert_eq!((run_id("12"), run_id("12-34")), (Ok(12), Err(gone)));
}

#[test]
fn ci_states_map_onto_what_the_iphone_shows() {
    assert_eq!(status(State::Failed), Status::Failed);
    assert_eq!(status(State::Running), Status::Running);
    assert_eq!(status(State::Manual), Status::Waiting);
    assert_eq!(status(State::Success), Status::Idle);
    assert_eq!(word(State::Failed), t("fehlgeschlagen"));
}

#[test]
fn a_skipped_run_or_job_reaches_the_iphone_as_skipped_rather_than_success() {
    assert_eq!(
        (status(State::Skipped), end(State::Skipped)),
        (Status::Idle, CiEnd::Skipped)
    );
    assert_eq!(end(State::Cancelled), CiEnd::Cancelled);
    assert_eq!(end(State::Neutral), CiEnd::Neutral);
    assert_eq!(end(State::Success), CiEnd::Success);
    let skipped = Job {
        id: 51,
        run: 5,
        name: "contract".into(),
        stage: None,
        state: State::Skipped,
        url: String::new(),
        started: None,
        finished: None,
        steps: Vec::new(),
    };
    let run = Run {
        id: 5,
        name: "Newest Claude CLI".into(),
        state: State::Skipped,
        url: String::new(),
        branch: Some("main".into()),
        sha: "d7a8b2f2a8c2".into(),
        event: None,
        number: 25,
        created: None,
        updated: None,
    };
    let view = run_view(&run, &Ok(vec![skipped]), SERVER);
    assert_eq!(view.end, CiEnd::Skipped);
    assert_eq!(view.jobs[0].end, CiEnd::Skipped);
    assert_eq!(view.at, None);
    let before_1970 = Run {
        created: Some(-5),
        ..run
    };
    assert_eq!(run_view(&before_1970, &Ok(Vec::new()), SERVER).at, None);
}

#[test]
fn an_untrusted_folder_does_not_talk_to_the_service() {
    let scratch = ide_core::testing::Scratch::new("server-ci-untrusted");
    let hub = Server::new();
    hub.tabs().list_for_test(scratch.path(), false);
    let workspace = identity(Device::Linux).ids().workspace(scratch.path());
    let runs = Action::Fetch(Want::Ci { workspace });
    assert_eq!(
        carry_out(&hub, &identity(Device::Linux), &[], &runs, &by()),
        Some(refused(not_trusted()))
    );
}

#[test]
fn a_repository_without_a_remote_has_no_ci() {
    let scratch = ide_core::testing::Scratch::new("server-ci-no-remote");
    let work = scratch.path();
    let git = |args: &[&str]| {
        let done = std::process::Command::new("git")
            .args(args)
            .current_dir(work)
            .output()
            .unwrap();
        assert!(done.status.success());
    };
    git(&["init", "-q", "-b", "main"]);
    let hub = Server::new();
    hub.tabs().list_for_test(work, true);
    let workspace = identity(Device::Linux).ids().workspace(work);
    let runs = Action::Fetch(Want::Ci { workspace });
    assert_eq!(
        carry_out(&hub, &identity(Device::Linux), &[], &runs, &by()),
        Some(refused(t("Das Repository hat kein Remote.")))
    );
    assert_eq!(summary(&hub, work), None);
}

/// Runs git with `args` in `dir`, without the user's configuration, and asserts it succeeded.
fn git(dir: &Path, args: &[&str]) {
    let done = std::process::Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&done.stderr)
    );
}

fn hub_holding(folder: &Path) -> Arc<Server> {
    let hub = Server::new();
    hub.tabs().list_for_test(folder, true);
    hub
}

#[test]
fn a_workspace_the_server_does_not_have_open_or_another_action_is_not_for_ci() {
    let hub = Server::new();
    let runs = Action::Fetch(Want::Ci {
        workspace: "nowhere".into(),
    });
    assert_eq!(
        carry_out(&hub, &identity(Device::Linux), &[], &runs, &by()),
        Some(refused(t("Der Arbeitsbereich ist auf dem Server nicht mehr offen.")))
    );
    let git = Action::Fetch(Want::Git {
        workspace: "nowhere".into(),
    });
    assert_eq!(carry_out(&hub, &identity(Device::Linux), &[], &git, &by()), None);
}

#[test]
fn a_remote_of_no_known_service_has_no_ci_and_a_repository_without_a_commit_none_yet() {
    let scratch = ide_core::testing::Scratch::new("server-ci-unknown");
    let work = scratch.path();
    git(work, &["init", "-q", "-b", "main"]);
    git(
        work,
        &["remote", "add", "origin", "https://example.com/acme/widget.git"],
    );
    let hub = hub_holding(work);
    let workspace = identity(Device::Linux).ids().workspace(work);
    let runs = Action::Fetch(Want::Ci {
        workspace: workspace.clone(),
    });
    assert_eq!(
        carry_out(&hub, &identity(Device::Linux), &[], &runs, &by()),
        Some(refused(t("Das Repository hat noch keinen Commit.")))
    );
    git(work, &["commit", "-q", "--allow-empty", "-m", "first"]);
    let unknown = Handled::Refused(Unavailable::Unknown("example.com".into()).to_string());
    let actions = [
        runs,
        Action::Fetch(Want::JobLog {
            workspace: workspace.clone(),
            job: "5-51".into(),
        }),
        Action::RerunCi {
            workspace: workspace.clone(),
            run: "5".into(),
        },
        Action::FixCi {
            workspace,
            job: "5-51".into(),
        },
    ];
    for action in actions {
        assert_eq!(
            carry_out(&hub, &identity(Device::Linux), &[], &action, &by()),
            Some(unknown.clone()),
            "{action:?}"
        );
    }
    assert_eq!(summary(&hub, work), None);
}

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";
const API: &str = "https://api.github.com/repos/acme/widget/actions";

/// Finds no token anywhere.
struct NoTools;

impl ide_ci::Commands for NoTools {
    fn run(&self, _: &str, _: &[&str]) -> Option<ide_ci::Printed> {
        None
    }
}

/// The CI of `acme/widget` on GitHub at [`SHA`] on `main`, answered by `recorded` and without a token.
fn github(recorded: ide_ci::Recorded) -> FolderCi {
    asked_through(Arc::new(recorded))
}

fn asked_through(recorded: Arc<ide_ci::Recorded>) -> FolderCi {
    let auth = Auth::new(Arc::new(ide_ci::Memory::default()), Arc::new(NoTools), Vec::new());
    FolderCi::open(
        &auth,
        &[],
        recorded,
        "https://github.com/acme/widget.git",
        Some("main"),
        SHA,
    )
    .unwrap()
}

/// Run 5 of [`SHA`], whose job 51 failed and job 52 was skipped; job 51's log says why, answered with `status`.
fn recorded(status: u16) -> ide_ci::Recorded {
    answering(
        status,
        "running 2 tests\ntest parses ... ok\ntest exports ... FAILED\nerror: test failed, assertion failed: rows == 2\n",
    )
}

/// The answers of [`recorded`] with `log` as job 51's log.
fn logged(log: &str) -> ide_ci::Recorded {
    answering(200, log)
}

fn answering(status: u16, log: &str) -> ide_ci::Recorded {
    use ide_ci::Method::Get;
    let runs = format!(
        r#"{{"workflow_runs":[{{"id":5,"name":"CI","run_number":25,"status":"completed","conclusion":"failure","head_branch":"main","head_sha":"{SHA}","html_url":"https://github.com/acme/widget/actions/runs/5","created_at":"2026-11-09T12:00:00Z"}}]}}"#
    );
    let jobs = r#"{"jobs":[
        {"id":51,"run_id":5,"name":"test","status":"completed","conclusion":"failure",
         "steps":[{"name":"cargo test","number":1,"status":"completed","conclusion":"failure"}]},
        {"id":52,"run_id":5,"name":"deploy","status":"completed","conclusion":"skipped"}]}"#;
    ide_ci::Recorded::new()
        .answer(Get, &format!("{API}/runs?head_sha={SHA}&per_page=30"), 200, &runs, &[])
        .answer(
            Get,
            &format!("{API}/runs/5/jobs?filter=latest&per_page=100"),
            200,
            jobs,
            &[],
        )
        .answer(Get, &format!("{API}/jobs/51/logs"), status, log, &[])
        .answer(Get, &format!("{API}/jobs/52/logs"), 404, "", &[])
}

#[test]
fn the_iphone_lists_the_runs_of_the_branch_with_their_jobs() {
    let ci = github(recorded(200));
    let Ok(Detail::Ci(view)) = runs(&ci, SERVER) else {
        panic!("no CI view");
    };
    assert_eq!(view.branch, "main");
    assert_eq!(view.reason, None);
    let [run] = &view.runs[..] else {
        panic!("one run: {:?}", view.runs);
    };
    assert_eq!(
        (run.id.as_str(), run.title.as_str(), run.commit.as_str()),
        ("5", "CI #25", "01234567")
    );
    assert_eq!((run.status, run.end), (Status::Failed, CiEnd::Success));
    assert!(run.at.is_some_and(|at| at % 1000 == 0), "milliseconds: {:?}", run.at);
    let jobs: Vec<_> = run.jobs.iter().map(|job| (job.id.as_str(), job.end)).collect();
    assert_eq!(jobs, [("5-51", CiEnd::Success), ("5-52", CiEnd::Skipped)]);
}

#[test]
fn a_branch_without_runs_says_so() {
    let Detail::Ci(view) = view(None, &[], SERVER) else {
        panic!("no CI view");
    };
    assert_eq!(view.branch, "");
    assert!(view.runs.is_empty());
    assert_eq!(
        view.reason.as_deref(),
        Some(t("Für diesen Branch gibt es keine CI-Läufe."))
    );
}

#[test]
fn a_jobs_log_reaches_the_iphone_with_its_failure_and_a_skipped_job_says_why_it_has_none() {
    let ci = github(recorded(200));
    let Ok(Detail::Text(failed)) = log(&ci, (5, 51), SERVER) else {
        panic!("no log");
    };
    assert_eq!(failed.title, "test");
    assert!(
        failed.lines.iter().any(|line| line.contains("assertion failed")),
        "{:?}",
        failed.lines
    );
    assert_eq!(failed.reason, None);
    let Ok(Detail::Text(skipped)) = log(&ci, (5, 52), SERVER) else {
        panic!("no log");
    };
    assert!(skipped.lines.is_empty());
    assert_eq!(
        skipped.reason.as_deref(),
        Some(t("Der Job wurde übersprungen und hat kein Log."))
    );
    assert_eq!(
        log(&ci, (5, 99), SERVER),
        Err(Explained("not found: job 99".to_owned()))
    );
}

#[test]
fn a_log_reaches_the_iphone_with_its_private_key_masked() {
    let raw = "step one\n-----BEGIN RSA PRIVATE KEY-----\nsecretbody\n-----END RSA PRIVATE KEY-----\n##[error]boom";
    let Ok(Detail::Text(tail)) = log(&github(logged(raw)), (5, 51), SERVER) else {
        panic!("no log");
    };
    assert!(!tail.truncated);
    assert_eq!(tail.lines.len(), 5);
    assert_eq!(tail.lines[0], "step one");
    assert_eq!(tail.lines[2], ide_core::redact::MASK);
    assert_eq!(tail.lines[4], "Error: boom");
    let Attachment::External { text, .. } = failure(&github(logged(raw)), (5, 51), SERVER).unwrap().log else {
        panic!("the log goes along as outside text");
    };
    assert!(!text.contains("secretbody"), "{text}");
}

#[test]
fn a_long_log_keeps_its_end_and_says_it_was_cut() {
    let raw: Vec<String> = (0..=LOG_LINES).map(|n| format!("line {n}")).collect();
    let Ok(Detail::Text(tail)) = log(&github(logged(&raw.join("\n"))), (5, 51), SERVER) else {
        panic!("no log");
    };
    assert!(tail.truncated);
    assert_eq!(tail.lines.len(), LOG_LINES);
    assert_eq!(tail.lines[0], "line 1");
    assert_eq!(tail.lines[LOG_LINES - 1], format!("line {LOG_LINES}"));
}

#[test]
fn the_iphone_gets_only_the_ten_newest_runs_and_why_a_runs_jobs_are_missing() {
    let many: Vec<String> = (1..=12)
        .map(|id| {
            format!(
                r#"{{"id":{id},"name":"CI","run_number":{id},"status":"completed","conclusion":"failure","head_sha":"{SHA}","html_url":"u"}}"#
            )
        })
        .collect();
    let many = format!(r#"{{"workflow_runs":[{}]}}"#, many.join(","));
    let recorded = ide_ci::Recorded::new()
        .answer(
            ide_ci::Method::Get,
            &format!("{API}/runs?head_sha={SHA}&per_page=30"),
            200,
            &many,
            &[],
        )
        .answer(
            ide_ci::Method::Get,
            &format!("{API}/runs/12/jobs?filter=latest&per_page=100"),
            500,
            "down",
            &[],
        );
    let Ok(Detail::Ci(view)) = runs(&github(recorded), SERVER) else {
        panic!("no CI view");
    };
    let ids: Vec<_> = view.runs.iter().map(|run| run.id.parse::<u64>().unwrap()).collect();
    assert_eq!(ids, (3..=12).rev().collect::<Vec<_>>());
    assert!(view.runs[0].jobs.is_empty() && view.reason.is_none());
    let why = view.runs[0].jobs_reason.as_deref().unwrap_or_default();
    assert!(why.contains("500"), "{why}");
}

#[test]
fn what_the_service_does_not_give_is_refused_in_the_hosts_words() {
    let words: Words = |_| "in words".to_owned();
    let ci = github(ide_ci::Recorded::new());
    let why = Explained("in words".to_owned());
    assert_eq!(runs(&ci, words), Err(why.clone()));
    assert_eq!(log(&ci, (5, 51), words), Err(why.clone()));
    assert_eq!(rerun(&ci, 5, words), Err(why.clone()));
    assert_eq!(failure(&ci, (5, 51), words), Err(why.clone()));
    assert_eq!(failure(&github(recorded(500)), (5, 51), words), Err(why));
}

#[test]
fn a_rerun_starts_the_failed_jobs_of_the_run_without_asking_for_its_jobs() {
    let url = format!("{API}/runs/5/rerun-failed-jobs");
    let recorded = Arc::new(recorded(200).answer(ide_ci::Method::Post, &url, 201, "", &[]));
    let ci = asked_through(recorded.clone());
    assert_eq!(rerun(&ci, 5, SERVER), Ok(()));
    let asked = recorded.asked();
    assert_eq!(asked.len(), 2, "the runs, then the rerun");
    assert!(asked[1].method == ide_ci::Method::Post && asked[1].url == url);
    assert_eq!(rerun(&ci, 6, SERVER), Err(Explained("not found: run 6".to_owned())));
}

#[test]
fn an_agent_gets_the_job_the_run_the_forge_and_the_failing_part_of_the_log() {
    let ci = github(logged("compiling\n##[error]tests failed\nafter"));
    let failure = failure(&ci, (5, 51), SERVER).unwrap();
    for part in ["„test“", "„CI #25“", "(github.com · acme/widget)"] {
        assert!(failure.draft.contains(part), "{part} in {}", failure.draft);
    }
    assert_eq!(
        failure.log,
        Attachment::External {
            label: tf("CI-Log: {}", &["test"]),
            source: "an excerpt of the log of the CI job \"test\" (CI #25)".to_owned(),
            text: "compiling\nError: tests failed\nafter".to_owned(),
        }
    );
}

#[test]
fn a_failure_goes_to_an_agent_only_with_its_job_and_log() {
    let hub = Server::new();
    let me = identity(Device::Linux);
    let ci = github(recorded(200));
    let found = failure(&ci, (5, 51), SERVER).unwrap();
    assert_eq!(
        fix(&hub, &me, &[], "gone", found, &by()),
        refused(t("Der Arbeitsbereich ist auf dem Server nicht mehr offen.")),
        "the excerpt was made, but the workspace closed meanwhile"
    );
    assert!(failure(&ci, (5, 99), SERVER).is_err());
    assert!(failure(&ci, (6, 51), SERVER).is_err());
    let Err(Explained(why)) = failure(&github(recorded(500)), (5, 51), SERVER) else {
        panic!("a log the service did not give starts no agent");
    };
    assert!(why.contains("500"), "{why}");
}

#[test]
fn every_state_has_its_word() {
    let words: Vec<_> = [
        State::Queued,
        State::Running,
        State::Success,
        State::Failed,
        State::Cancelled,
        State::Skipped,
        State::Manual,
        State::Neutral,
    ]
    .into_iter()
    .map(word)
    .collect();
    assert_eq!(
        words,
        [
            "wartet",
            "läuft",
            "erfolgreich",
            "fehlgeschlagen",
            "abgebrochen",
            "übersprungen",
            "wartet auf Start von Hand",
            "ohne Ergebnis"
        ]
    );
    assert_eq!(status(State::Queued), Status::Running);
    assert_eq!(end(State::Failed), CiEnd::Success);
}

#[test]
fn a_short_log_that_ends_after_its_error_says_it_was_cut() {
    let mut raw = vec!["a".to_string(), "##[error]boom".to_string()];
    raw.extend((0..20).map(|n| format!("tidy {n}")));
    let Ok(Detail::Text(tail)) = log(&github(logged(&raw.join("\n"))), (5, 51), SERVER) else {
        panic!("no log");
    };
    assert!(tail.lines.len() < raw.len());
    assert!(tail.truncated);
}
