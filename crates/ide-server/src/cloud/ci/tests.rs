use std::path::Path;

use ide_companion::Device;
use ide_wire::HeldWorkspace;

use super::*;
use crate::cloud::snapshot::tests::identity;

#[test]
fn a_job_id_names_its_run_and_job() {
    assert_eq!(parse_job("12-34"), Some((12, 34)));
    assert_eq!(parse_job("12"), None);
    assert_eq!(parse_job("a-1"), None);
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
    let view = run_view(&run, &[skipped]);
    assert_eq!(view.end, CiEnd::Skipped);
    assert_eq!(view.jobs[0].end, CiEnd::Skipped);
}

#[test]
fn an_untrusted_folder_does_not_talk_to_the_service() {
    let scratch = ide_core::testing::Scratch::new("server-ci-untrusted");
    let hub = Hub::new("9.9.9", |_| {});
    let held = HeldWorkspace {
        folder: scratch.path().to_path_buf(),
        name: "work".into(),
        trusted: false,
    };
    hub.tabs().hold("Mac", vec![held], Path::new("/"), false);
    let workspace = identity(Device::Linux).ids().workspace(scratch.path());
    let runs = Action::Fetch(Want::Ci { workspace });
    assert_eq!(
        carry_out(&hub, &identity(Device::Linux), &[], &runs),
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
    let hub = Hub::new("9.9.9", |_| {});
    let held = HeldWorkspace {
        folder: work.to_path_buf(),
        name: "work".into(),
        trusted: true,
    };
    hub.tabs().hold("Mac", vec![held], Path::new("/"), false);
    let workspace = identity(Device::Linux).ids().workspace(work);
    let runs = Action::Fetch(Want::Ci { workspace });
    assert_eq!(
        carry_out(&hub, &identity(Device::Linux), &[], &runs),
        Some(refused(t("Das Repository hat kein Remote.")))
    );
    assert_eq!(summary(&hub, work), None);
}

/// Runs git with `args` in `dir`, without the user's configuration, and asserts it succeeded.
pub(crate) fn git(dir: &Path, args: &[&str]) {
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

/// A repository in `dir` with one commit on `main`, whose `origin` at `url` names `trunk` its default branch.
pub(crate) fn repository(dir: &Path, url: &str) {
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["remote", "add", "origin", url]);
    git(dir, &["commit", "-q", "--allow-empty", "-m", "first"]);
    git(dir, &["update-ref", "refs/remotes/origin/trunk", "HEAD"]);
    git(
        dir,
        &["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/trunk"],
    );
}

fn discovered(dir: &Path) -> Repository {
    ide_git::Git::new(ide_process::Supervisor::global(), std::env::vars().collect())
        .discover(dir, ide_git::Policy::Trusted)
        .unwrap()
}

fn hub_holding(folder: &Path) -> Arc<Hub> {
    let hub = Hub::new("9.9.9", |_| {});
    let held = HeldWorkspace {
        folder: folder.to_path_buf(),
        name: "work".into(),
        trusted: true,
    };
    hub.tabs().hold("Mac", vec![held], Path::new("/"), false);
    hub
}

#[test]
fn the_remote_is_the_tracked_one_else_origin_else_the_first() {
    let scratch = ide_core::testing::Scratch::new("server-ci-remotes");
    let work = scratch.path();
    git(work, &["init", "-q", "-b", "main"]);
    git(work, &["commit", "-q", "--allow-empty", "-m", "first"]);
    let repo = discovered(work);
    assert_eq!(remote(&repo), None, "no remote");
    git(work, &["remote", "add", "mirror", "https://example.com/mirror.git"]);
    assert_eq!(
        remote(&repo),
        Some(("mirror".into(), "https://example.com/mirror.git".into()))
    );
    git(work, &["remote", "add", "origin", "https://example.com/origin.git"]);
    assert_eq!(
        remote(&repo),
        Some(("origin".into(), "https://example.com/origin.git".into()))
    );
    git(work, &["remote", "add", "fork", "https://example.com/fork.git"]);
    git(work, &["config", "branch.main.remote", "fork"]);
    git(work, &["config", "branch.main.merge", "refs/heads/main"]);
    assert_eq!(
        remote(&repo),
        Some(("fork".into(), "https://example.com/fork.git".into()))
    );
}

#[test]
fn a_workspace_the_server_does_not_have_open_or_another_action_is_not_for_ci() {
    let hub = Hub::new("9.9.9", |_| {});
    let runs = Action::Fetch(Want::Ci {
        workspace: "nowhere".into(),
    });
    assert_eq!(
        carry_out(&hub, &identity(Device::Linux), &[], &runs),
        Some(refused(t("Der Arbeitsbereich ist auf dem Server nicht mehr offen.")))
    );
    let git = Action::Fetch(Want::Git {
        workspace: "nowhere".into(),
    });
    assert_eq!(carry_out(&hub, &identity(Device::Linux), &[], &git), None);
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
        carry_out(&hub, &identity(Device::Linux), &[], &runs),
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
            carry_out(&hub, &identity(Device::Linux), &[], &action),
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
    let auth = Auth::new(Arc::new(ide_ci::Memory::default()), Arc::new(NoTools), Vec::new());
    FolderCi::open(
        &auth,
        &[],
        Arc::new(recorded),
        "https://github.com/acme/widget.git",
        Some("main"),
        SHA,
    )
    .unwrap()
}

/// Run 5 of [`SHA`], whose job 51 failed and job 52 was skipped; job 51's log says why, `log` answering with
/// `status`.
fn recorded(status: u16) -> ide_ci::Recorded {
    use ide_ci::Method::Get;
    let runs = format!(
        r#"{{"workflow_runs":[{{"id":5,"name":"CI","run_number":25,"status":"completed","conclusion":"failure","head_branch":"main","head_sha":"{SHA}","html_url":"https://github.com/acme/widget/actions/runs/5","created_at":"2026-11-09T12:00:00Z"}}]}}"#
    );
    let jobs = r#"{"jobs":[
        {"id":51,"run_id":5,"name":"test","status":"completed","conclusion":"failure",
         "steps":[{"name":"cargo test","number":1,"status":"completed","conclusion":"failure"}]},
        {"id":52,"run_id":5,"name":"deploy","status":"completed","conclusion":"skipped"}]}"#;
    let log = "running 2 tests\ntest parses ... ok\ntest exports ... FAILED\nerror: test failed, assertion failed: rows == 2\n";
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
    let Detail::Ci(view) = view(ci.branch(), &ci.listed(RUNS).unwrap()) else {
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
    let Detail::Ci(view) = view(None, &[]) else {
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
    let Handled::Detail(Detail::Text(failed)) = log(&ci, 5, 51) else {
        panic!("no log");
    };
    assert_eq!(failed.title, "test");
    assert!(
        failed.lines.iter().any(|line| line.contains("assertion failed")),
        "{:?}",
        failed.lines
    );
    assert_eq!(failed.reason, None);
    let Handled::Detail(Detail::Text(skipped)) = log(&ci, 5, 52) else {
        panic!("no log");
    };
    assert!(skipped.lines.is_empty());
    assert_eq!(
        skipped.reason.as_deref(),
        Some(t("Der Job wurde übersprungen und hat kein Log."))
    );
    assert!(matches!(log(&ci, 5, 99), Handled::Refused(_)), "no such job");
}

#[test]
fn a_failure_goes_to_an_agent_only_with_its_job_and_log() {
    let hub = Hub::new("9.9.9", |_| {});
    let me = identity(Device::Linux);
    let ci = github(recorded(200));
    assert_eq!(
        fix(&hub, &me, &[], "gone", &ci, 5, 51),
        refused(t("Der Arbeitsbereich ist auf dem Server nicht mehr offen.")),
        "the excerpt was made, but the workspace closed meanwhile"
    );
    assert!(matches!(fix(&hub, &me, &[], "gone", &ci, 5, 99), Handled::Refused(_)));
    assert!(matches!(fix(&hub, &me, &[], "gone", &ci, 6, 51), Handled::Refused(_)));
    let broken = github(recorded(500));
    let Handled::Refused(why) = fix(&hub, &me, &[], "gone", &broken, 5, 51) else {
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
