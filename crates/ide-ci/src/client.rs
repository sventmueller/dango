//! One client for every service: runs of a commit or branch, their jobs and logs, re-running, starting and cancelling;
//! open merge requests and issues, and one issue or a label's issues with their text.

use std::sync::Arc;

use crate::api::{Client, encode};
use crate::error::{Error, Result};
use crate::forge::{Forge, Kind};
use crate::http::{self, Transport};
use crate::model::{Issue, Item, Job, Run, State};
use crate::{gitea, github, gitlab};

impl Client {
    /// The runs of the commit `sha`, newest first; when it has none, the latest runs of `branch`.
    ///
    /// ```
    /// use std::sync::Arc;
    ///
    /// use ide_ci::{Client, Method, Recorded, State, candidates};
    ///
    /// let forge = candidates("git@github.com:acme/widget.git", &[]).remove(0);
    /// let recorded = Recorded::new().answer(
    ///     Method::Get,
    ///     "https://api.github.com/repos/acme/widget/actions/runs?head_sha=abc123&per_page=30",
    ///     200,
    ///     r#"{"workflow_runs": [{"id": 1, "name": "CI", "run_number": 7, "status": "completed",
    ///         "conclusion": "failure", "head_sha": "abc123", "html_url": "https://github.com/acme/widget"}]}"#,
    ///     &[],
    /// );
    /// let client = Client::new(forge, None, Arc::new(recorded));
    /// let runs = client.runs(Some("main"), "abc123").unwrap();
    /// assert_eq!((runs[0].name.as_str(), runs[0].number, runs[0].state), ("CI", 7, State::Failed));
    /// ```
    pub fn runs(&self, branch: Option<&str>, sha: &str) -> Result<Vec<Run>> {
        match self.forge.kind {
            Kind::GitHub => github::runs(self, branch, sha),
            Kind::GitLab => gitlab::runs(self, branch, sha),
            Kind::Forgejo | Kind::Gitea => gitea::runs(self, branch, sha),
        }
    }

    /// The jobs of `run`, with their steps where the service lists them.
    pub fn jobs(&self, run: &Run) -> Result<Vec<Job>> {
        match self.forge.kind {
            Kind::GitHub => github::jobs(self, run),
            Kind::GitLab => gitlab::jobs(self, run),
            Kind::Forgejo | Kind::Gitea => gitea::jobs(self, run),
        }
    }

    /// The log of `job` as the service gives it, escape sequences and all; a very long one keeps its end.
    pub fn log(&self, job: &Job) -> Result<String> {
        let url = match self.forge.kind {
            Kind::GitHub | Kind::Forgejo | Kind::Gitea => github::log_url(self, job),
            Kind::GitLab => gitlab::log_url(self, job),
        };
        match self.get(&url, "log") {
            Ok(response) => Ok(response.text()),
            // GitHub keeps no log for a job that never started, such as a skipped one, and redirects to a missing blob.
            Err(Error::NotFound { .. }) if self.forge.kind == Kind::GitHub && job.steps.is_empty() => Ok(String::new()),
            Err(Error::NotFound { .. }) if self.forge.kind.runs_workflows() && never_ran(job.state) => {
                Ok(String::new())
            }
            Err(error) => Err(error),
        }
    }

    pub fn rerun_failed(&self, run: &Run) -> Result<()> {
        let url = match self.forge.kind {
            Kind::GitHub => github::rerun_url(self, run),
            Kind::GitLab => gitlab::retry_url(self, run),
            Kind::Forgejo | Kind::Gitea => return gitea::rerun_failed(self, run),
        };
        self.post(&url, "run").map(drop)
    }

    /// Starts every job of `run` again, except on GitLab, which starts a new pipeline instead ([`Client::start_run`]).
    pub fn rerun_all(&self, run: &Run) -> Result<()> {
        match self.forge.kind {
            Kind::GitHub | Kind::Forgejo | Kind::Gitea => self.post(&github::rerun_all_url(self, run), "run").map(drop),
            Kind::GitLab => Err(Error::NotFound {
                what: "re-running a whole pipeline".into(),
            }),
        }
    }

    /// Starts the finished `job` again; on GitHub the jobs that depend on it run again too.
    pub fn retry_job(&self, job: &Job) -> Result<()> {
        let url = match self.forge.kind {
            Kind::GitHub => github::retry_job_url(self, job),
            Kind::GitLab => gitlab::retry_job_url(self, job),
            Kind::Forgejo | Kind::Gitea => gitea::retry_job_url(self, job),
        };
        self.post(&url, "job").map(drop)
    }

    /// Starts `job`, which waits for someone: plays a manual job on GitLab; on GitHub approves the deployments of its
    /// run that wait for this account.
    pub fn start_job(&self, job: &Job) -> Result<()> {
        match self.forge.kind {
            Kind::GitHub => github::approve_deployments(self, job),
            Kind::GitLab => self.post(&gitlab::play_url(self, job), "job").map(drop),
            Kind::Forgejo | Kind::Gitea => Err(Error::NotFound {
                what: "a job that waits for someone".into(),
            }),
        }
    }

    /// Starts a new run for the remote's `branch`: a pipeline on GitLab, the workflow file `workflow` elsewhere.
    pub fn start_run(&self, branch: &str, workflow: Option<&str>) -> Result<()> {
        match (self.forge.kind, workflow) {
            (Kind::GitLab, _) => self.post(&gitlab::new_pipeline_url(self, branch), "pipeline").map(drop),
            (_, Some(workflow)) => {
                let body = serde_json::json!({ "ref": branch });
                self.post_json(&github::dispatch_url(self, workflow), "workflow", &body)
                    .map(drop)
            }
            (_, None) => Err(Error::NotFound {
                what: "workflow".into(),
            }),
        }
    }

    /// The open merge requests, pull requests outside GitLab, last changed first.
    pub fn changes(&self) -> Result<Vec<Item>> {
        match self.forge.kind {
            Kind::GitHub => github::pulls(self),
            Kind::GitLab => gitlab::merge_requests(self),
            Kind::Forgejo | Kind::Gitea => gitea::pulls(self),
        }
    }

    /// The open issues, last changed first.
    pub fn issues(&self) -> Result<Vec<Item>> {
        match self.forge.kind {
            Kind::GitHub => github::issues(self),
            Kind::GitLab => gitlab::issues(self),
            Kind::Forgejo | Kind::Gitea => gitea::issues(self),
        }
    }

    /// The issue `number` with its text and labels, open or not; never its comments.
    pub fn issue(&self, number: u64) -> Result<Issue> {
        match self.forge.kind {
            Kind::GitHub | Kind::Forgejo | Kind::Gitea => github::issue(self, number),
            Kind::GitLab => gitlab::issue(self, number),
        }
    }

    /// The open issues that carry `label`, oldest first, with their text and labels.
    pub fn labelled_issues(&self, label: &str) -> Result<Vec<Issue>> {
        match self.forge.kind {
            Kind::GitHub => github::labelled_issues(self, label),
            Kind::GitLab => gitlab::labelled_issues(self, label),
            Kind::Forgejo | Kind::Gitea => gitea::labelled_issues(self, label),
        }
    }

    /// The open issues with their text and labels, last changed first, at most 50.
    pub fn open_issues(&self) -> Result<Vec<Issue>> {
        match self.forge.kind {
            Kind::GitHub => github::open_issues(self),
            Kind::GitLab => gitlab::open_issues(self),
            Kind::Forgejo | Kind::Gitea => gitea::open_issues(self),
        }
    }

    /// The page where a merge request or pull request of `branch` starts.
    pub fn new_change_page(&self, branch: &str) -> String {
        match self.forge.kind {
            Kind::GitHub => format!("{}/compare/{}?expand=1", self.forge.page(), encode(branch)),
            Kind::GitLab => format!(
                "{}/-/merge_requests/new?merge_request%5Bsource_branch%5D={}",
                self.forge.page(),
                encode(branch)
            ),
            Kind::Forgejo | Kind::Gitea => {
                let branch: Vec<String> = branch.split('/').map(encode).collect();
                format!("{}/compare/{}", self.forge.page(), branch.join("/"))
            }
        }
    }

    pub fn new_issue_page(&self) -> String {
        match self.forge.kind {
            Kind::GitHub | Kind::Forgejo | Kind::Gitea => format!("{}/issues/new", self.forge.page()),
            Kind::GitLab => format!("{}/-/issues/new", self.forge.page()),
        }
    }

    pub fn cancel(&self, run: &Run) -> Result<()> {
        let url = match self.forge.kind {
            Kind::GitHub | Kind::Forgejo | Kind::Gitea => github::cancel_url(self, run),
            Kind::GitLab => gitlab::cancel_url(self, run),
        };
        self.post(&url, "run").map(drop)
    }

    /// The name of the account the token belongs to, or the host for a token that may not read it.
    pub fn account(&self) -> Result<String> {
        let response = match self.get(&format!("{}/user", self.forge.api), "account") {
            // Forgejo's tokens for single repositories cannot have the scope that reads the account.
            Err(Error::MissingScope { host, .. }) if matches!(self.forge.kind, Kind::Forgejo | Kind::Gitea) => {
                return Ok(host);
            }
            read => read?,
        };
        let user: serde_json::Value = http::json(&response)?;
        user.get("login")
            .or(user.get("username"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| Error::Decode("no account name".into()))
    }
}

/// The first of `candidates` whose API knows the project, for a GitLab instance whose prefix the remote does not tell;
/// a single candidate is taken as it is. Where none does and one could not be reached, that is the answer.
pub fn locate(candidates: &[Forge], token: Option<&str>, transport: Arc<dyn Transport>) -> Result<Forge> {
    let [first, ..] = candidates else {
        return Err(Error::NotFound {
            what: "CI service".into(),
        });
    };
    if candidates.len() == 1 || first.kind != Kind::GitLab {
        return Ok(first.clone());
    }
    let mut lost = None;
    for forge in candidates {
        let client = Client::new(forge.clone(), token.map(str::to_string), transport.clone());
        match client.get(&gitlab::project_url(&client), "project") {
            Ok(_) => return Ok(forge.clone()),
            Err(Error::NotFound { .. } | Error::Decode(_)) => {}
            Err(error @ Error::Network(_)) => lost = lost.or(Some(error)),
            Err(Error::Http { status, .. }) if status < 500 => {}
            Err(other) => return Err(other),
        }
    }
    Err(lost.unwrap_or_else(|| Error::NotFound { what: "project".into() }))
}

/// Whether a job in `state` has not started, so it has no log.
fn never_ran(state: State) -> bool {
    matches!(state, State::Queued | State::Skipped | State::Cancelled)
}
