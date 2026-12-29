//! Reading what the panel shows, on the CI lane: the repository's remote, the service and token for it, and the runs
//! of HEAD with their jobs.

use std::path::Path;

use ide_ci::{Client, Error, Forge, Run, Source};
use ide_core::explain::Explain;
use ide_git::{StatusOptions, Untracked};

use super::work;
use ide_ci::panel::{Head, Loaded, RunRow, Snapshot, Tab};

/// How many runs get their jobs read.
const RUNS_WITH_JOBS: usize = 10;

/// HEAD's commit and branch, or why there is none.
pub(crate) fn head(root: &Path) -> Result<(ide_git::Repository, Head), Box<Loaded>> {
    head_at(root, &ide_git::Where::Here)
}

/// HEAD's commit and branch of `root` with git where `place` says, on a remote workspace's server for its copy.
pub(crate) fn head_at(root: &Path, place: &ide_git::Where) -> Result<(ide_git::Repository, Head), Box<Loaded>> {
    let Some(git) = ide_ui_git::git().and_then(|git| git.at(place)) else {
        return Err(Box::new(Loaded::NoGit));
    };
    let repo = match git.discover(root, ide_git::Policy::Trusted) {
        Ok(repo) => repo,
        Err(ide_git::Error::NotARepository { .. }) => return Err(Box::new(Loaded::NoRepository)),
        Err(ide_git::Error::GitMissing) => return Err(Box::new(Loaded::NoGit)),
        Err(error) => return Err(unread(&error)),
    };
    let Some(sha) = repo.head().map_err(|error| unread(&error))? else {
        return Err(Box::new(Loaded::NoCommit));
    };
    let branch = repo.current_branch().map_err(|error| unread(&error))?;
    let upstream = repo
        .resolve("@{upstream}")
        .map_err(|error| unread(&error))?
        .map(|commit| commit.to_string());
    Ok((
        repo,
        Head {
            sha: sha.to_string(),
            branch,
            upstream,
        },
    ))
}

/// Git failed to read what the panel needs, which is no answer such as "no remote".
fn unread(error: &ide_git::Error) -> Box<Loaded> {
    Box::new(Loaded::Failed(git_error(error), None))
}

fn git_error(error: &ide_git::Error) -> Error {
    Error::Git(error.explain())
}

/// Everything the panel shows for `root`, its git where `place` says, with `tab` open; `known` is the account name
/// known for the token found last time.
pub(crate) fn load(root: &Path, place: &ide_git::Where, known: Option<(String, Source, String)>, tab: Tab) -> Loaded {
    let (repo, head) = match head_at(root, place) {
        Ok(found) => found,
        Err(loaded) => return *loaded,
    };
    let url = match remote(&repo) {
        Ok(Some((_, url))) => url,
        Ok(None) => return Loaded::NoRemote,
        Err(error) => return *unread(&error),
    };
    let candidates = ide_ci::candidates(&url, &work::host_rules());
    let Some(first) = candidates.first() else {
        let host = ide_ci::RemoteUrl::parse(&url).map_or(url, |r| r.host);
        return Loaded::Unknown(host);
    };
    let Some(auth) = work::auth() else { return Loaded::NoGit };
    let mut credential = auth.fresh(first, &*work::network());
    let mut renewed = false;
    let RunsRead { forge, client, runs } = loop {
        let token = credential.as_ref().map(|c| c.token.clone());
        let (error, forge) = match read_runs(&candidates, token.clone(), &head) {
            Ok(read) => break read,
            Err(failed) => *failed,
        };
        let own = credential.as_ref().is_some_and(|c| c.source == Source::Keychain);
        if !(matches!(error, Error::Unauthorized { .. }) && own && !renewed) {
            return Loaded::refused(error, forge.unwrap_or_else(|| first.clone()), token.is_some());
        }
        renewed = true;
        match auth.renew(first, &*work::network(), token.as_deref().unwrap_or_default()) {
            Some(fresh) => credential = Some(fresh),
            None => return Loaded::refused(error, forge.unwrap_or_else(|| first.clone()), true),
        }
    };
    let kept = credential.as_ref().and_then(|c| c.account.clone());
    let source = credential.map(|c| c.source);
    let account = match (&known, &source) {
        _ if kept.is_some() => kept,
        (Some((host, known_source, name)), Some(found)) if *host == forge.host && known_source == found => {
            Some(name.clone())
        }
        (_, Some(_)) => client.account().ok(),
        _ => None,
    };
    let runs = runs
        .into_iter()
        .enumerate()
        .map(|(i, run)| with_jobs(&client, run, i < RUNS_WITH_JOBS))
        .collect();
    let listed = match tab {
        Tab::Runs => Ok(Vec::new()),
        Tab::Changes => client.changes(),
        Tab::Issues => client.issues(),
    };
    let (items, items_problem) = match listed {
        Ok(items) => (items, None),
        Err(error) => (Vec::new(), Some(crate::model::problem(&error))),
    };
    let (workflows, workflows_problem) = match ide_ci::manual_workflows(repo.root(), forge.kind) {
        Ok(workflows) => (workflows, None),
        Err(error) => (Vec::new(), Some(error.explain())),
    };
    Loaded::Ready(Box::new(Snapshot {
        head,
        client,
        source,
        account,
        runs,
        tab,
        items,
        items_problem,
        workflows,
        workflows_problem,
    }))
}

/// The client of `root`'s remote with the token of its host, as the panel finds them, for work beside the panel such
/// as the Leitstand's intake from issues; blocks on the network.
pub fn client(root: &Path) -> Result<Client, Error> {
    remote_client(root).map(|(_, client)| client)
}

/// The name of `root`'s remote the panel reads, with the client of its service and the token of its host, for
/// publishing an order there; blocks on the network.
pub fn remote_client(root: &Path) -> Result<(String, Client), Error> {
    let (repo, _) = head(root).map_err(|why| match *why {
        Loaded::Failed(error, _) => error,
        _ => Error::NotFound {
            what: "a git repository with a commit".into(),
        },
    })?;
    let (name, url) = remote(&repo)
        .map_err(|error| git_error(&error))?
        .ok_or_else(|| Error::NotFound { what: "remote".into() })?;
    let candidates = ide_ci::candidates(&url, &work::host_rules());
    let first = candidates.first().ok_or_else(|| Error::NotFound {
        what: "CI service".into(),
    })?;
    let auth = work::auth().ok_or_else(|| Error::Network("no login shell environment".into()))?;
    let token = auth.fresh(first, &*work::network()).map(|c| c.token);
    let forge = ide_ci::locate(&candidates, token.as_deref(), work::network())?;
    Ok((name, Client::new(forge, token, work::network())))
}

/// Whether `root` has a remote on a service the app knows and a token for its host, without asking the service;
/// unknown when git could not read it; blocks on `gh` or `glab`.
pub fn access(root: &Path) -> ide_ui_factory::model::detail::ForgeAccess {
    use ide_ui_factory::model::detail::ForgeAccess;
    let repo = match head(root) {
        Ok((repo, _)) => repo,
        Err(why) if matches!(*why, Loaded::Failed(..)) => return ForgeAccess::Unknown,
        Err(_) => return ForgeAccess::NoRemote,
    };
    let url = match remote(&repo) {
        Ok(Some((_, url))) => url,
        Ok(None) => return ForgeAccess::NoRemote,
        Err(_) => return ForgeAccess::Unknown,
    };
    let candidates = ide_ci::candidates(&url, &work::host_rules());
    let Some(first) = candidates.first() else {
        return ForgeAccess::NoRemote;
    };
    let token = work::auth().and_then(|auth| auth.fresh(first, &*work::network()));
    match token {
        Some(_) => ForgeAccess::Ready,
        None => ForgeAccess::NoToken {
            host: first.host.clone(),
        },
    }
}

/// The branch the remote of `root`'s service points its HEAD at, where a merge request goes by default; `None` also
/// when git could not read it, since the user then names the branch.
pub fn default_branch(root: &Path) -> Option<String> {
    default_branch_with(&ide_ui_git::git()?, root)
}

/// [`default_branch`] as `git` reads it, for a process that installs no hosts of the interface, such as the server.
pub fn default_branch_with(git: &ide_git::Git, root: &Path) -> Option<String> {
    let read = || {
        let repo = git.discover(root, ide_git::Policy::Trusted)?;
        match remote(&repo)? {
            Some((name, _)) => repo.default_branch(&name),
            None => Ok(None),
        }
    };
    match read() {
        Ok(branch) => branch,
        Err(ide_git::Error::NotARepository { .. }) => None,
        Err(error) => {
            ide_ui_common::diag::report("reading the remote's default branch", error);
            None
        }
    }
}

/// The runs of a commit on the forge that answered.
struct RunsRead {
    forge: Forge,
    client: Client,
    runs: Vec<Run>,
}

/// Why reading the runs failed, with the forge once it was found.
type ReadFailed = Box<(Error, Option<Forge>)>;

/// The runs of `head` on whichever of `candidates` answers.
fn read_runs(candidates: &[Forge], token: Option<String>, head: &Head) -> Result<RunsRead, ReadFailed> {
    let forge = ide_ci::locate(candidates, token.as_deref(), work::network()).map_err(|e| Box::new((e, None)))?;
    let client = Client::new(forge.clone(), token, work::network());
    match client.runs(head.branch.as_deref(), &head.sha) {
        Ok(runs) => Ok(RunsRead { forge, client, runs }),
        Err(error) => Err(Box::new((error, Some(forge)))),
    }
}

fn with_jobs(client: &Client, run: Run, read: bool) -> RunRow {
    let (jobs, problem) = if read {
        match client.jobs(&run) {
            Ok(jobs) => (jobs, None),
            Err(error) => (Vec::new(), Some(crate::model::problem(&error))),
        }
    } else {
        (Vec::new(), None)
    };
    RunRow { run, jobs, problem }
}

/// The name and fetch URL of the remote the current branch tracks, else `origin`'s, else the first one's; `None` when
/// there is none. That git could not say which one the branch tracks is an error, not a branch that tracks none.
fn remote(repo: &ide_git::Repository) -> ide_git::Result<Option<(String, String)>> {
    let remotes = repo.remotes()?;
    let status = repo.status(StatusOptions {
        untracked: Untracked::No,
        ignored: false,
    })?;
    let upstream = status.branch.upstream.as_deref();
    let tracked = upstream
        .and_then(|upstream| upstream.split_once('/'))
        .map(|(name, _)| name);
    let remote = tracked
        .and_then(|name| remotes.iter().find(|r| r.name == name))
        .or_else(|| remotes.iter().find(|r| r.name == "origin"))
        .or_else(|| remotes.first());
    Ok(remote.and_then(|remote| Some((remote.name.clone(), remote.fetch_url.clone()?))))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// A repository on a branch that tracks `work`, beside `origin`, and a git that fails for the commands named in
    /// the file `refused` beside it.
    fn repository(scratch: &Path) -> ide_git::Repository {
        let (root, bin) = (scratch.join("repo"), scratch.join("bin"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        let script = format!(
            "#!/bin/sh\nfor word in \"$@\"; do\n  if grep -qx -- \"$word\" '{}' 2>/dev/null; then echo 'fatal: broken' >&2; \
             exit 128; fi\ndone\nexec /usr/bin/git \"$@\"\n",
            scratch.join("refused").display()
        );
        std::fs::write(bin.join("git"), script).unwrap();
        std::fs::set_permissions(bin.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let environment = vec![
            ("PATH".to_string(), format!("{}:/usr/bin:/bin", bin.display())),
            ("HOME".to_string(), scratch.to_string_lossy().into_owned()),
            ("GIT_CONFIG_GLOBAL".to_string(), "/dev/null".to_string()),
            ("GIT_CONFIG_NOSYSTEM".to_string(), "1".to_string()),
        ];
        for args in [
            "init --quiet --initial-branch=main",
            "-c user.name=a -c user.email=a@example.com commit --quiet --allow-empty --message=a",
            "remote add origin https://github.com/acme/origin.git",
            "remote add work https://github.com/acme/work.git",
            "update-ref refs/remotes/work/main HEAD",
            "branch --quiet --set-upstream-to=work/main",
        ] {
            let done = std::process::Command::new("/usr/bin/git")
                .args(args.split(' '))
                .current_dir(&root)
                .env_clear()
                .envs(environment.clone())
                .status()
                .unwrap();
            assert!(done.success(), "{args}");
        }
        ide_git::Git::new(&ide_process::Supervisor::new(), environment)
            .discover(&root, ide_git::Policy::Trusted)
            .unwrap()
    }

    #[test]
    fn a_remote_git_cannot_read_is_unknown_and_origin_does_not_stand_in_for_the_tracked_one() {
        let scratch = ide_core::testing::scratch("ci-remote");
        let repo = repository(&scratch);
        assert_eq!(remote(&repo).unwrap().unwrap().0, "work");
        for refused in ["remote", "status"] {
            std::fs::write(scratch.join("refused"), refused).unwrap();
            let error = remote(&repo).expect_err(refused);
            assert!(
                matches!(*unread(&error), Loaded::Failed(Error::Git(_), None)),
                "{error}"
            );
        }
    }

    #[test]
    fn a_repository_without_a_remote_has_none() {
        let scratch = ide_core::testing::scratch("ci-no-remote");
        let repo = repository(&scratch);
        for name in ["origin", "work"] {
            let gone = std::process::Command::new("/usr/bin/git")
                .args(["remote", "remove", name])
                .current_dir(repo.root())
                .status()
                .unwrap();
            assert!(gone.success());
        }
        assert_eq!(remote(&repo).unwrap(), None);
    }
}
