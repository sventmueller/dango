//! The CI of one folder without a window, for a server that answers the iPhone in the Mac's place: the service and
//! token of the folder's remote, the runs of its HEAD and where they stand, a job's log and re-running a run's failed
//! jobs. The caller reads the remote's URL, the branch and HEAD with git and keeps the folder trusted (E22); every call
//! blocks on the network.

use std::sync::Arc;

use crate::auth::{Auth, SignIn, Source};
use crate::{Client, Error, HostRule, Job, Run, State, Transport};

/// Why a folder's CI cannot be shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unavailable {
    /// The remote's host, which does not say which service it is.
    Unknown(String),
    /// The service wants a token, or refused the one it got.
    SignIn {
        /// How the host this runs on gets a token.
        sign_in: SignIn,
        /// Whether it refused a token.
        refused: bool,
    },
    /// The service could not be read.
    Failed(Error),
}

/// A run with its jobs, or why they could not be read.
pub type Listed = (Run, Result<Vec<Job>, Unavailable>);

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unavailable::Unknown(host) => write!(f, "{host} is no CI service this app knows"),
            Unavailable::SignIn { sign_in, refused: true } => {
                write!(f, "{} refused the token; {sign_in}", sign_in.host)
            }
            Unavailable::SignIn {
                sign_in,
                refused: false,
            } => write!(f, "{sign_in}"),
            Unavailable::Failed(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for Unavailable {}

/// The end of a job's log that shows its failure, with its secrets masked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogTail {
    pub lines: Vec<String>,
    /// Whether the log had more lines than these.
    pub truncated: bool,
}

/// The service of one folder's remote with the token of its host, at the folder's HEAD.
#[derive(Debug)]
pub struct FolderCi {
    client: Client,
    source: Option<Source>,
    had_token: bool,
    branch: Option<String>,
    sha: String,
}

impl FolderCi {
    /// The service of `remote_url` by the user's host `rules`, with the token `auth` finds for its host, for the
    /// commit `sha` on `branch`; asks the service only to tell a self-managed GitLab's instance from its project.
    pub fn open(
        auth: &Auth,
        rules: &[HostRule],
        transport: Arc<dyn Transport>,
        remote_url: &str,
        branch: Option<&str>,
        sha: &str,
    ) -> Result<FolderCi, Unavailable> {
        let candidates = crate::candidates(remote_url, rules);
        let Some(first) = candidates.first() else {
            let host = crate::RemoteUrl::parse(remote_url).map_or_else(|| remote_url.to_string(), |r| r.host);
            return Err(Unavailable::Unknown(host));
        };
        let credential = auth.fresh(first, &*transport);
        let token = credential.as_ref().map(|c| c.token.clone());
        let forge = crate::locate(&candidates, token.as_deref(), transport.clone())
            .map_err(|error| refused(error, &SignIn::of(first), token.is_some()))?;
        Ok(FolderCi {
            had_token: token.is_some(),
            client: Client::new(forge, token, transport),
            source: credential.map(|c| c.source),
            branch: branch.map(str::to_string),
            sha: sha.to_string(),
        })
    }

    /// The client, for what this type does not wrap.
    pub fn client(&self) -> &Client {
        &self.client
    }

    /// The branch whose runs it reads; `None` for a detached HEAD.
    pub fn branch(&self) -> Option<&str> {
        self.branch.as_deref()
    }

    /// Where the token came from; `None` without one.
    pub fn source(&self) -> Option<&Source> {
        self.source.as_ref()
    }

    /// The runs of HEAD, or of the branch when HEAD has none, newest first.
    pub fn runs(&self) -> Result<Vec<Run>, Unavailable> {
        let mut runs = self
            .client
            .runs(self.branch.as_deref(), &self.sha)
            .map_err(|error| self.refused(error))?;
        runs.sort_by(|a, b| b.created.cmp(&a.created).then(b.id.cmp(&a.id)));
        Ok(runs)
    }

    /// Where the runs of HEAD stand, as the Mac's CI panel sums them up; `None` without runs.
    pub fn summary(&self) -> Result<Option<State>, Unavailable> {
        Ok(Run::current_state(&self.runs()?))
    }

    /// The newest `limit` runs with their jobs; a run whose jobs cannot be read lists none.
    pub fn listed(&self, limit: usize) -> Result<Vec<Listed>, Unavailable> {
        let mut runs = self.runs()?;
        runs.truncate(limit);
        Ok(runs
            .into_iter()
            .map(|run| {
                let jobs = self.client.jobs(&run).map_err(|error| self.refused(error));
                (run, jobs)
            })
            .collect())
    }

    /// Run `run` of HEAD and its job `job`, when one is named.
    pub fn find(&self, run: u64, job: Option<u64>) -> Result<(Run, Option<Job>), Unavailable> {
        let run = self
            .runs()?
            .into_iter()
            .find(|r| r.id == run)
            .ok_or_else(|| gone(format!("run {run}")))?;
        let Some(job) = job else {
            return Ok((run, None));
        };
        let found = self
            .client
            .jobs(&run)
            .map_err(|error| self.refused(error))?
            .into_iter()
            .find(|j| j.id == job)
            .ok_or_else(|| gone(format!("job {job}")))?;
        Ok((run, Some(found)))
    }

    /// Job `job` of run `run` and up to `max` lines of its log around the failure, as the Mac sends them to the iPhone.
    pub fn log(&self, run: u64, job: u64, max: usize) -> Result<(Job, LogTail), Unavailable> {
        let (_, job) = self.find(run, Some(job))?;
        let job = job.ok_or_else(|| gone(format!("job of run {run}")))?;
        let raw = self.client.log(&job).map_err(|error| self.refused(error))?;
        let all = crate::log::lines(&raw);
        let mut lines = crate::log::excerpt(&all, max)
            .lines()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        ide_core::redact::redact_lines(&mut lines);
        let tail = LogTail {
            lines,
            truncated: all.len() > max,
        };
        Ok((job, tail))
    }

    /// Re-runs the failed jobs of run `run` of HEAD.
    pub fn rerun(&self, run: u64) -> Result<(), Unavailable> {
        let (run, _) = self.find(run, None)?;
        self.client.rerun_failed(&run).map_err(|error| self.refused(error))
    }

    fn refused(&self, error: Error) -> Unavailable {
        refused(error, &SignIn::of(self.client.forge()), self.had_token)
    }
}

/// A missing or refused token asks to sign in; a repository that is not found without a token may be private.
fn refused(error: Error, sign_in: &SignIn, had_token: bool) -> Unavailable {
    match error {
        Error::Unauthorized { .. } => Unavailable::SignIn {
            sign_in: sign_in.clone(),
            refused: had_token,
        },
        Error::NotFound { .. } if !had_token => Unavailable::SignIn {
            sign_in: sign_in.clone(),
            refused: false,
        },
        other => Unavailable::Failed(other),
    }
}

fn gone(what: String) -> Unavailable {
    Unavailable::Failed(Error::NotFound { what })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::{Commands, Printed};
    use crate::http::{Method, Recorded};

    struct NoTools;

    impl Commands for NoTools {
        fn run(&self, _program: &str, _args: &[&str]) -> Option<Printed> {
            None
        }
    }

    fn auth(environment: &[(&str, &str)]) -> Auth {
        let environment = environment
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        Auth::new(Arc::new(ide_secrets::NotReady), Arc::new(NoTools), environment)
    }

    const RUNS: &str = "https://api.github.com/repos/acme/widget/actions/runs?head_sha=abc&per_page=30";
    const JOBS_7: &str = "https://api.github.com/repos/acme/widget/actions/runs/7/jobs?filter=latest&per_page=100";
    const JOBS_8: &str = "https://api.github.com/repos/acme/widget/actions/runs/8/jobs?filter=latest&per_page=100";

    fn github() -> Recorded {
        let runs = r#"{"workflow_runs":[
            {"id":7,"name":"CI","status":"completed","conclusion":"failure","html_url":"u","head_branch":"main",
             "head_sha":"abc","run_number":3,"created_at":"2026-12-01T10:00:00Z"},
            {"id":8,"name":"Lint","status":"completed","conclusion":"success","html_url":"u","head_branch":"main",
             "head_sha":"abc","run_number":4,"created_at":"2026-12-01T11:00:00Z"}]}"#;
        let jobs = r#"{"jobs":[{"id":42,"run_id":7,"name":"test","status":"completed","conclusion":"failure",
             "html_url":"j","steps":[]}]}"#;
        Recorded::new()
            .answer(Method::Get, RUNS, 200, runs, &[])
            .answer(Method::Get, JOBS_7, 200, jobs, &[])
            .answer(Method::Get, JOBS_8, 200, r#"{"jobs":[]}"#, &[])
    }

    fn open(transport: Recorded, environment: &[(&str, &str)]) -> Result<FolderCi, Unavailable> {
        FolderCi::open(
            &auth(environment),
            &[],
            Arc::new(transport),
            "git@github.com:acme/widget.git",
            Some("main"),
            "abc",
        )
    }

    #[test]
    fn a_folder_lists_the_runs_of_its_head_newest_first_and_sums_them_up() {
        let ci = open(github(), &[("GH_TOKEN", "t")]).unwrap();
        assert_eq!(ci.source(), Some(&Source::Environment("GH_TOKEN")));
        assert_eq!(ci.summary().unwrap(), Some(State::Failed));
        let listed = ci.listed(10).unwrap();
        let ids: Vec<_> = listed
            .iter()
            .map(|(run, jobs)| (run.id, jobs.as_ref().map(Vec::len).ok()))
            .collect();
        assert_eq!(ids, [(8, Some(0)), (7, Some(1))]);
        let (run, job) = ci.find(7, Some(42)).unwrap();
        assert_eq!((run.id, job.map(|j| j.name)), (7, Some("test".into())));
        assert!(matches!(
            ci.find(9, None),
            Err(Unavailable::Failed(Error::NotFound { .. }))
        ));
    }

    #[test]
    fn a_run_whose_jobs_cannot_be_read_says_why_instead_of_having_none() {
        let runs = r#"{"workflow_runs":[{"id":7,"name":"CI","status":"completed","conclusion":"failure","html_url":"u",
             "head_branch":"main","head_sha":"abc","run_number":3,"created_at":"2026-12-01T10:00:00Z"}]}"#;
        let transport =
            Recorded::new()
                .answer(Method::Get, RUNS, 200, runs, &[])
                .answer(Method::Get, JOBS_7, 500, "", &[]);
        let listed = open(transport, &[("GH_TOKEN", "t")]).unwrap().listed(10).unwrap();
        assert!(matches!(&listed[..], [(run, Err(Unavailable::Failed(_)))] if run.id == 7));
    }

    #[test]
    fn without_a_token_the_folder_asks_to_sign_in_on_the_host() {
        let transport = Recorded::new().answer(Method::Get, RUNS, 404, r#"{"message":"Not Found"}"#, &[]);
        let ci = open(transport, &[]).unwrap();
        let Err(Unavailable::SignIn { sign_in, refused }) = ci.runs() else {
            panic!("no sign-in");
        };
        assert!(!refused);
        assert_eq!(sign_in.command, "gh auth login --hostname github.com");
        let refusing = Recorded::new().answer(Method::Get, RUNS, 401, "{}", &[]);
        let said = open(refusing, &[("GH_TOKEN", "old")]).unwrap().runs().unwrap_err();
        assert!(
            said.to_string()
                .starts_with("github.com refused the token; no token for github.com"),
            "{said}"
        );
    }

    #[test]
    fn a_remote_on_no_known_service_names_its_host() {
        let unknown = FolderCi::open(
            &auth(&[]),
            &[],
            Arc::new(Recorded::new()),
            "git@git.example.org:a/b.git",
            None,
            "abc",
        );
        assert_eq!(unknown.unwrap_err(), Unavailable::Unknown("git.example.org".into()));
    }
}
