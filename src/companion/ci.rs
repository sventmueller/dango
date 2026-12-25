//! The CI of a workspace's branch for the iPhone: runs and jobs, a job's log, rerunning and handing a failure to an
//! agent (E252). Only for a folder the user trusts, as the CI panel talks to the service only there.

use std::rc::Rc;

use ide_ci::{Client, Job, Run};
use ide_companion::{CiJob, CiRun, CiView, Detail, TextTail};
use ide_core::explain::{Explain, Explained};
use splat_i18n::t;

use ide_ui_companion::{Answer, At, Off, no_workspace, not_trusted};

use super::{ci_end, ci_status, find_controller};
use crate::window::AppContext;

/// How many runs of the branch the iPhone lists.
const RUNS: usize = 10;
/// How many lines of a job's log the iPhone gets.
const LOG_LINES: usize = 400;
/// How many lines of a failed job's log go to the agent, as the CI panel sends them.
const EXCERPT_LINES: usize = 120;

/// A workspace's CI as found on the main thread: the panel's client if it read one, and the repository.
struct Ci {
    client: Option<Client>,
    remote: bool,
    at: At,
}

impl Ci {
    fn of(cx: &AppContext, prefix: &str, workspace: &str) -> Result<Ci, Explained> {
        let controller = find_controller(cx, prefix, workspace).ok_or_else(|| Explained(no_workspace().to_owned()))?;
        if !controller.folder().is_trusted() {
            return Err(Explained(not_trusted().to_owned()));
        }
        Ok(Ci {
            client: crate::ci_panel::client_of(&controller),
            remote: crate::window::remote_of(&controller).is_some(),
            at: At::of(cx.companion(), prefix, workspace)?,
        })
    }

    /// The client of the folder's service; blocks on the network.
    fn client(&self) -> Result<Client, Explained> {
        if let Some(client) = &self.client {
            return Ok(client.clone());
        }
        if self.remote {
            return Err(Explained(
                t("Der Mac hat die CI dieses Arbeitsbereichs noch nicht gelesen. Öffne ihr Panel auf dem Mac.")
                    .to_owned(),
            ));
        }
        crate::ci_panel::client(self.at.root()).map_err(|e| Explained(crate::ci_panel::problem(&e)))
    }

    /// The branch and HEAD commit; blocks.
    fn head(&self) -> Result<(Option<String>, String), Explained> {
        let repo = self.at.repo()?;
        let unread = |error: ide_git::Error| Explained(error.explain());
        let sha = (repo.head().map_err(unread)?)
            .ok_or_else(|| Explained(t("Das Repository hat noch keinen Commit.").to_owned()))?;
        Ok((repo.current_branch().map_err(unread)?, sha.to_string()))
    }

    /// The runs of the branch, newest first; blocks on the network.
    fn runs(&self, client: &Client) -> Result<(Option<String>, Vec<Run>), Explained> {
        let (branch, sha) = self.head()?;
        let runs = newest(client, branch.as_deref(), &sha)?;
        Ok((branch, runs))
    }

    /// Run `run` of the branch and its job `job`, when one is named; blocks on the network.
    fn find(&self, client: &Client, run: u64, job: Option<u64>) -> Result<(Run, Option<Job>), Explained> {
        let (_, runs) = self.runs(client)?;
        pick(client, runs, run, job)
    }
}

/// The newest runs of commit `sha` or `branch`, newest first; blocks on the network.
fn newest(client: &Client, branch: Option<&str>, sha: &str) -> Result<Vec<Run>, Explained> {
    let mut runs = client
        .runs(branch, sha)
        .map_err(|e| Explained(crate::ci_panel::problem(&e)))?;
    runs.sort_by(|a, b| b.created.cmp(&a.created).then(b.id.cmp(&a.id)));
    runs.truncate(RUNS);
    Ok(runs)
}

/// Run `run` among `runs` and its job `job`, when one is named; blocks on the network.
fn pick(client: &Client, runs: Vec<Run>, run: u64, job: Option<u64>) -> Result<(Run, Option<Job>), Explained> {
    let run = runs
        .into_iter()
        .find(|r| r.id == run)
        .ok_or_else(|| Explained(gone()))?;
    let Some(job) = job else {
        return Ok((run, None));
    };
    let jobs = client.jobs(&run).map_err(|e| Explained(crate::ci_panel::problem(&e)))?;
    let job = jobs
        .into_iter()
        .find(|j| j.id == job)
        .ok_or_else(|| Explained(gone()))?;
    Ok((run, Some(job)))
}

/// The iPhone's view of `runs` of `branch`, each with its jobs; blocks on the network.
fn ci_view(client: &Client, branch: Option<String>, runs: &[Run]) -> Detail {
    let runs: Vec<CiRun> = runs.iter().map(|run| run_view(run, client.jobs(run))).collect();
    let reason = runs
        .is_empty()
        .then(|| t("Für diesen Branch gibt es keine CI-Läufe.").to_owned());
    Detail::Ci(CiView {
        branch: branch.unwrap_or_default(),
        runs,
        reason,
    })
}

/// The end of `job`'s log as the iPhone shows it, with secrets masked; blocks on the network.
fn log_tail(client: &Client, job: &Job) -> Result<Detail, Explained> {
    let raw = client.log(job).map_err(|e| Explained(crate::ci_panel::problem(&e)))?;
    let all = ide_ci::log::lines(&raw);
    let mut lines = ide_ci::log::excerpt(&all, LOG_LINES)
        .lines()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    ide_core::redact::redact_lines(&mut lines);
    let mut tail = TextTail::of(&job.name, lines, LOG_LINES);
    tail.truncated |= all.len() > LOG_LINES;
    if tail.lines.is_empty() && job.state == ide_ci::State::Skipped {
        tail.reason = Some(t("Der Job wurde übersprungen und hat kein Log.").to_owned());
    }
    Ok(Detail::Text(tail))
}

/// What an agent gets about failed `job` of `run`: the job, the run's title, the forge and the log's failing part;
/// blocks on the network.
fn fix_material(client: &Client, run: &Run, job: Job) -> Result<(Job, String, String, String), Explained> {
    let raw = client.log(&job).map_err(|e| Explained(crate::ci_panel::problem(&e)))?;
    let excerpt = ide_ci::log::excerpt(&ide_ci::log::lines(&raw), EXCERPT_LINES);
    Ok((
        job,
        format!("{} #{}", run.name, run.number),
        client.forge().to_string(),
        excerpt,
    ))
}

/// Starts the failed jobs of `run` again; blocks on the network.
fn rerun_failed(client: &Client, run: &Run) -> Result<(), Explained> {
    client
        .rerun_failed(run)
        .map_err(|e| Explained(crate::ci_panel::problem(&e)))
}

fn gone() -> String {
    t("Den CI-Lauf gibt es nicht mehr. Bitte neu laden.").to_owned()
}

/// The id the iPhone knows job `job` by, which names its run too.
fn job_id(job: &Job) -> String {
    format!("{}-{}", job.run, job.id)
}

/// The run and job a [`job_id`] names.
fn parse_job(id: &str) -> Option<(u64, u64)> {
    let (run, job) = id.split_once('-')?;
    Some((run.parse().ok()?, job.parse().ok()?))
}

/// The run as the iPhone lists it.
fn run_view(run: &Run, jobs: Result<Vec<Job>, ide_ci::Error>) -> CiRun {
    let (jobs, jobs_reason) = match jobs {
        Ok(jobs) => (jobs, None),
        Err(error) => (Vec::new(), Some(crate::ci_panel::problem(&error))),
    };
    CiRun {
        id: run.id.to_string(),
        title: format!("{} #{}", run.name, run.number),
        status: ci_status(run.state),
        end: ci_end(run.state),
        commit: run.sha.chars().take(8).collect(),
        at: run.created.and_then(|s| u64::try_from(s).ok()).map(|s| s * 1000),
        jobs: jobs
            .iter()
            .map(|job| CiJob {
                id: job_id(job),
                name: job.name.clone(),
                status: ci_status(job.state),
                end: ci_end(job.state),
            })
            .collect(),
        jobs_reason,
    }
}

pub(super) fn runs(cx: &AppContext, prefix: &str, workspace: &str, answer: Answer) {
    let ci = match Ci::of(cx, prefix, workspace) {
        Ok(ci) => ci,
        Err(why) => return answer.done(Err(why)),
    };
    answer.detail_after(Off::Thread("companion-ci"), move || {
        let client = ci.client()?;
        let (branch, runs) = ci.runs(&client)?;
        Ok(ci_view(&client, branch, &runs))
    });
}

pub(super) fn log(cx: &AppContext, prefix: &str, workspace: &str, job: &str, answer: Answer) {
    let Some((run, job)) = parse_job(job) else {
        return answer.refuse(gone());
    };
    let ci = match Ci::of(cx, prefix, workspace) {
        Ok(ci) => ci,
        Err(why) => return answer.done(Err(why)),
    };
    answer.detail_after(Off::Thread("companion-ci"), move || {
        let client = ci.client()?;
        let (_, job) = ci.find(&client, run, Some(job))?;
        let job = job.ok_or_else(|| Explained(gone()))?;
        log_tail(&client, &job)
    });
}

pub(super) fn rerun(cx: &AppContext, prefix: &str, workspace: &str, run: &str, answer: Answer) {
    let Ok(run) = run.parse::<u64>() else {
        return answer.refuse(gone());
    };
    let ci = match Ci::of(cx, prefix, workspace) {
        Ok(ci) => ci,
        Err(why) => return answer.done(Err(why)),
    };
    let work = move || {
        let client = ci.client()?;
        let (run, _) = ci.find(&client, run, None)?;
        rerun_failed(&client, &run)
    };
    answer.after(Off::Thread("companion-ci"), work, |_, result, answer| {
        answer.done(result)
    });
}

pub(super) fn fix(cx: &AppContext, prefix: &str, workspace: &str, job: &str, answer: Answer) {
    let Some((run, job)) = parse_job(job) else {
        return answer.refuse(gone());
    };
    let ci = match Ci::of(cx, prefix, workspace) {
        Ok(ci) => ci,
        Err(why) => return answer.done(Err(why)),
    };
    let root = ci.at.root().to_path_buf();
    let work = move || {
        let client = ci.client()?;
        let (run, job) = ci.find(&client, run, Some(job))?;
        let job = job.ok_or_else(|| Explained(gone()))?;
        fix_material(&client, &run, job)
    };
    let (prefix, workspace) = (prefix.to_owned(), workspace.to_owned());
    let back = cx.back();
    answer.after(Off::Thread("companion-ci"), work, move |_, read, answer| {
        let Some(cx) = back.with(Rc::clone) else {
            return answer.refuse(no_workspace());
        };
        let cx = &cx;
        let result = read.and_then(|(job, run, place, excerpt)| {
            let controller =
                find_controller(cx, &prefix, &workspace).ok_or_else(|| Explained(no_workspace().to_owned()))?;
            // The window keeps its id when the user opens another folder in it.
            if controller.folder().project_root().as_ref() != Some(&root) {
                return Err(Explained(no_workspace().to_owned()));
            }
            if !controller.folder().is_trusted() {
                return Err(Explained(not_trusted().to_owned()));
            }
            let tab = crate::ci_panel::open_agent(&controller)
                .ok_or_else(|| Explained(t("Der Mac konnte den Thread nicht öffnen.").to_owned()))?;
            let log = ide_ui_agent::ci_log(&job.name, &run, &excerpt);
            Ok((tab, ide_ui_ci::agent_draft(&job.name, &run, &place), log))
        });
        match result {
            Ok((tab, text, log)) => ide_ui_companion::prompt(&tab, &text, vec![log], answer),
            Err(why) => answer.done(Err(why)),
        }
    });
}

#[cfg(test)]
mod tests;
