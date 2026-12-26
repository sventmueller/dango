//! Publishing an order on the user's click (E177): the outgoing text scanned with the order's frozen gitleaks rules,
//! the push, the merge request and the issue's comment, and the checks a restart makes of them on the service.
//!
//! The push is the one git call of the Leitstand that does not run unattended (E192): the user clicked it, so it runs
//! as their own push from the Git panel would, through the app's git with the login shell's environment, their
//! credential helpers, SSH agent and hooks, from the main repository whose hooks no builder can reach. It pushes the
//! accepted commit itself, so a branch moved since G2 changes nothing. The service calls go through `ide_ci` with the
//! CI panel's remote and token for the folder (E77, E12). Everything reaching out waits until the folder is trusted.

use std::path::Path;
use std::time::{Duration, Instant};

use ide_factory::checks::Cause;
use ide_factory::effect::PublishEffect;
use ide_factory::event::{OpResult, TargetState};
use ide_factory::fault::Fault;
use ide_factory::gates::SecretScan;
use ide_factory::ids::{BranchName, CommitHash, FrozenDir, Marker};
use ide_factory::publish::ChangeRef;
use ide_factory::{InputKind, OperationId, OrderId, RunId};

use super::delivery::{Delivery, RepositoryNews};
use super::forge::{Forge, on_lane};
use super::not_run::NotRun;
use super::owed::Owed;
use super::state::{Bridge, Leitstand};
use super::{freeze, threads};
use crate::Services;
use crate::model::detail::ForgeAccess;
use crate::model::faults::{self, Stopped};

/// How long what the app found of a folder's service holds before the order tab reads it again.
const FORGE_EVERY: Duration = Duration::from_secs(60);

impl Leitstand {
    /// Carries out one of publishing's effects; its result comes back as an input of the order.
    pub(super) fn publish_effect(&self, root: &Path, effect: PublishEffect) {
        match effect {
            PublishEffect::ScanOutgoing {
                order,
                run_id,
                text,
                frozen,
            } => self.scan_outgoing(root, order, run_id, text, frozen),
            PublishEffect::Push {
                order,
                op,
                branch,
                commit,
            } => self.bridge.push(root, order, op, branch, commit),
            PublishEffect::OpenChange {
                order,
                op,
                branch,
                base,
                title,
                body,
                marker,
            } => self.bridge.on_service(root, order, op, move |client| {
                open_change(client, &branch, &base, &title, &body, &marker)
            }),
            PublishEffect::CommentIssue {
                order,
                op,
                issue,
                body,
                marker,
            } => self
                .bridge
                .on_service(root, order, op, move |client| comment(client, issue, &body, &marker)),
        }
    }

    /// Scans everything that is to go out with the gitleaks rules frozen for the order.
    fn scan_outgoing(&self, root: &Path, order: OrderId, run_id: RunId, text: String, frozen: FrozenDir) {
        let id = order.clone();
        self.bridge.on_git(
            root,
            move |why| InputKind::Scanned(id, run_id, Err(NotRun::OutgoingScan(why.into()).into())),
            move |main, _| {
                let scan = main.and_then(|main| {
                    main.git
                        .scan_text_frozen(&text, &freeze::frozen_rules(frozen.as_path())?)
                });
                InputKind::Scanned(order.clone(), run_id, scanned(scan))
            },
        );
    }

    /// What the app knows of `root`'s service for the order tab, with the branch its remote's HEAD points at; read
    /// again on the CI lane once it is older than [`FORGE_EVERY`].
    pub(super) fn forge_access(&self, root: &Path) -> (ForgeAccess, Option<BranchName>) {
        let (access, stale) = {
            let folders = self.folders.borrow();
            let Some(forge) = folders.get(root).map(|f| &f.forge) else {
                return (ForgeAccess::Unknown, None);
            };
            let stale = !forge.reading && forge.read.is_none_or(|at| at.elapsed() > FORGE_EVERY);
            ((forge.access.clone(), forge.default_branch.clone()), stale)
        };
        if stale && self.bridge.services().is_trusted(root) {
            self.read_forge(root);
        }
        access
    }

    fn read_forge(&self, root: &Path) {
        if let Some(folder) = self.folders.borrow_mut().get_mut(root) {
            folder.forge.reading = true;
        }
        let (folder, done_root, back, services) = (
            root.to_path_buf(),
            root.to_path_buf(),
            self.back(),
            self.bridge.services(),
        );
        let queued = on_lane(
            &*services.clone(),
            move || (services.access(&folder), services.default_branch(&folder)),
            move |read| {
                let (access, default) = read.unwrap_or_else(|| {
                    ide_core::diag::report("asking the service of a folder", "the call broke off");
                    (ForgeAccess::Unknown, None)
                });
                back.deliver(Delivery::Repository(done_root, RepositoryNews::Forge(access, default)));
            },
        );
        if !queued && let Some(folder) = self.folders.borrow_mut().get_mut(root) {
            folder.forge.reading = false;
        }
    }

    /// What the CI lane found of `root`'s service; the views hear of it when it changed.
    pub(super) fn forge_read(&self, root: &Path, access: ForgeAccess, default_branch: Option<BranchName>) {
        let changed = {
            let mut folders = self.folders.borrow_mut();
            let Some(folder) = folders.get_mut(root) else { return };
            let changed = folder.forge.access != access || folder.forge.default_branch != default_branch;
            folder.forge = Forge {
                access,
                default_branch,
                read: Some(Instant::now()),
                reading: false,
            };
            changed
        };
        if changed {
            self.changed(root);
        }
    }
}

impl Bridge {
    /// Pushes `commit` as `branch` to the remote of the folder's service, on a thread of its own, since a push takes
    /// as long as the network does.
    pub(super) fn push(&self, root: &Path, order: OrderId, op: OperationId, branch: BranchName, commit: CommitHash) {
        let (folder, services) = (root.to_path_buf(), self.services());
        let owed = {
            let (folder, lost) = (folder.clone(), super::owed::lost(&order, &op));
            Owed::new(self.back(), move |why| Delivery::Input(folder, Box::new(lost(why))))
        };
        let started = threads::spawn("order-push", move || {
            let result = pushed(&*services, &folder, &branch, &commit);
            owed.answer(Delivery::Input(folder, Box::new(InputKind::Done { order, op, result })));
        });
        if let Err(why) = started {
            ide_core::diag::report("pushing an order's branch", why);
        }
    }

    /// Runs `call` with the client of the folder's service on the CI lane and hands its result to the order.
    pub(super) fn on_service(
        &self,
        root: &Path,
        order: OrderId,
        op: OperationId,
        call: impl FnOnce(&ide_ci::Client) -> OpResult + Send + 'static,
    ) {
        let (folder, back, services) = (root.to_path_buf(), self.back(), self.services());
        let trusted = services.is_trusted(root);
        let deliver = {
            let (folder, order, op, back) = (folder.clone(), order.clone(), op.clone(), back.clone());
            move |result: OpResult| {
                let done = InputKind::Done { order, op, result };
                back.deliver(Delivery::Input(folder, Box::new(done)));
            }
        };
        let queued = on_lane(
            &*services.clone(),
            move || {
                if !trusted {
                    return untrusted();
                }
                match services.client(&folder) {
                    Ok(client) => call(&client),
                    Err(error) => failed(&error),
                }
            },
            move |result| deliver(result.unwrap_or_else(step_not_run)),
        );
        if !queued {
            let done = InputKind::Done {
                order,
                op,
                result: step_not_run(),
            };
            back.deliver(Delivery::Input(root.to_path_buf(), Box::new(done)));
        }
    }

    /// After a restart: whether a step of publishing happened, as the service tells.
    pub(super) fn verify_on_service(&self, root: &Path, order: OrderId, op: OperationId, target: TargetState) {
        let (folder, done_root, back, services) =
            (root.to_path_buf(), root.to_path_buf(), self.back(), self.services());
        let trusted = services.is_trusted(root);
        let fallback = (order.clone(), op.clone(), back.clone());
        let queued = on_lane(
            &*services.clone(),
            move || {
                if !trusted {
                    return Err(Stopped::Untrusted.fault());
                }
                let client = services.client(&folder).map_err(|error| faults::of_ci(&error))?;
                reached(&client, &target)
            },
            move |checked| {
                let input = match checked.unwrap_or_else(|| Err(Stopped::Lost.fault())) {
                    Ok(reached) => InputKind::Verified { order, op, reached },
                    Err(fault) => InputKind::Done {
                        order,
                        op,
                        result: OpResult::Failed { fault },
                    },
                };
                back.deliver(Delivery::Input(done_root, Box::new(input)));
            },
        );
        if !queued {
            let (order, op, back) = fallback;
            let result = step_not_run();
            back.deliver(Delivery::Input(
                root.to_path_buf(),
                Box::new(InputKind::Done { order, op, result }),
            ));
        }
    }
}

/// The scan of the outgoing text as the factory takes it.
fn scanned(scan: ide_git::Result<ide_git::SecretScan>) -> Result<SecretScan, Cause> {
    let scan = scan.map_err(|error| NotRun::OutgoingScan(NotRun::Git(error).into()))?;
    Ok(match scan {
        ide_git::SecretScan::Clean => SecretScan::Clean,
        ide_git::SecretScan::Found(findings) => SecretScan::Found {
            count: u32::try_from(findings.len()).unwrap_or(u32::MAX),
            places: findings.iter().map(|f| f.line.to_string()).collect(),
        },
        ide_git::SecretScan::NotInstalled => SecretScan::NotInstalled,
    })
}

/// The push of `commit` as `branch` to the remote of the folder's service, as the user's own push.
fn pushed(services: &dyn Services, root: &Path, branch: &BranchName, commit: &CommitHash) -> OpResult {
    if !services.is_trusted(root) {
        return untrusted();
    }
    let remote = match services.remote_client(root) {
        Ok((remote, _)) => remote,
        Err(error) => return failed(&error),
    };
    let Some(git) = services.git() else {
        return super::git::stopped(Stopped::NoLogin);
    };
    let push = |_again: bool| push_once(&git, root, &remote, branch, commit);
    super::retry::patiently(push, fault_of)
}

fn fault_of(result: &OpResult) -> Option<Fault> {
    match result {
        OpResult::Failed { fault } => Some(fault.clone()),
        _ => None,
    }
}

fn push_once(git: &ide_git::Git, root: &Path, remote: &str, branch: &BranchName, commit: &CommitHash) -> OpResult {
    let repo = match git.discover(root, ide_git::Policy::Trusted) {
        Ok(repo) => repo,
        Err(error) => return super::git::failed(&error),
    };
    let options = ide_git::PushOptions {
        remote: Some(remote.to_string()),
        refspec: Some(format!("{commit}:refs/heads/{branch}")),
        set_upstream: false,
    };
    match repo.push(&options, &mut |_| {}, &ide_git::Cancel::new()) {
        Ok(_) => OpResult::Pushed,
        Err(error) => super::git::failed(&error),
    }
}

/// The merge request of `branch` with `marker`, opened unless the service has it already.
fn open_change(
    client: &ide_ci::Client,
    branch: &BranchName,
    base: &BranchName,
    title: &str,
    body: &str,
    marker: &Marker,
) -> OpResult {
    let change = |item: ide_ci::Item, reused| OpResult::ChangeOpened {
        change: ChangeRef::new(item.number, &item.url, reused),
    };
    match client.find_change(branch.as_str(), marker.as_str()) {
        Ok(Some(item)) => change(item, true),
        Ok(None) => match client.open_change(branch.as_str(), base.as_str(), title, body) {
            Ok(item) => change(item, false),
            Err(error) => failed(&error),
        },
        Err(error) => failed(&error),
    }
}

/// The comment with `marker` on the issue, made unless the issue has it already.
fn comment(client: &ide_ci::Client, issue: u64, body: &str, marker: &Marker) -> OpResult {
    match client.find_comment(issue, marker.as_str()) {
        Ok(Some(url)) => OpResult::Commented { url },
        Ok(None) => match client.comment_issue(issue, body) {
            Ok(url) => OpResult::Commented { url },
            Err(error) => failed(&error),
        },
        Err(error) => failed(&error),
    }
}

/// What a step achieved if its target state holds on the service, or why nobody can tell.
fn reached(client: &ide_ci::Client, target: &TargetState) -> Result<Option<OpResult>, Fault> {
    let found = match target {
        TargetState::RemoteBranchAt { branch, commit } => client
            .branch_head(branch.as_str())
            .map(|head| head.filter(|head| head == commit.as_str()).map(|_| OpResult::Pushed)),
        TargetState::ChangeFor { branch, marker } => client.find_change(branch.as_str(), marker.as_str()).map(|item| {
            item.map(|item| OpResult::ChangeOpened {
                change: ChangeRef::new(item.number, &item.url, true),
            })
        }),
        TargetState::IssueComment { issue, marker } => client
            .find_comment(*issue, marker.as_str())
            .map(|url| url.map(|url| OpResult::Commented { url })),
        // Only the repository knows these; "not reached" would run the step a second time.
        TargetState::WorktreeReady { .. }
        | TargetState::HunksReversed { .. }
        | TargetState::CommitWithTrailer { .. }
        | TargetState::BranchContains { .. }
        | TargetState::CheckpointsGone { .. }
        | TargetState::WorktreeGone { .. } => return Err(Stopped::Lost.fault()),
    };
    found.map_err(|error| faults::of_ci(&error))
}

/// A service's refusal, such as a token without the scope `api`.
fn failed(error: &ide_ci::Error) -> OpResult {
    OpResult::Failed {
        fault: faults::of_ci(error),
    }
}

/// A step that could not run, as the lane took no more work or the call panicked.
fn step_not_run() -> OpResult {
    super::git::stopped(Stopped::Lost)
}

fn untrusted() -> OpResult {
    super::git::stopped(Stopped::Untrusted)
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

#[cfg(test)]
#[path = "publish_tests.rs"]
mod tests;
