//! Forgejo and Gitea: the runs of their Actions, jobs, job logs, re-running, starting and cancelling; open pull requests
//! and issues, and issues with their text and labels. Pull requests, issues and Gitea's Actions answer in GitHub's
//! shapes; Forgejo's Actions have shapes of their own.

use serde::Deserialize;

use crate::api::{Client, encode};
use crate::error::{Error, Result};
use crate::forge::Kind;
use crate::github::{self, repo};
use crate::http;
use crate::model::{Issue, Item, Job, Run, State, seconds};

/// The most entries of a page both services give by default.
const PAGE: usize = 50;

#[derive(Deserialize)]
struct ForgejoRuns {
    #[serde(default)]
    workflow_runs: Vec<ForgejoRun>,
}

#[derive(Deserialize)]
struct ForgejoRun {
    id: u64,
    /// The workflow's file name.
    #[serde(default)]
    workflow_id: String,
    index_in_repo: u64,
    #[serde(default)]
    status: String,
    event: Option<String>,
    prettyref: Option<String>,
    commit_sha: String,
    html_url: String,
    created: Option<String>,
    updated: Option<String>,
}

#[derive(Deserialize)]
struct ForgejoJob {
    id: u64,
    name: String,
    #[serde(default)]
    status: String,
    html_url: Option<String>,
}

fn state(status: &str) -> State {
    match status {
        "success" => State::Success,
        "failure" => State::Failed,
        "cancelled" => State::Cancelled,
        "skipped" => State::Skipped,
        "running" => State::Running,
        "unknown" => State::Neutral,
        _ => State::Queued,
    }
}

/// GitHub's `waiting` asks for an approval; Gitea's only says that another job goes first.
fn queued_when_waiting(state: State) -> State {
    if state == State::Manual { State::Queued } else { state }
}

pub(crate) fn runs(client: &Client, branch: Option<&str>, sha: &str) -> Result<Vec<Run>> {
    let read = |filter: String, limit: usize| {
        let url = format!("{}/actions/runs?{filter}&limit={limit}", repo(client));
        read_runs(client, &url)
    };
    let mut runs = match read(format!("head_sha={}", encode(sha)), 30) {
        // A server from before this part of the API, or a repository without Actions, still has its pull requests.
        Err(Error::NotFound { .. }) => return client.get(&repo(client), "repository").map(|_| Vec::new()),
        read => read?,
    };
    if runs.is_empty()
        && let Some(branch) = branch
    {
        let by_branch = match client.forge.kind {
            Kind::Forgejo => format!("ref={}", encode(&format!("refs/heads/{branch}"))),
            _ => format!("branch={}", encode(branch)),
        };
        runs = read(by_branch, 10)?;
    }
    Ok(runs)
}

fn read_runs(client: &Client, url: &str) -> Result<Vec<Run>> {
    if client.forge.kind != Kind::Forgejo {
        let mut runs = github::read_runs(client, url)?;
        for run in &mut runs {
            run.state = queued_when_waiting(run.state);
        }
        return Ok(runs);
    }
    let runs: ForgejoRuns = http::json(&client.get(url, "workflow runs")?)?;
    Ok(runs
        .workflow_runs
        .into_iter()
        .map(|r| Run {
            id: r.id,
            name: r.workflow_id,
            state: state(&r.status),
            url: r.html_url,
            branch: r.prettyref,
            sha: r.commit_sha,
            event: r.event,
            number: r.index_in_repo,
            created: r.created.as_deref().and_then(seconds),
            updated: r.updated.as_deref().and_then(seconds),
        })
        .collect())
}

pub(crate) fn jobs(client: &Client, run: &Run) -> Result<Vec<Job>> {
    let url = format!("{}/actions/runs/{}/jobs", repo(client), run.id);
    if client.forge.kind != Kind::Forgejo {
        let mut jobs = github::read_jobs(client, &format!("{url}?limit={PAGE}"))?;
        for job in &mut jobs {
            job.state = queued_when_waiting(job.state);
        }
        return Ok(jobs);
    }
    let jobs: Vec<ForgejoJob> = match client.get(&url, "jobs") {
        // Before version 16 Forgejo lists runs without their jobs.
        Err(Error::NotFound { .. }) => return Ok(Vec::new()),
        read => http::json(&read?)?,
    };
    Ok(jobs
        .into_iter()
        .map(|j| Job {
            id: j.id,
            run: run.id,
            name: j.name,
            stage: None,
            state: state(&j.status),
            url: j.html_url.unwrap_or_default(),
            started: None,
            finished: None,
            steps: Vec::new(),
        })
        .collect())
}

/// Starts the failed jobs of `run` again, on Forgejo one by one, as it has no call for all of them.
pub(crate) fn rerun_failed(client: &Client, run: &Run) -> Result<()> {
    if client.forge.kind != Kind::Forgejo {
        return client.post(&github::rerun_url(client, run), "run").map(drop);
    }
    let jobs = jobs(client, run)?;
    if jobs.is_empty() {
        return client.post(&github::rerun_all_url(client, run), "run").map(drop);
    }
    for job in jobs.into_iter().filter(|job| job.state == State::Failed) {
        client.post(&retry_job_url(client, &job), "job")?;
    }
    Ok(())
}

pub(crate) fn retry_job_url(client: &Client, job: &Job) -> String {
    match client.forge.kind {
        Kind::Forgejo => github::retry_job_url(client, job),
        _ => format!("{}/actions/runs/{}/jobs/{}/rerun", repo(client), job.run, job.id),
    }
}

pub(crate) fn pulls(client: &Client) -> Result<Vec<Item>> {
    let url = format!("{}/pulls?state=open&sort=recentupdate&limit={PAGE}", repo(client));
    github::items(client, &url, "pull requests")
}

/// The open issues, last changed first, which only Forgejo sorts itself.
pub(crate) fn issues(client: &Client) -> Result<Vec<Item>> {
    let url = format!(
        "{}/issues?state=open&type=issues&sort=recentupdate&limit={PAGE}",
        repo(client)
    );
    let mut issues = github::items(client, &url, "issues")?;
    issues.sort_by_key(|issue| std::cmp::Reverse(issue.updated));
    Ok(issues)
}

/// The open issues with their text, as many as one page holds.
pub(crate) fn open_issues(client: &Client) -> Result<Vec<Issue>> {
    let url = format!(
        "{}/issues?state=open&type=issues&sort=recentupdate&limit={PAGE}",
        repo(client)
    );
    let mut issues = github::read_issues_page(client, &url)?;
    issues.truncate(PAGE);
    Ok(issues)
}

/// The open issues with `label`, oldest first.
pub(crate) fn labelled_issues(client: &Client, label: &str) -> Result<Vec<Issue>> {
    let url = format!(
        "{}/issues?state=open&type=issues&labels={}&limit={PAGE}",
        repo(client),
        encode(label)
    );
    let mut issues = github::read_issues(client, &url)?;
    // A label the repository does not have may filter nothing.
    issues.retain(|issue| issue.labels.iter().any(|l| l.eq_ignore_ascii_case(label)));
    issues.sort_by_key(|issue| issue.created);
    Ok(issues)
}

/// All pull requests, last changed first; the services find none by its branch alone.
pub(crate) fn all_pulls_url(client: &Client) -> String {
    format!("{}/pulls?state=all&sort=recentupdate&limit={PAGE}", repo(client))
}
