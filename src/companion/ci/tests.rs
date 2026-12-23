use std::path::PathBuf;
use std::sync::Arc;

use ide_ci::{Method, Recorded};
use ide_companion::Status;

use super::*;

const API: &str = "https://api.github.com/repos/acme/widget";

fn job(id: u64, run: u64, state: ide_ci::State) -> Job {
    Job {
        id,
        run,
        name: format!("job {id}"),
        stage: None,
        state,
        url: String::new(),
        started: None,
        finished: None,
        steps: Vec::new(),
    }
}

fn run(created: Option<i64>) -> Run {
    Run {
        id: 7,
        name: "CI".into(),
        state: ide_ci::State::Running,
        url: String::new(),
        branch: Some("main".into()),
        sha: "0123456789abcdef".into(),
        event: None,
        number: 12,
        created,
        updated: None,
    }
}

fn client(recorded: &Arc<Recorded>) -> Client {
    let forge = ide_ci::candidates("git@github.com:acme/widget.git", &[]).remove(0);
    let transport: Arc<dyn ide_ci::Transport> = recorded.clone();
    Client::new(forge, None, transport)
}

/// GitHub's list of workflow runs, each `(id, number, created)`.
fn runs_json(runs: &[(u64, u64, Option<&str>)]) -> String {
    let runs: Vec<serde_json::Value> = runs
        .iter()
        .map(|(id, number, created)| {
            serde_json::json!({
                "id": id,
                "name": "CI",
                "run_number": number,
                "status": "completed",
                "conclusion": "failure",
                "head_sha": "abc123",
                "head_branch": "main",
                "html_url": "https://github.com/acme/widget",
                "created_at": created,
            })
        })
        .collect();
    serde_json::json!({ "workflow_runs": runs }).to_string()
}

/// GitHub's list of the jobs of run 7, each `(id, conclusion)`.
fn jobs_json(jobs: &[(u64, &str)]) -> String {
    let jobs: Vec<serde_json::Value> = jobs
        .iter()
        .map(|(id, conclusion)| {
            serde_json::json!({
                "id": id,
                "run_id": 7,
                "name": format!("job {id}"),
                "status": "completed",
                "conclusion": conclusion,
            })
        })
        .collect();
    serde_json::json!({ "jobs": jobs }).to_string()
}

fn by_commit() -> String {
    format!("{API}/actions/runs?head_sha=abc123&per_page=30")
}

fn jobs_of_7() -> String {
    format!("{API}/actions/runs/7/jobs?filter=latest&per_page=100")
}

fn log_of(job: u64) -> String {
    format!("{API}/actions/jobs/{job}/logs")
}

fn ids(runs: &[Run]) -> Vec<u64> {
    runs.iter().map(|run| run.id).collect()
}

#[test]
fn a_job_id_names_its_run() {
    let job = job(42, 7, ide_ci::State::Failed);
    assert_eq!(parse_job(&job_id(&job)), Some((7, 42)));
    assert_eq!(parse_job("7"), None);
    assert_eq!(parse_job("a-1"), None);
}

#[test]
fn a_run_shows_its_name_number_short_commit_and_jobs() {
    let jobs = vec![job(1, 7, ide_ci::State::Success), job(2, 7, ide_ci::State::Manual)];
    let view = run_view(&run(Some(1_700_000_000)), Ok(jobs));
    assert_eq!(view.id, "7");
    assert_eq!(view.title, "CI #12");
    assert_eq!(view.status, Status::Running);
    assert_eq!(view.commit, "01234567");
    assert_eq!(view.at, Some(1_700_000_000_000), "in milliseconds");
    let shown: Vec<(&str, &str, Status)> = view
        .jobs
        .iter()
        .map(|job| (job.id.as_str(), job.name.as_str(), job.status))
        .collect();
    assert_eq!(
        shown,
        vec![("7-1", "job 1", Status::Idle), ("7-2", "job 2", Status::Waiting)]
    );
}

#[test]
fn a_skipped_run_and_job_reach_the_iphone_as_skipped_rather_than_success() {
    let mut skipped = run(None);
    skipped.state = ide_ci::State::Skipped;
    let view = run_view(
        &skipped,
        Ok(vec![
            job(1, 7, ide_ci::State::Skipped),
            job(2, 7, ide_ci::State::Success),
        ]),
    );
    assert_eq!((view.status, view.end), (Status::Idle, ide_companion::CiEnd::Skipped));
    let ends: Vec<_> = view.jobs.iter().map(|job| job.end).collect();
    assert_eq!(ends, [ide_companion::CiEnd::Skipped, ide_companion::CiEnd::Success]);
    assert_eq!(ci_end(ide_ci::State::Cancelled), ide_companion::CiEnd::Cancelled);
    assert_eq!(ci_end(ide_ci::State::Neutral), ide_companion::CiEnd::Neutral);
}

#[test]
fn a_skipped_job_without_a_log_says_so_instead_of_a_missing_repository() {
    let missing = "<Error><Code>BlobNotFound</Code></Error>";
    let recorded = Arc::new(Recorded::new().answer(Method::Get, &log_of(42), 404, missing, &[]));
    let Detail::Text(tail) = log_tail(&client(&recorded), &job(42, 7, ide_ci::State::Skipped)).unwrap() else {
        panic!("a log is text");
    };
    assert!(tail.lines.is_empty());
    assert_eq!(
        tail.reason.as_deref(),
        Some(t("Der Job wurde übersprungen und hat kein Log."))
    );
}

#[test]
fn a_run_without_a_sensible_time_has_none() {
    assert_eq!(run_view(&run(None), Ok(Vec::new())).at, None);
    assert_eq!(
        run_view(&run(Some(-5)), Ok(Vec::new())).at,
        None,
        "before 1970 is no time the iPhone shows"
    );
}

#[test]
fn the_runs_come_newest_first_and_a_tie_goes_to_the_higher_id() {
    let recorded = Arc::new(Recorded::new().answer(
        Method::Get,
        &by_commit(),
        200,
        &runs_json(&[
            (1, 1, Some("2026-01-03T00:00:00Z")),
            (2, 2, Some("2026-01-01T00:00:00Z")),
            (3, 3, Some("2026-01-03T00:00:00Z")),
        ]),
        &[],
    ));
    let runs = newest(&client(&recorded), Some("main"), "abc123").unwrap();
    assert_eq!(ids(&runs), vec![3, 1, 2]);
}

#[test]
fn the_iphone_gets_only_the_ten_newest_runs() {
    let many: Vec<(u64, u64, Option<&str>)> = (1..=12).map(|id| (id, id, None)).collect();
    let recorded = Arc::new(Recorded::new().answer(Method::Get, &by_commit(), 200, &runs_json(&many), &[]));
    let runs = newest(&client(&recorded), None, "abc123").unwrap();
    assert_eq!(ids(&runs), (3..=12).rev().collect::<Vec<u64>>());
}

#[test]
fn a_commit_without_runs_shows_the_branchs_latest() {
    let recorded = Arc::new(
        Recorded::new()
            .answer(Method::Get, &by_commit(), 200, &runs_json(&[]), &[])
            .answer(
                Method::Get,
                &format!("{API}/actions/runs?branch=main&per_page=10"),
                200,
                &runs_json(&[(5, 9, None)]),
                &[],
            ),
    );
    let runs = newest(&client(&recorded), Some("main"), "abc123").unwrap();
    assert_eq!(ids(&runs), vec![5]);
    assert_eq!(runs[0].number, 9);
    assert_eq!(recorded.asked().len(), 2, "the commit first, then the branch");
}

#[test]
fn runs_the_service_does_not_give_are_a_problem_to_explain() {
    let recorded = Arc::new(Recorded::new());
    let Err(Explained(why)) = newest(&client(&recorded), Some("main"), "abc123") else {
        panic!("no answer is no list of runs");
    };
    assert!(!why.is_empty());
}

#[test]
fn a_run_without_a_job_asked_for_needs_no_jobs() {
    let recorded = Arc::new(Recorded::new());
    let (found, job) = pick(&client(&recorded), vec![run(None)], 7, None).unwrap();
    assert_eq!(found.id, 7);
    assert!(job.is_none());
    assert!(recorded.asked().is_empty(), "nothing asked of the service");
}

#[test]
fn a_run_that_is_gone_asks_for_a_reload() {
    let recorded = Arc::new(Recorded::new());
    let Err(Explained(why)) = pick(&client(&recorded), vec![run(None)], 8, None) else {
        panic!("run 8 is not among the runs");
    };
    assert_eq!(why, gone());
}

#[test]
fn a_job_is_found_among_its_runs_jobs() {
    let recorded = Arc::new(Recorded::new().answer(
        Method::Get,
        &jobs_of_7(),
        200,
        &jobs_json(&[(41, "success"), (42, "failure")]),
        &[],
    ));
    let client = client(&recorded);
    let (found, job) = pick(&client, vec![run(None)], 7, Some(42)).unwrap();
    assert_eq!(found.id, 7);
    let job = job.unwrap();
    assert_eq!((job.id, job.run, job.state), (42, 7, ide_ci::State::Failed));
    let Err(Explained(why)) = pick(&client, vec![run(None)], 7, Some(99)) else {
        panic!("job 99 is not among the jobs");
    };
    assert_eq!(why, gone());
}

#[test]
fn jobs_the_service_does_not_give_are_a_problem_to_explain() {
    let recorded = Arc::new(Recorded::new());
    assert!(pick(&client(&recorded), vec![run(None)], 7, Some(42)).is_err());
}

#[test]
fn a_run_whose_jobs_could_not_be_read_says_why_instead_of_listing_none() {
    let recorded = Arc::new(Recorded::new().answer(Method::Get, &jobs_of_7(), 500, "down", &[]));
    let Detail::Ci(view) = ci_view(&client(&recorded), Some("main".into()), &[run(None)]) else {
        panic!("the CI's detail");
    };
    assert!(view.runs[0].jobs.is_empty() && view.reason.is_none());
    assert!(
        view.runs[0]
            .jobs_reason
            .as_deref()
            .is_some_and(|why| why.contains("500"))
    );
}

#[test]
fn the_ci_view_lists_the_runs_of_the_branch_with_their_jobs() {
    let recorded =
        Arc::new(Recorded::new().answer(Method::Get, &jobs_of_7(), 200, &jobs_json(&[(41, "success")]), &[]));
    let Detail::Ci(view) = ci_view(&client(&recorded), Some("main".into()), &[run(None)]) else {
        panic!("the CI's detail");
    };
    assert_eq!(view.branch, "main");
    assert_eq!(view.reason, None);
    assert_eq!(view.runs.len(), 1);
    assert_eq!(view.runs[0].title, "CI #12");
    let jobs: Vec<(&str, Status)> = view.runs[0]
        .jobs
        .iter()
        .map(|job| (job.id.as_str(), job.status))
        .collect();
    assert_eq!(jobs, vec![("7-41", Status::Idle)]);
}

#[test]
fn a_run_whose_jobs_do_not_read_shows_without_jobs() {
    let recorded = Arc::new(Recorded::new());
    let Detail::Ci(view) = ci_view(&client(&recorded), None, &[run(None)]) else {
        panic!("the CI's detail");
    };
    assert_eq!(view.branch, "", "a detached HEAD has no branch");
    assert_eq!(view.runs.len(), 1);
    assert!(view.runs[0].jobs.is_empty());
}

#[test]
fn a_branch_without_runs_says_so() {
    let recorded = Arc::new(Recorded::new());
    let Detail::Ci(view) = ci_view(&client(&recorded), Some("main".into()), &[]) else {
        panic!("the CI's detail");
    };
    assert!(view.runs.is_empty());
    assert_eq!(
        view.reason.as_deref(),
        Some(t("Für diesen Branch gibt es keine CI-Läufe."))
    );
}

#[test]
fn a_log_reaches_the_iphone_with_its_private_key_masked() {
    let raw = "step one\n-----BEGIN RSA PRIVATE KEY-----\nsecretbody\n-----END RSA PRIVATE KEY-----\n##[error]boom";
    let recorded = Arc::new(Recorded::new().answer(Method::Get, &log_of(42), 200, raw, &[]));
    let Detail::Text(tail) = log_tail(&client(&recorded), &job(42, 7, ide_ci::State::Failed)).unwrap() else {
        panic!("a log is text");
    };
    assert_eq!(tail.title, "job 42");
    assert!(!tail.truncated);
    assert_eq!(tail.lines.len(), 5);
    assert_eq!(tail.lines[0], "step one");
    assert_eq!(tail.lines[2], ide_core::redact::MASK);
    assert_eq!(tail.lines[4], "Error: boom");
}

#[test]
fn a_long_log_keeps_its_end_and_says_it_was_cut() {
    let raw = (0..=LOG_LINES)
        .map(|n| format!("line {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    let recorded = Arc::new(Recorded::new().answer(Method::Get, &log_of(42), 200, &raw, &[]));
    let Detail::Text(tail) = log_tail(&client(&recorded), &job(42, 7, ide_ci::State::Failed)).unwrap() else {
        panic!("a log is text");
    };
    assert!(tail.truncated);
    assert_eq!(tail.lines.len(), LOG_LINES);
    assert_eq!(tail.lines[0], "line 1");
    assert_eq!(tail.lines[LOG_LINES - 1], format!("line {LOG_LINES}"));
}

#[test]
fn a_log_the_service_does_not_give_is_a_problem_to_explain() {
    let recorded = Arc::new(Recorded::new());
    assert!(log_tail(&client(&recorded), &job(42, 7, ide_ci::State::Failed)).is_err());
    assert!(fix_material(&client(&recorded), &run(None), job(42, 7, ide_ci::State::Failed)).is_err());
}

#[test]
fn an_agent_gets_the_job_the_run_the_forge_and_the_failing_part_of_the_log() {
    let raw = "compiling\n##[error]tests failed\nafter";
    let recorded = Arc::new(Recorded::new().answer(Method::Get, &log_of(42), 200, raw, &[]));
    let (job, title, forge, excerpt) =
        fix_material(&client(&recorded), &run(None), job(42, 7, ide_ci::State::Failed)).unwrap();
    assert_eq!(job.id, 42);
    assert_eq!(title, "CI #12");
    assert_eq!(forge, "github.com · acme/widget");
    assert_eq!(excerpt, "compiling\nError: tests failed\nafter");
}

#[test]
fn a_rerun_starts_the_failed_jobs_of_the_run() {
    let rerun = format!("{API}/actions/runs/7/rerun-failed-jobs");
    let recorded = Arc::new(Recorded::new().answer(Method::Post, &rerun, 201, "", &[]));
    assert!(rerun_failed(&client(&recorded), &run(None)).is_ok());
    let asked = recorded.asked();
    assert_eq!(asked.len(), 1);
    assert!(asked[0].method == Method::Post && asked[0].url == rerun);
    assert!(rerun_failed(&client(&Arc::new(Recorded::new())), &run(None)).is_err());
}

#[test]
fn the_panels_client_is_taken_as_it_is() {
    let recorded = Arc::new(Recorded::new());
    let ci = Ci {
        client: Some(client(&recorded)),
        remote: true,
        at: At::of_folder(PathBuf::from("/nowhere/widget"), true),
    };
    assert_eq!(ci.client().unwrap().forge().project, "acme/widget");
}

#[test]
fn a_remote_workspace_whose_ci_the_mac_has_not_read_asks_to_open_its_panel() {
    let ci = Ci {
        client: None,
        remote: true,
        at: At::of_folder(PathBuf::from("/nowhere/widget"), true),
    };
    let Err(Explained(why)) = ci.client() else {
        panic!("no client without the panel");
    };
    assert_eq!(
        why,
        t("Der Mac hat die CI dieses Arbeitsbereichs noch nicht gelesen. Öffne ihr Panel auf dem Mac.")
    );
}
