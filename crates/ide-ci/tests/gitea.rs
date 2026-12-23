//! Forgejo's and Gitea's APIs answered from recordings made after their published descriptions: runs, jobs, logs,
//! re-running, servers without the API for runs, pull requests, issues, comments, branches and missing scopes.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test helpers, which the allow-*-in-tests settings miss"
)]

use std::sync::Arc;

use ide_ci::{Client, Error, HostRule, Job, Method, Recorded, Run, State, candidates};

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";
const FORGEJO: &str = "https://codeberg.org/api/v1/repos/acme/widget";
const GITEA: &str = "https://git.example.com/api/v1/repos/acme/widget";

fn fixture(name: &str) -> String {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{path}: {e}"))
        .replace("{{SHA}}", SHA)
}

fn client(remote: &str, recorded: Recorded) -> (Client, Arc<Recorded>) {
    let recorded = Arc::new(recorded);
    let rules = [HostRule::parse("git.example.com=gitea").unwrap()];
    let forge = candidates(remote, &rules).remove(0);
    (Client::new(forge, Some("t".into()), recorded.clone()), recorded)
}

fn forgejo(recorded: Recorded) -> (Client, Arc<Recorded>) {
    client("git@codeberg.org:acme/widget.git", recorded)
}

fn gitea(recorded: Recorded) -> (Client, Arc<Recorded>) {
    client("https://git.example.com/acme/widget.git", recorded)
}

/// The addresses posted to so far.
fn posted(recorded: &Recorded) -> Vec<String> {
    let asked = recorded.asked().into_iter();
    asked.filter(|r| r.method == Method::Post).map(|r| r.url).collect()
}

fn job_named<'a>(jobs: &'a [Job], name: &str) -> &'a Job {
    jobs.iter().find(|job| job.name == name).unwrap()
}

fn states(runs: &[Run]) -> Vec<(&str, u64, State)> {
    runs.iter().map(|r| (r.name.as_str(), r.number, r.state)).collect()
}

#[test]
fn forgejo_names_runs_by_their_workflow_and_reruns_each_failed_job() {
    let runs = format!("{FORGEJO}/actions/runs?head_sha={SHA}&limit=30");
    let jobs = format!("{FORGEJO}/actions/runs/501/jobs");
    let (client, recorded) = forgejo(
        Recorded::new()
            .answer(Method::Get, &runs, 200, &fixture("forgejo/runs.json"), &[])
            .answer(Method::Get, &jobs, 200, &fixture("forgejo/jobs.json"), &[])
            .answer(
                Method::Get,
                &format!("{FORGEJO}/actions/jobs/72/logs"),
                200,
                "boom\n",
                &[],
            )
            .answer(Method::Get, &format!("{FORGEJO}/actions/jobs/73/logs"), 404, "{}", &[])
            .answer(Method::Post, &format!("{FORGEJO}/actions/jobs/72/rerun"), 204, "", &[])
            .answer(Method::Post, &format!("{FORGEJO}/actions/runs/501/rerun"), 204, "", &[])
            .answer(
                Method::Post,
                &format!("{FORGEJO}/actions/runs/501/cancel"),
                204,
                "",
                &[],
            )
            .answer(
                Method::Post,
                &format!("{FORGEJO}/actions/workflows/testing.yml/dispatches"),
                204,
                "",
                &[],
            ),
    );
    let found = client.runs(Some("main"), SHA).unwrap();
    assert_eq!(
        states(&found),
        [("testing.yml", 12, State::Failed), ("lint.yml", 13, State::Queued)]
    );
    assert_eq!(found[0].created, ide_ci::seconds("2026-11-09T11:00:00Z"));
    let jobs = client.jobs(&found[0]).unwrap();
    assert_eq!(client.log(job_named(&jobs, "test")).unwrap(), "boom\n");
    assert_eq!(client.log(job_named(&jobs, "deploy")).unwrap(), "", "it never ran");
    client.rerun_failed(&found[0]).unwrap();
    client.rerun_all(&found[0]).unwrap();
    client.cancel(&found[0]).unwrap();
    client.start_run("main", Some("testing.yml")).unwrap();
    assert_eq!(
        posted(&recorded),
        [
            format!("{FORGEJO}/actions/jobs/72/rerun"),
            format!("{FORGEJO}/actions/runs/501/rerun"),
            format!("{FORGEJO}/actions/runs/501/cancel"),
            format!("{FORGEJO}/actions/workflows/testing.yml/dispatches"),
        ]
    );
}

#[test]
fn gitea_answers_in_githubs_shapes_and_a_waiting_job_asks_for_nobody() {
    let runs = format!("{GITEA}/actions/runs?head_sha={SHA}&limit=30");
    let jobs = format!("{GITEA}/actions/runs/501/jobs?limit=50");
    let failed = format!("{GITEA}/actions/runs/501/rerun-failed-jobs");
    let single = format!("{GITEA}/actions/runs/501/jobs/71/rerun");
    let (client, recorded) = gitea(
        Recorded::new()
            .answer(Method::Get, &runs, 200, &fixture("gitea/runs.json"), &[])
            .answer(Method::Get, &jobs, 200, &fixture("gitea/jobs.json"), &[])
            .answer(Method::Post, &failed, 201, "", &[])
            .answer(Method::Post, &single, 201, "{}", &[]),
    );
    let found = client.runs(Some("main"), SHA).unwrap();
    assert_eq!(states(&found), [("ci.yml", 12, State::Failed)]);
    let jobs = client.jobs(&found[0]).unwrap();
    let test = job_named(&jobs, "test");
    assert_eq!(
        (test.state, test.seconds(0), test.steps.len()),
        (State::Failed, Some(60), 1)
    );
    assert_eq!(job_named(&jobs, "deploy").state, State::Queued);
    client.rerun_failed(&found[0]).unwrap();
    client.retry_job(test).unwrap();
    assert_eq!(posted(&recorded), [failed, single]);
}

#[test]
fn the_runs_of_a_branch_stand_in_for_a_commit_without_any() {
    let none = r#"{"total_count": 0, "workflow_runs": []}"#;
    let (client, _) = forgejo(
        Recorded::new()
            .answer(
                Method::Get,
                &format!("{FORGEJO}/actions/runs?head_sha={SHA}&limit=30"),
                200,
                none,
                &[],
            )
            .answer(
                Method::Get,
                &format!("{FORGEJO}/actions/runs?ref=refs%2Fheads%2Fmain&limit=10"),
                200,
                &fixture("forgejo/runs.json"),
                &[],
            ),
    );
    assert_eq!(client.runs(Some("main"), SHA).unwrap().len(), 2);
}

#[test]
fn a_server_without_runs_shows_none_and_a_repository_it_does_not_have_is_missing() {
    let runs = format!("{FORGEJO}/actions/runs?head_sha={SHA}&limit=30");
    let (old, _) = forgejo(Recorded::new().answer(Method::Get, &runs, 404, "{}", &[]).answer(
        Method::Get,
        FORGEJO,
        200,
        "{}",
        &[],
    ));
    assert_eq!(old.runs(Some("main"), SHA), Ok(Vec::new()));
    let (gone, _) = forgejo(Recorded::new().answer(Method::Get, &runs, 404, "{}", &[]).answer(
        Method::Get,
        FORGEJO,
        404,
        "{}",
        &[],
    ));
    assert!(matches!(gone.runs(Some("main"), SHA), Err(Error::NotFound { .. })));
}

#[test]
fn a_marker_on_another_branch_or_fork_does_not_count() {
    let pulls = r#"[
      {"number":1,"title":"other","body":"marker","html_url":"one","head":{"ref":"other"}},
      {"number":2,"title":"fork","body":"marker","html_url":"two","head":{"ref":"order","repo":{"full_name":"fork/widget"}}},
      {"number":3,"title":"ours","body":"marker","html_url":"three","head":{"ref":"order","repo":{"full_name":"acme/widget"}}}
    ]"#;
    for host in [FORGEJO, GITEA] {
        let url = format!("{host}/pulls?state=all&sort=recentupdate&limit=50");
        let recorded = Recorded::new().answer(Method::Get, &url, 200, pulls, &[]);
        let (client, _) = if host == FORGEJO {
            forgejo(recorded)
        } else {
            gitea(recorded)
        };
        assert_eq!(client.find_change("order", "marker").unwrap().unwrap().number, 3);
    }
}

#[test]
fn pull_requests_issues_comments_and_branches_are_read_and_written() {
    let pulls = format!("{GITEA}/pulls?state=all&sort=recentupdate&limit=50");
    let open = format!("{GITEA}/pulls?state=open&sort=recentupdate&limit=50");
    let issues = format!("{GITEA}/issues?state=open&type=issues&sort=recentupdate&limit=50");
    let labelled = format!("{GITEA}/issues?state=open&type=issues&labels=agent&limit=50");
    let comments = format!("{GITEA}/issues/28/comments");
    let comment = r#"{"id": 5, "body": "<!-- m -->", "user": {"login": "ada", "username": "ada"},
        "html_url": "https://git.example.com/acme/widget/issues/28#issuecomment-5"}"#;
    let created = fixture("gitea/pulls.json");
    let created = created.trim().trim_start_matches('[').trim_end_matches(']');
    let (client, recorded) = gitea(
        Recorded::new()
            .answer(Method::Get, &pulls, 200, &fixture("gitea/pulls.json"), &[])
            .answer(Method::Get, &open, 200, &fixture("gitea/pulls.json"), &[])
            .answer(Method::Get, &issues, 200, &fixture("gitea/issues.json"), &[])
            .answer(Method::Get, &labelled, 200, &fixture("gitea/issues.json"), &[])
            .answer(Method::Post, &format!("{GITEA}/pulls"), 201, created, &[])
            .answer(Method::Get, &comments, 200, &format!("[{comment}]"), &[])
            .answer(Method::Post, &comments, 201, comment, &[])
            .answer(
                Method::Get,
                &format!("{GITEA}/branches/order/o-1"),
                200,
                &format!(r#"{{"name": "order/o-1", "commit": {{"id": "{SHA}"}}}}"#),
                &[],
            )
            .answer(Method::Get, &format!("{GITEA}/branches/gone"), 404, "{}", &[]),
    );
    let opened = client.open_change("order/o-1", "main", "Export", "Done.").unwrap();
    let found = client.find_change("order/o-1", "<!-- dango-order: o-1 -->").unwrap();
    assert_eq!(found.as_ref(), Some(&opened));
    assert_eq!((opened.number, opened.author.as_deref()), (33, Some("ada")));
    let listed = client.changes().unwrap();
    assert_eq!(
        (listed[0].draft, listed[0].branch.as_deref()),
        (true, Some("order/o-1"))
    );
    let numbers: Vec<u64> = client.issues().unwrap().iter().map(|i| i.number).collect();
    assert_eq!(numbers, [28, 30, 27], "last changed first");
    let labelled: Vec<u64> = client
        .labelled_issues("agent")
        .unwrap()
        .iter()
        .map(ide_ci::Issue::number)
        .collect();
    assert_eq!(labelled, [28, 30], "oldest first, only with the label");
    let page = client.comment_issue(28, "<!-- m -->").unwrap();
    assert_eq!(client.find_comment(28, "<!-- m -->").unwrap(), Some(page));
    assert_eq!(client.branch_head("order/o-1").unwrap().as_deref(), Some(SHA));
    assert_eq!(client.branch_head("gone").unwrap(), None);
    assert_eq!(
        client.new_change_page("order/o-1"),
        "https://git.example.com/acme/widget/compare/order/o-1"
    );
    assert_eq!(
        client.new_issue_page(),
        "https://git.example.com/acme/widget/issues/new"
    );
    assert_eq!(posted(&recorded).len(), 2);
}

#[test]
fn a_missing_scope_is_named_and_a_token_for_one_repository_signs_in_as_its_host() {
    let refused = |scope: &str| {
        format!(
            r#"{{"message": "token does not have at least one of required scope(s), required=[{scope}], token scope=read:repository"}}"#
        )
    };
    let (client, _) = forgejo(
        Recorded::new()
            .answer(
                Method::Post,
                &format!("{FORGEJO}/issues/28/comments"),
                403,
                &refused("write:issue"),
                &[],
            )
            .answer(
                Method::Get,
                "https://codeberg.org/api/v1/user",
                403,
                &refused("read:user"),
                &[],
            ),
    );
    assert_eq!(
        client.comment_issue(28, "x"),
        Err(Error::MissingScope {
            host: "codeberg.org".into(),
            scope: "write:issue".into()
        })
    );
    assert_eq!(client.account().as_deref(), Ok("codeberg.org"));
}

#[test]
fn an_older_forgejo_lists_runs_without_jobs_and_says_that_it_cannot_rerun_or_cancel() {
    let runs = format!("{FORGEJO}/actions/runs?head_sha={SHA}&limit=30");
    let run = format!("{FORGEJO}/actions/runs/501");
    let (client, _) = forgejo(
        Recorded::new()
            .answer(Method::Get, &runs, 200, &fixture("forgejo/runs.json"), &[])
            .answer(Method::Get, &format!("{run}/jobs"), 404, "{}", &[])
            .answer(Method::Post, &format!("{run}/rerun"), 404, "{}", &[])
            .answer(Method::Post, &format!("{run}/cancel"), 404, "{}", &[]),
    );
    let found = client.runs(Some("main"), SHA).unwrap();
    assert!(client.jobs(&found[0]).unwrap().is_empty());
    for refused in [client.rerun_failed(&found[0]), client.cancel(&found[0])] {
        assert!(matches!(refused, Err(Error::Http { status: 404, .. })), "{refused:?}");
    }
}
