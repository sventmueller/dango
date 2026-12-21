//! The client against real Forgejo and Gitea servers (E494, R180), each started in Docker on the loopback address with
//! a runner, an account, a token and a repository of its own, and removed afterwards. Needs Docker and the images:
//! `cargo test -p ide-ci --test live_gitea -- --ignored --nocapture`.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

use std::net::TcpListener;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use ide_ci::{Client, Error, HostRule, Job, Kind, Network, Run, State, candidates};
use serde_json::{Value, json};

const OWNER: &str = "owner";
const PASSWORD: &str = "live-test-9x";
/// What the app asks for when it takes a token.
const SCOPES: &str = "write:repository,write:issue,read:user";
const TESTING: &str = "on: [push, workflow_dispatch]\njobs:\n  good:\n    runs-on: live\n    steps:\n      - run: echo \
                       hello-from-the-job\n        shell: sh\n  bad:\n    runs-on: live\n    steps:\n      - run: \
                       echo boom && exit 3\n        shell: sh\n";
const SLOW: &str =
    "on: workflow_dispatch\njobs:\n  slow:\n    runs-on: live\n    steps:\n      - run: sleep 300\n        shell: sh\n";

/// What a server's API can do with runs.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Reach {
    Listing,
    JobsAndCancelling,
    Rerunning,
}

const FORGEJO_RUNNER: &str = "data.forgejo.org/forgejo/runner:12";

#[test]
#[ignore = "starts Docker containers"]
fn forgejo_17_answers_the_client() {
    live(
        Kind::Forgejo,
        "codeberg.org/forgejo/forgejo:17",
        FORGEJO_RUNNER,
        Reach::Rerunning,
    );
}

#[test]
#[ignore = "starts Docker containers"]
fn forgejo_16_has_jobs_and_says_that_it_cannot_run_them_again() {
    live(
        Kind::Forgejo,
        "codeberg.org/forgejo/forgejo:16",
        FORGEJO_RUNNER,
        Reach::JobsAndCancelling,
    );
}

#[test]
#[ignore = "starts Docker containers"]
fn forgejo_15_lists_runs_without_jobs() {
    live(
        Kind::Forgejo,
        "codeberg.org/forgejo/forgejo:15",
        FORGEJO_RUNNER,
        Reach::Listing,
    );
}

#[test]
#[ignore = "starts Docker containers"]
fn gitea_answers_the_client() {
    live(
        Kind::Gitea,
        "gitea/gitea:latest",
        "gitea/act_runner:latest",
        Reach::Rerunning,
    );
}

fn docker(args: &[&str]) -> String {
    let output = Command::new("docker").args(args).output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "docker {args:?}: {text} {error}");
    text
}

/// Calls `test` until it gives something, or fails naming `what`.
fn wait<T>(what: &str, seconds: u64, mut test: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(seconds);
    loop {
        if let Some(found) = test() {
            return found;
        }
        assert!(Instant::now() < end, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// A server with its runner, removed when dropped.
struct Server {
    kind: Kind,
    name: String,
    port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let runner = format!("{}-runner", self.name);
        if std::thread::panicking() {
            for name in [&self.name, &runner] {
                let logs = Command::new("docker").args(["logs", "--tail", "25", name]).output();
                if let Ok(logs) = logs {
                    eprintln!(
                        "{name}:\n{}",
                        String::from_utf8_lossy(&[logs.stdout, logs.stderr].concat())
                    );
                }
            }
        }
        for args in [
            vec!["rm", "--force", "--volumes", &self.name, &runner],
            vec!["network", "rm", &self.name],
        ] {
            let _ = Command::new("docker").args(args).output();
        }
    }
}

impl Server {
    fn start(kind: Kind, image: &str) -> Server {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let name = format!("ide-ci-live-{}-{}", kind.name().to_lowercase(), std::process::id());
        docker(&["network", "create", &name]);
        let server = Server { kind, name, port };
        let prefix = kind.name().to_uppercase();
        let set = |section: &str, value: &str| format!("{prefix}__{section}={value}");
        docker(&[
            "run",
            "--detach",
            "--name",
            &server.name,
            "--network",
            &server.name,
            "--network-alias",
            "forge",
            "--publish",
            &format!("127.0.0.1:{port}:3000"),
            "--env",
            &set("security__INSTALL_LOCK", "true"),
            "--env",
            &set("server__ROOT_URL", &format!("http://127.0.0.1:{port}/")),
            "--env",
            &set("actions__ENABLED", "true"),
            image,
        ]);
        wait("the server answers", 90, || {
            let url = format!("http://127.0.0.1:{port}/api/v1/version");
            let answer = Command::new("curl").args(["-sf", &url]).output().ok()?;
            answer
                .status
                .success()
                .then(|| println!("{}: {}", kind.name(), String::from_utf8_lossy(&answer.stdout).trim()))
        });
        server
    }

    /// Runs the server's own command line in its container.
    fn admin(&self, args: &[&str]) -> String {
        let program = self.kind.name().to_lowercase();
        docker(&[&["exec", "--user", "git", &self.name, &program], args].concat())
    }

    fn account(&self) -> String {
        self.admin(&[
            "admin",
            "user",
            "create",
            "--username",
            OWNER,
            "--password",
            PASSWORD,
            "--email",
            "owner@example.org",
            "--must-change-password=false",
        ]);
        self.admin(&[
            "admin",
            "user",
            "generate-access-token",
            "--username",
            OWNER,
            "--token-name",
            "live",
            "--scopes",
            SCOPES,
            "--raw",
        ])
    }

    fn runner(&self, image: &str) {
        let name = format!("{}-runner", self.name);
        let run = ["run", "--detach", "--name", &name, "--network", &self.name];
        if self.kind == Kind::Forgejo {
            let token = self.admin(&["forgejo-cli", "actions", "generate-runner-token"]);
            let script = format!(
                "cd /tmp && forgejo-runner register --no-interactive --instance http://forge:3000 --token {token} \
                 --name live --labels live:host && exec forgejo-runner daemon"
            );
            docker(
                &[
                    &run[..],
                    &["--env", "HOME=/tmp", "--entrypoint", "sh", image, "-c", &script],
                ]
                .concat(),
            );
        } else {
            let token = format!(
                "GITEA_RUNNER_REGISTRATION_TOKEN={}",
                self.admin(&["actions", "generate-runner-token"])
            );
            let instance = "GITEA_INSTANCE_URL=http://forge:3000";
            let labels = "GITEA_RUNNER_LABELS=live:host";
            docker(&[&run[..], &["--env", instance, "--env", labels, "--env", &token, image]].concat());
        }
    }

    /// Sends `body` to the API as the owner, for what the client does not do itself.
    fn post(&self, path: &str, body: &Value) -> Value {
        let output = Command::new("curl")
            .args(["-sS", "--fail-with-body", "--user", &format!("{OWNER}:{PASSWORD}")])
            .args(["-H", "Content-Type: application/json", "--data", &body.to_string()])
            .arg(format!("http://127.0.0.1:{}/api/v1{path}", self.port))
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{path}: {text}");
        serde_json::from_str(&text).unwrap()
    }

    /// Commits `text` as `path`, on a new `branch` off main if given; the commit.
    fn commit(&self, path: &str, text: &str, branch: Option<&str>) -> String {
        let content = base64::engine::general_purpose::STANDARD.encode(text);
        let mut body = json!({ "content": content, "message": format!("Add {path}"), "branch": "main" });
        if let Some(branch) = branch {
            body["new_branch"] = json!(branch);
        }
        let made = self.post(&format!("/repos/{OWNER}/widget/contents/{path}"), &body);
        made["commit"]["sha"].as_str().unwrap().to_string()
    }

    fn client(&self, token: &str) -> Client {
        let host = format!("127.0.0.1:{}", self.port);
        let rules = [HostRule::parse(&format!("{host}={}", self.kind.name().to_lowercase())).unwrap()];
        let forge = candidates(&format!("http://{host}/{OWNER}/widget.git"), &rules).remove(0);
        Client::new(forge, Some(token.to_string()), Arc::new(Network::new()))
    }
}

fn job<'a>(jobs: &'a [Job], name: &str) -> &'a Job {
    jobs.iter()
        .find(|j| j.name == name)
        .unwrap_or_else(|| panic!("no job {name}: {jobs:?}"))
}

/// The newest run of `workflow` for which `test` holds, as `runs` lists it.
fn run_of(client: &Client, sha: &str, workflow: &str, what: &str, test: impl Fn(&Run) -> bool) -> Run {
    wait(what, 90, || {
        let runs = client.runs(Some("main"), sha).unwrap();
        let mut runs: Vec<Run> = runs.into_iter().filter(|r| r.name == workflow).collect();
        runs.sort_by_key(|r| r.id);
        runs.pop().filter(|r| test(r))
    })
}

fn live(kind: Kind, image: &str, runner: &str, reach: Reach) {
    let server = Server::start(kind, image);
    let token = server.account();
    server.runner(runner);
    server.post(
        "/user/repos",
        &json!({ "name": "widget", "auto_init": true, "default_branch": "main" }),
    );
    let folder = format!(".{}/workflows", kind.name().to_lowercase());
    server.commit(&format!("{folder}/slow.yml"), SLOW, None);
    let sha = server.commit(&format!("{folder}/testing.yml"), TESTING, None);
    let client = server.client(&token);

    assert_eq!(client.account().unwrap(), OWNER);
    assert_eq!(client.branch_head("main").unwrap().as_deref(), Some(&*sha));
    assert_eq!(client.branch_head("none").unwrap(), None);
    println!("account and branches: ok");
    runs(&client, &sha, reach);
    changes(&server, &client);
    issues(&server, &client);

    let refused = server.client("0123456789012345678901234567890123456789").account();
    println!("a wrong token: {refused:?}");
    assert!(refused.is_err());
}

fn runs(client: &Client, sha: &str, reach: Reach) {
    let run = run_of(client, sha, "testing.yml", "the pushed run fails", |r| {
        r.state == State::Failed
    });
    println!("{run:?}");
    assert_eq!((run.sha.as_str(), run.branch.as_deref()), (sha, Some("main")));
    assert!(run.created.is_some() && run.url.starts_with(&client.forge().page()));
    let jobs = client.jobs(&run).unwrap();
    println!("{jobs:?}");
    let refused =
        |answer: Result<(), Error>| assert!(matches!(answer, Err(Error::Http { status: 404, .. })), "{answer:?}");
    if reach == Reach::Listing {
        assert!(jobs.is_empty());
        refused(client.rerun_failed(&run));
        refused(client.cancel(&run));
        return;
    }
    let (good, bad) = (job(&jobs, "good"), job(&jobs, "bad"));
    assert_eq!((good.state, bad.state), (State::Success, State::Failed));
    assert!(client.log(good).unwrap().contains("hello-from-the-job"));
    assert!(client.log(bad).unwrap().contains("boom"));
    println!("runs, jobs and logs: ok");

    let restarted = |what: &str| {
        run_of(client, sha, "testing.yml", what, |r| r.state.is_active());
        run_of(client, sha, "testing.yml", &format!("{what}, then ends"), |r| {
            r.state == State::Failed
        });
        println!("{what}: ok");
    };
    if reach < Reach::Rerunning {
        refused(client.rerun_failed(&run));
        refused(client.rerun_all(&run));
        refused(client.retry_job(bad));
    } else {
        client.rerun_failed(&run).unwrap();
        restarted("re-running the failed jobs starts the run again");
        client.rerun_all(&run).unwrap();
        restarted("re-running all jobs starts the run again");
        client.retry_job(job(&client.jobs(&run).unwrap(), "bad")).unwrap();
        restarted("re-running one job starts the run again");
    }

    client.start_run("main", Some("slow.yml")).unwrap();
    let slow = run_of(client, sha, "slow.yml", "the started run runs", |r| {
        r.state == State::Running
    });
    client.cancel(&slow).unwrap();
    run_of(client, sha, "slow.yml", "the run is cancelled", |r| {
        r.state == State::Cancelled
    });
    println!("starting and cancelling: ok");
}

fn changes(server: &Server, client: &Client) {
    let head = server.commit("notes.txt", "notes\n", Some("order/notes"));
    assert_eq!(client.branch_head("order/notes").unwrap(), Some(head));
    let opened = client
        .open_change("order/notes", "main", "Add notes", "Notes. marker-17")
        .unwrap();
    println!("{opened:?}");
    assert_eq!(client.changes().unwrap(), std::slice::from_ref(&opened));
    let found = client.find_change("order/notes", "marker-17").unwrap();
    assert_eq!(found.map(|c| c.number), Some(opened.number));
    assert!(client.find_change("order/notes", "marker-18").unwrap().is_none());
    assert_eq!(opened.branch.as_deref(), Some("order/notes"));
    println!("pull requests: ok");
}

fn issues(server: &Server, client: &Client) {
    let label = server.post(
        &format!("/repos/{OWNER}/widget/labels"),
        &json!({ "name": "factory", "color": "#00aabb" }),
    );
    let issues = format!("/repos/{OWNER}/widget/issues");
    server.post(&issues, &json!({ "title": "Plain", "body": "Nothing" }));
    let made = server.post(
        &issues,
        &json!({ "title": "Export", "body": "As CSV", "labels": [label["id"]] }),
    );
    let number = made["number"].as_u64().unwrap();
    assert_eq!(client.issues().unwrap().len(), 2, "the pull request is no issue");
    let labelled = client.labelled_issues("factory").unwrap();
    assert_eq!(labelled.iter().map(|i| i.number()).collect::<Vec<_>>(), [number]);
    assert!(client.labelled_issues("no-such-label").unwrap().is_empty());
    let issue = client.issue(number).unwrap();
    assert_eq!(
        (issue.title(), issue.body(), issue.author()),
        ("Export", "As CSV", Some(OWNER))
    );
    assert_eq!(issue.labels(), ["factory"]);
    let page = client.comment_issue(number, "Done. marker-19").unwrap();
    assert_eq!(
        client.find_comment(number, "marker-19").unwrap().as_deref(),
        Some(&*page)
    );
    assert!(page.contains(&format!("/issues/{number}")), "{page}");
    println!("issues and comments: ok");
}
