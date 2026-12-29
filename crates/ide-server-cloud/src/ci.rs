//! A workspace's CI for the iPhone: the state of the branch's latest run in the list, its runs and jobs, a job's log,
//! rerunning the failed jobs and what an agent gets about a failure. The app asks for the same of a workspace it has
//! open, with the client of its CI panel and its own [`Words`]. While no Mac client has the workspace open, the server
//! carries out the commands (stage 6d, E301): the token comes from this machine only, `gh`, `glab` or the login
//! shell's environment (E302), and only a folder the user trusts talks to the service, as on the Mac (E22).

use std::path::Path;
use std::sync::Arc;

use ide_ci::{FolderCi, Job, Listed, Network, Run, State, Unavailable};
use ide_companion::{Action, CiEnd, CiJob, CiRun, CiSummary, CiView, Detail, Status, TextTail, Want};
use ide_core::explain::{Explain, Explained};
use ide_git::Repository;
use ide_server_agents::sessions::Agent;
use ide_server_factory::forge::{auth, remote};
use ide_server_tabs::place::not_trusted;
use ide_thread::Attachment;
use splat_i18n::{t, tf};

use super::Host;
use super::commands::{By, Handled, refused};
use super::companion::Identity;
use super::git::{repo, repo_of};
use super::open::place;

/// How many runs of the branch the iPhone lists.
const RUNS: usize = 10;
/// How many lines of a job's log the iPhone gets.
const LOG_LINES: usize = 400;
/// How many lines of a failed job's log go to the agent, as the CI panel sends them.
const EXCERPT_LINES: usize = 120;

/// What the server does with `action` about a workspace's CI, `None` for any other action.
pub(crate) fn carry_out(
    hub: &dyn Host,
    identity: &Identity,
    agents: &[Agent],
    action: &Action,
    by: &By<'_>,
) -> Option<Handled> {
    let workspace = match action {
        Action::Fetch(Want::Ci { workspace } | Want::JobLog { workspace, .. })
        | Action::RerunCi { workspace, .. }
        | Action::FixCi { workspace, .. } => workspace,
        _ => return None,
    };
    let place = match place(hub, identity, agents, workspace) {
        Ok(place) => place,
        Err(why) => return Some(refused(why)),
    };
    if !place.trusted {
        return Some(refused(not_trusted()));
    }
    let ci = match repo(hub, &place).and_then(|repo| open(hub, &repo)) {
        Ok(ci) => ci,
        Err(why) => return Some(Handled::Refused(why.0)),
    };
    Some(match action {
        Action::Fetch(Want::Ci { .. }) => detailed(runs(&ci, SERVER)),
        Action::Fetch(Want::JobLog { job, .. }) => detailed(job_ids(job).and_then(|job| log(&ci, job, SERVER))),
        Action::RerunCi { run, .. } => match run_id(run).and_then(|run| rerun(&ci, run, SERVER)) {
            Ok(()) => Handled::Done,
            Err(why) => Handled::Refused(why.0),
        },
        Action::FixCi { job, .. } => match job_ids(job).and_then(|job| failure(&ci, job, SERVER)) {
            Ok(failure) => fix(hub, identity, agents, workspace, failure, by),
            Err(why) => Handled::Refused(why.0),
        },
        _ => return None,
    })
}

fn detailed(detail: Result<Detail, Explained>) -> Handled {
    match detail {
        Ok(detail) => Handled::Detail(detail),
        Err(why) => Handled::Refused(why.0),
    }
}

/// The state of the latest run of the branch the trusted folder `folder` has checked out, as the iPhone's list shows
/// it; kept for a minute, since it asks the service.
pub(crate) fn summary(hub: &dyn Host, folder: &Path) -> Option<CiSummary> {
    hub.companion().ci().get(folder, || {
        let repo = repo_of(hub, folder, ide_git::Policy::Trusted)?;
        // Most folders have no CI to open, and the CI view of the workspace says why.
        let ci = open(hub, &repo).ok()?;
        let state = (ci.summary()).inspect_err(|why| ide_core::diag::report("reading a workspace's CI", why));
        Some(summed_up(state.ok()??))
    })
}

/// `state` as the iPhone shows it beside a workspace.
pub fn summed_up(state: State) -> CiSummary {
    CiSummary {
        status: status(state),
        end: end(state),
        text: word(state).to_owned(),
    }
}

/// The CI of the branch `repo` has checked out, with the token this machine has for its service.
fn open(hub: &dyn Host, repo: &Repository) -> Result<FolderCi, Explained> {
    let (_, url) = remote(repo)
        .map_err(|why| Explained(why.explain()))?
        .ok_or_else(|| Explained(t("Das Repository hat kein Remote.").to_owned()))?;
    let unread = |why: ide_git::Error| Explained(why.explain());
    let sha = (repo.head().map_err(unread)?)
        .ok_or_else(|| Explained(t("Das Repository hat noch keinen Commit.").to_owned()))?;
    let branch = repo.current_branch().map_err(unread)?;
    let auth = auth(
        hub.agents().login_environment().to_vec(),
        hub.companion().unsaved_tokens().clone(),
    );
    FolderCi::open(
        &auth,
        &hub.ci_rules(),
        Arc::new(Network::new()),
        &url,
        branch.as_deref(),
        sha.as_ref(),
    )
    .map_err(|why| Explained(why.to_string()))
}

/// How a host words why a folder's CI cannot be shown.
pub type Words = fn(&Unavailable) -> String;

/// The server's [`Words`], which say how to sign in on its machine.
const SERVER: Words = ToString::to_string;

/// What the iPhone reads about a run or job that is not there any more.
pub fn gone() -> &'static str {
    t("Den CI-Lauf gibt es nicht mehr. Bitte neu laden.")
}

/// The run and the job the iPhone names by `id`, a [`CiJob::id`].
pub fn job_ids(id: &str) -> Result<(u64, u64), Explained> {
    parse_job(id).ok_or_else(|| Explained(gone().to_owned()))
}

/// The run the iPhone names by `id`, a [`CiRun::id`].
pub fn run_id(id: &str) -> Result<u64, Explained> {
    id.parse().map_err(|_| Explained(gone().to_owned()))
}

/// The newest runs of the branch with their jobs; blocks on the network.
pub fn runs(ci: &FolderCi, words: Words) -> Result<Detail, Explained> {
    let listed = ci.listed(RUNS).map_err(|why| Explained(words(&why)))?;
    Ok(view(ci.branch(), &listed, words))
}

/// The end of job `job`'s log of run `run`, secrets masked; blocks on the network.
pub fn log(ci: &FolderCi, (run, job): (u64, u64), words: Words) -> Result<Detail, Explained> {
    let (job, tail) = ci.log(run, job, LOG_LINES).map_err(|why| Explained(words(&why)))?;
    let mut text = TextTail::of(&job.name, tail.lines, LOG_LINES);
    text.truncated |= tail.truncated;
    if text.lines.is_empty() && job.state == State::Skipped {
        text.reason = Some(t("Der Job wurde übersprungen und hat kein Log.").to_owned());
    }
    Ok(Detail::Text(text))
}

/// Starts the failed jobs of run `run` again; blocks on the network.
pub fn rerun(ci: &FolderCi, run: u64, words: Words) -> Result<(), Explained> {
    ci.rerun(run).map_err(|why| Explained(words(&why)))
}

/// What an agent gets to repair a failed job.
#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    /// The prompt, which names the job, its run and the service.
    pub draft: String,
    /// The failing part of the job's log, secrets masked.
    pub log: Attachment,
}

/// What failed in job `job` of run `run`, for an agent; blocks on the network.
pub fn failure(ci: &FolderCi, (run, job): (u64, u64), words: Words) -> Result<Failure, Explained> {
    let (run, job) = ci.find(run, job).map_err(|why| Explained(words(&why)))?;
    let raw = (ci.client().log(&job)).map_err(|error| Explained(words(&Unavailable::Failed(error))))?;
    let excerpt = ide_ci::log::excerpt(&ide_ci::log::lines(&raw), EXCERPT_LINES);
    let mut lines: Vec<String> = excerpt.lines().map(str::to_owned).collect();
    ide_core::redact::redact_lines(&mut lines);
    let title = title(&run);
    Ok(Failure {
        draft: tf(
            "Der CI-Job „{}“ von „{}“ ({}) ist fehlgeschlagen. Finde die Ursache und schlag eine Korrektur vor; der Log-Ausschnitt hängt an.",
            &[&job.name, &title, &ci.client().forge().to_string()],
        ),
        log: Attachment::External {
            label: tf("CI-Log: {}", &[&job.name]),
            source: format!("an excerpt of the log of the CI job \"{}\" ({title})", job.name),
            text: lines.join("\n"),
        },
    })
}

/// Starts an agent in `workspace` with `failure`.
fn fix(
    hub: &dyn Host,
    identity: &Identity,
    agents: &[Agent],
    workspace: &str,
    failure: Failure,
    by: &By<'_>,
) -> Handled {
    let new = super::open::NewThread {
        workspace,
        agent: "claude",
        prompt: Some(&failure.draft),
        attachments: vec![failure.log],
        by: &By {
            key: None,
            actor: by.actor.clone(),
            sent: by.sent,
            spoken: false,
        },
    };
    super::open::agent_with(hub, identity, agents, new)
}

fn title(run: &Run) -> String {
    format!("{} #{}", run.name, run.number)
}

/// The iPhone's view of `runs` of `branch`, each with its jobs.
fn view(branch: Option<&str>, runs: &[Listed], words: Words) -> Detail {
    let runs: Vec<CiRun> = runs.iter().map(|(run, jobs)| run_view(run, jobs, words)).collect();
    let reason = runs
        .is_empty()
        .then(|| t("Für diesen Branch gibt es keine CI-Läufe.").to_owned());
    Detail::Ci(CiView {
        branch: branch.unwrap_or_default().to_owned(),
        runs,
        reason,
    })
}

fn run_view(run: &Run, jobs: &Result<Vec<Job>, Unavailable>, words: Words) -> CiRun {
    let jobs_reason = jobs.as_ref().err().map(words);
    CiRun {
        id: run.id.to_string(),
        title: title(run),
        status: status(run.state),
        end: end(run.state),
        commit: run.sha.chars().take(8).collect(),
        at: run.created.and_then(|s| u64::try_from(s).ok()).map(|s| s * 1000),
        jobs: jobs
            .iter()
            .flatten()
            .map(|job| CiJob {
                id: format!("{}-{}", job.run, job.id),
                name: job.name.clone(),
                status: status(job.state),
                end: end(job.state),
            })
            .collect(),
        jobs_reason,
    }
}

fn parse_job(id: &str) -> Option<(u64, u64)> {
    let (run, job) = id.split_once('-')?;
    Some((run.parse().ok()?, job.parse().ok()?))
}

/// Where a CI run or job stands, as the iPhone shows it.
fn status(state: State) -> Status {
    match state {
        State::Queued | State::Running => Status::Running,
        State::Failed => Status::Failed,
        State::Manual => Status::Waiting,
        State::Success | State::Cancelled | State::Skipped | State::Neutral => Status::Idle,
    }
}

/// How a finished CI run or job ended, as the iPhone tells success from the rest.
fn end(state: State) -> CiEnd {
    match state {
        State::Cancelled => CiEnd::Cancelled,
        State::Skipped => CiEnd::Skipped,
        State::Neutral => CiEnd::Neutral,
        State::Success | State::Queued | State::Running | State::Failed | State::Manual => CiEnd::Success,
    }
}

/// The state in a word, as the CI panel names it.
fn word(state: State) -> &'static str {
    match state {
        State::Queued => t("wartet"),
        State::Running => t("läuft"),
        State::Success => t("erfolgreich"),
        State::Failed => t("fehlgeschlagen"),
        State::Cancelled => t("abgebrochen"),
        State::Skipped => t("übersprungen"),
        State::Manual => t("wartet auf Start von Hand"),
        State::Neutral => t("ohne Ergebnis"),
    }
}

#[cfg(test)]
pub(crate) mod tests;
