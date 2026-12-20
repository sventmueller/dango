//! A workspace's CI for the iPhone while no Mac client has it open (stage 6d, E301): the state of the branch's latest
//! run in the list, its runs and jobs, a job's log, rerunning the failed jobs and handing a failure to an agent. The
//! token comes from this machine only, `gh`, `glab` or the login shell's environment (E302), and only a folder the
//! user trusts talks to the service, as on the Mac (E22).

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ide_ci::{Auth, FolderCi, Job, Network, Run, State, Supervised, Unavailable};
use ide_companion::{Action, CiEnd, CiJob, CiRun, CiSummary, CiView, Detail, Status, TextTail, Want};
use ide_core::explain::Explained;
use ide_git::{Repository, StatusOptions, Untracked};
use ide_thread::Attachment;
use splat_i18n::{t, tf};

use super::carry::{By, Handled, refused};
use super::git::repo;
use super::open::{not_trusted, place};
use super::state::Agent;
use crate::bridge::Identity;
use crate::hub::Hub;

/// How many runs of the branch the iPhone lists.
const RUNS: usize = 10;
/// How many lines of a job's log the iPhone gets.
const LOG_LINES: usize = 400;
/// How many lines of a failed job's log go to the agent, as the CI panel sends them.
const EXCERPT_LINES: usize = 120;
/// How long `gh` or `glab` may take to name a token.
const ASK_TOKEN: Duration = Duration::from_secs(10);

/// What the server does with `action` about a workspace's CI, `None` for any other action.
pub(crate) fn carry_out(
    hub: &Hub,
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
        Action::Fetch(Want::Ci { .. }) => match ci.listed(RUNS) {
            Ok(runs) => Handled::Detail(view(ci.branch(), &runs)),
            Err(why) => unavailable(&why),
        },
        Action::Fetch(Want::JobLog { job, .. }) => match parse_job(job) {
            Some((run, job)) => log(&ci, run, job),
            None => refused(gone()),
        },
        Action::RerunCi { run, .. } => match run.parse::<u64>() {
            Ok(run) => match ci.rerun(run) {
                Ok(()) => Handled::Done,
                Err(why) => unavailable(&why),
            },
            Err(_) => refused(gone()),
        },
        Action::FixCi { job, .. } => match parse_job(job) {
            Some((run, job)) => fix(hub, identity, agents, (workspace, &ci), (run, job), by),
            None => refused(gone()),
        },
        _ => return None,
    })
}

/// The state of the latest run of the branch the trusted folder `folder` has checked out, as the iPhone's list shows
/// it; kept for a minute, since it asks the service.
pub(crate) fn summary(hub: &Hub, folder: &Path) -> Option<CiSummary> {
    hub.companion().ci().get(folder, || {
        let git = hub.agents().git().git()?;
        let repo = git.discover(folder, ide_git::Policy::Trusted).ok()?;
        let state = open(hub, &repo).ok()?.summary().ok()??;
        Some(CiSummary {
            status: status(state),
            end: end(state),
            text: word(state).to_owned(),
        })
    })
}

/// The CI of the branch `repo` has checked out, with the token this machine has for its service.
fn open(hub: &Hub, repo: &Repository) -> Result<FolderCi, Explained> {
    let (_, url) = remote(repo).ok_or_else(|| Explained(t("Das Repository hat kein Remote.").to_owned()))?;
    let sha = (repo.head().ok().flatten())
        .ok_or_else(|| Explained(t("Das Repository hat noch keinen Commit.").to_owned()))?;
    let branch = repo.current_branch().ok().flatten();
    let auth = auth(hub.agents().login_environment());
    FolderCi::open(
        &auth,
        &[],
        Arc::new(Network::new()),
        &url,
        branch.as_deref(),
        sha.as_ref(),
    )
    .map_err(|why| Explained(why.to_string()))
}

/// The tokens of this machine for a service, with `login`, the login shell's environment: the app's own, `gh` and
/// `glab`, and the environment's variables (E302).
pub(crate) fn auth(login: Vec<(String, String)>) -> Auth {
    let commands = Supervised::new(ide_process::Supervisor::global(), login.clone(), ASK_TOKEN);
    Auth::new(Arc::new(ide_secrets::Keychain::of_app()), Arc::new(commands), login)
}

/// The remote the branch tracks, else `origin`, else the first, with its fetch URL, as the CI panel picks it.
pub(crate) fn remote(repo: &Repository) -> Option<(String, String)> {
    let remotes = repo.remotes().ok()?;
    let tracked = (repo.status(StatusOptions {
        untracked: Untracked::No,
        ignored: false,
    }))
    .ok()
    .and_then(|status| status.branch.upstream)
    .and_then(|upstream| upstream.split_once('/').map(|(remote, _)| remote.to_owned()));
    let remote = tracked
        .and_then(|name| remotes.iter().find(|r| r.name == name))
        .or_else(|| remotes.iter().find(|r| r.name == "origin"))
        .or_else(|| remotes.first())?;
    Some((remote.name.clone(), remote.fetch_url.clone()?))
}

fn unavailable(why: &Unavailable) -> Handled {
    Handled::Refused(why.to_string())
}

fn gone() -> &'static str {
    t("Den CI-Lauf gibt es nicht mehr. Bitte neu laden.")
}

/// The end of job `job`'s log of run `run`, secrets masked.
fn log(ci: &FolderCi, run: u64, job: u64) -> Handled {
    match ci.log(run, job, LOG_LINES) {
        Ok((job, tail)) => {
            let mut lines = tail.lines;
            ide_core::redact::redact_lines(&mut lines);
            let mut text = TextTail::of(&job.name, lines, LOG_LINES);
            text.truncated |= tail.truncated;
            if text.lines.is_empty() && job.state == State::Skipped {
                text.reason = Some(t("Der Job wurde übersprungen und hat kein Log.").to_owned());
            }
            Handled::Detail(Detail::Text(text))
        }
        Err(why) => unavailable(&why),
    }
}

/// Starts an agent in `workspace` with what failed in job `job` of run `run` and the failing part of its log.
fn fix(
    hub: &Hub,
    identity: &Identity,
    agents: &[Agent],
    (workspace, ci): (&str, &FolderCi),
    (run, job): (u64, u64),
    by: &By<'_>,
) -> Handled {
    let (run, job) = match ci.find(run, Some(job)) {
        Ok((run, Some(job))) => (run, job),
        Ok((_, None)) => return refused(gone()),
        Err(why) => return unavailable(&why),
    };
    let raw = match ci.client().log(&job) {
        Ok(raw) => raw,
        Err(error) => return Handled::Refused(error.to_string()),
    };
    let excerpt = ide_ci::log::excerpt(&ide_ci::log::lines(&raw), EXCERPT_LINES);
    let title = format!("{} #{}", run.name, run.number);
    let draft = tf(
        "Der CI-Job „{}“ von „{}“ ({}) ist fehlgeschlagen. Finde die Ursache und schlag eine Korrektur vor; der Log-Ausschnitt hängt an.",
        &[&job.name, &title, &ci.client().forge().to_string()],
    );
    let log = Attachment::External {
        label: tf("CI-Log: {}", &[&job.name]),
        source: format!("an excerpt of the log of the CI job \"{}\" ({title})", job.name),
        text: excerpt,
    };
    let new = super::open::NewThread {
        workspace,
        agent: "claude",
        prompt: Some(&draft),
        attachments: vec![log],
        by: &By {
            key: None,
            actor: by.actor.clone(),
            sent: by.sent,
        },
    };
    super::open::agent_with(hub, identity, agents, new)
}

/// The iPhone's view of `runs` of `branch`, each with its jobs.
fn view(branch: Option<&str>, runs: &[(Run, Vec<Job>)]) -> Detail {
    let runs: Vec<CiRun> = runs.iter().map(|(run, jobs)| run_view(run, jobs)).collect();
    let reason = runs
        .is_empty()
        .then(|| t("Für diesen Branch gibt es keine CI-Läufe.").to_owned());
    Detail::Ci(CiView {
        branch: branch.unwrap_or_default().to_owned(),
        runs,
        reason,
    })
}

/// The run as the iPhone lists it.
fn run_view(run: &Run, jobs: &[Job]) -> CiRun {
    CiRun {
        id: run.id.to_string(),
        title: format!("{} #{}", run.name, run.number),
        status: status(run.state),
        end: end(run.state),
        commit: run.sha.chars().take(8).collect(),
        at: run.created.and_then(|s| u64::try_from(s).ok()).map(|s| s * 1000),
        jobs: jobs
            .iter()
            .map(|job| CiJob {
                id: format!("{}-{}", job.run, job.id),
                name: job.name.clone(),
                status: status(job.state),
                end: end(job.state),
            })
            .collect(),
    }
}

/// The run and job a [`CiJob::id`] names.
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
