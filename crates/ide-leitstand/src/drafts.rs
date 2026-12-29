//! The drafts of orders (E219): each in a folder of its own under the project's `drafts`, with `draft.json` and the
//! copies of the files it brings from outside the project, so a restart finds it again (E64); and the start, which
//! freezes the files with their hash, checks text files for secrets with the rules of the user's working copy (E163),
//! copies the outside files to the order's folder, which its agents read, and hands the order to its factory.

use std::io;
use std::path::{Component, Path, PathBuf};

use crate::model::draft::KeptFile;
use crate::model::draft::{Draft, DraftFile};
use crate::model::words;
use ide_ci::Account;
use ide_core::explain::{Explain, Explained};
use ide_factory::options::{Attachment, OptionProblem};
use ide_factory::order_files::{self, Source};
use ide_factory::{OrderId, RestoreProblem};
use sha2::{Digest, Sha256};

use super::delivery::{Delivery, Frozen};
use super::owed::Owed;
use super::{Leitstand, store};
use crate::Host;

const DRAFT_FILE: &str = "draft.json";

/// The folder of draft `id`; an id that is no single name, such as an empty one, would lead to that of every draft or
/// out of it.
fn folder(project: &Path, id: &str) -> io::Result<PathBuf> {
    let mut parts = Path::new(id).components();
    match (parts.next(), parts.next()) {
        (Some(Component::Normal(name)), None) if name == id => Ok(store::drafts(project).join(name)),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("no draft's id: {id:?}"),
        )),
    }
}

/// Every draft of the project, oldest first, and the problem where one cannot be read, which is left where it is.
pub(super) fn read(project: &Path) -> (Vec<Draft>, Option<RestoreProblem>) {
    let files = order_files::read_each(&store::drafts(project), DRAFT_FILE).unwrap_or_else(|error| vec![Err(error)]);
    let mut drafts = Vec::new();
    let mut problem = None;
    for file in files {
        match file.and_then(|bytes| Ok(serde_json::from_slice::<Draft>(&bytes)?)) {
            Ok(draft) => drafts.push(draft),
            Err(error) => {
                ide_core::diag::report("reading a draft", error);
                problem.get_or_insert_with(store::unread_drafts);
            }
        }
    }
    drafts.sort_by(|a, b| (a.created(), a.id()).cmp(&(b.created(), b.id())));
    (drafts, problem)
}

fn write(project: &Path, draft: &Draft) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(draft).map_err(io::Error::other)?;
    order_files::write_in(&folder(project, draft.id())?, DRAFT_FILE, &bytes)
}

/// Copies `source` into the folder of draft `id`; the copy's path.
pub(super) fn keep(project: &Path, id: &str, source: &KeptFile) -> io::Result<PathBuf> {
    let dir = folder(project, id)?;
    match source {
        KeptFile::File(path) => {
            let name = path
                .file_name()
                .map_or_else(|| "file".into(), |n| n.to_string_lossy().into_owned());
            order_files::put(&dir, &name, Source::Copy(path))
        }
        KeptFile::Picture { name, data } => order_files::put(&dir, name, Source::Bytes(data)),
    }
}

/// Removes the draft `id` with its copies; what is missing already is no error.
fn remove(project: &Path, id: &str) {
    if let Err(error) = folder(project, id).and_then(|dir| order_files::remove_dir(&dir)) {
        ide_core::diag::report("discarding a draft", error);
    }
}

/// How a text is checked for secrets; `None` where nothing could check it, which keeps a text from going along.
pub(super) type Scan<'a> = &'a dyn Fn(&str) -> Option<bool>;

/// The files of `draft` frozen for `order` of the project at `root`: each with its hash, the outside ones copied to
/// the order's folder in `project`; or what keeps the order from starting, such as a text file that holds a secret.
pub(super) fn freeze(
    root: &Path,
    project: &Path,
    order: &OrderId,
    draft: &Draft,
    scan: Scan<'_>,
) -> Result<Vec<Attachment>, Vec<OptionProblem>> {
    let mut problems = Vec::new();
    let mut frozen = Vec::new();
    for file in draft.files() {
        let disk = file.on_disk(root);
        let read = order_files::read(&disk);
        let Some(bytes) = ide_core::diag::unless_missing("reading a draft's file", &disk, read) else {
            problems.push(OptionProblem::MissingAttachment { path: file.name() });
            continue;
        };
        if let Ok(text) = std::str::from_utf8(&bytes) {
            match scan(text) {
                Some(false) => {}
                Some(true) => {
                    problems.push(OptionProblem::SecretInAttachment { path: file.name() });
                    continue;
                }
                None => {
                    problems.push(OptionProblem::UncheckedAttachment { path: file.name() });
                    continue;
                }
            }
        }
        let sha256: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
        frozen.push(match file {
            DraftFile::Project { path } => Attachment {
                path: path.clone(),
                in_project: true,
                sha256,
            },
            DraftFile::Copy { .. } => {
                match order_files::put(&store::attachments(project, order), &file.name(), Source::Bytes(&bytes)) {
                    Ok(target) => Attachment {
                        path: target.to_string_lossy().into_owned(),
                        in_project: false,
                        sha256,
                    },
                    Err(error) => {
                        ide_core::diag::report("copying an order's attachment", error);
                        problems.push(OptionProblem::MissingAttachment { path: file.name() });
                        continue;
                    }
                }
            }
        });
    }
    if problems.is_empty() {
        Ok(frozen)
    } else {
        if let Err(error) = order_files::remove_dir(&store::attachments(project, order)) {
            ide_core::diag::report("removing the copies of a draft that did not start", error);
        }
        Err(problems)
    }
}

/// The drafts of `root`, oldest first; `None` while its folder is not loaded, when nobody knows them.
pub fn drafts(leitstand: &Leitstand, root: &Path) -> Option<Vec<Draft>> {
    leitstand.folders.borrow().get(root).map(|f| f.drafts.clone())
}

/// Keeps `draft` as it reads now, on disk too.
pub fn save_draft(leitstand: &Leitstand, root: &Path, draft: Draft) {
    let draft = with_origin(leitstand, root, draft);
    let (project, listed) = {
        let mut folders = leitstand.folders.borrow_mut();
        let Some(folder) = folders.get_mut(root) else {
            return ide_core::diag::report("keeping a draft", "its folder has no factory");
        };
        let listed = match folder.drafts.iter_mut().find(|d| d.id() == draft.id()) {
            Some(kept) => std::mem::replace(kept, draft.clone()).label() != draft.label(),
            None => {
                folder.drafts.push(draft.clone());
                true
            }
        };
        (folder.project.clone(), listed)
    };
    let queued = ide_core::lane::DISK.try_run(move || {
        if let Err(error) = write(&project, &draft) {
            ide_core::diag::report("keeping a draft", error);
        }
    });
    if queued.is_err() {
        ide_core::diag::report("keeping a draft", "the disk lane took no more work");
    }
    if listed {
        leitstand.changed(root);
    }
}

/// `draft` with the origin the folder keeps of it, whatever a client says of it.
fn with_origin(leitstand: &Leitstand, root: &Path, draft: Draft) -> Draft {
    let folders = leitstand.folders.borrow();
    let kept = folders
        .get(root)
        .and_then(|folder| folder.drafts.iter().find(|d| d.id() == draft.id()));
    draft.with_origin_of(kept)
}

pub fn draft_id(leitstand: &Leitstand, root: &Path) -> String {
    let known = drafts(leitstand, root).unwrap_or_default();
    let taken: Vec<String> = known.iter().map(|d| d.id().to_string()).collect();
    let mut n = leitstand.clock.now().wall;
    while taken.contains(&format!("d-{n}")) {
        n += 1;
    }
    format!("d-{n}")
}

/// Copies `source` into the folder of draft `id` of `root`; the copy's path. A dropped file is copied at once, so
/// the draft holds what the user saw when they dropped it.
pub fn keep_file(leitstand: &Leitstand, root: &Path, id: &str, source: &KeptFile) -> Option<PathBuf> {
    // The tab of the draft says that the file did not come along.
    let project = leitstand.folders.borrow().get(root)?.project.clone();
    keep(&project, id, source)
        .map_err(|error| ide_core::diag::report("copying a file into a draft", error))
        .ok()
}

/// Throws the draft `id` of `root` away with its copies.
pub fn discard_draft(leitstand: &Leitstand, root: &Path, id: &str) {
    let project = {
        let mut folders = leitstand.folders.borrow_mut();
        let Some(folder) = folders.get_mut(root) else { return };
        folder.drafts.retain(|d| d.id() != id);
        folder.project.clone()
    };
    let id = id.to_string();
    let queued = ide_core::lane::DISK.try_run(move || remove(&project, &id));
    if queued.is_err() {
        ide_core::diag::report("discarding a draft", "the disk lane took no more work");
    }
    leitstand.changed(root);
}

/// Starts `draft` of `root` as an order: for one from an issue asks the service first what the user's account may do,
/// as starting it releases the issue, freezes its files on the disk lane, then hands the order to the factory and
/// drops the draft; the draft's tab hears the outcome through the host's `draft_started`.
pub fn start_draft(leitstand: &Leitstand, root: &Path, draft: Draft) {
    let draft = with_origin(leitstand, root, draft);
    let order = leitstand.order_id(root);
    let owed = {
        let kept = (root.to_path_buf(), draft.clone(), order.clone());
        Owed::new(leitstand.back(), move |why| {
            let (root, draft, order) = kept;
            Delivery::DraftFrozen(Box::new((root, draft, order, Err(vec![why.explain()]))))
        })
    };
    // Without its factory the draft's tab hears that the start did not run, as `owed` goes unanswered.
    let Some(project) = leitstand.folders.borrow().get(root).map(|f| f.project.clone()) else {
        return;
    };
    let root = root.to_path_buf();
    if draft.issue().is_none() {
        return freeze_files(leitstand, root, project, draft, order, owed);
    }
    let needed = draft.releases(&draft_context(leitstand, &root));
    let services = leitstand.bridge.services();
    let (back, at) = (leitstand.back(), leitstand.clock.now().wall);
    let (service, folder) = (services.clone(), root.clone());
    // An answer that is lost drops `owed`, which tells the draft's tab.
    super::forge::on_lane(
        &*services,
        move || super::releases::account(service.client(&folder)),
        move |account| {
            let Some(account) = account else { return };
            match released(draft.clone(), needed, &account, at) {
                Ok(draft) => {
                    back.with(|cx| freeze_files(cx.leitstand(), root, project, draft, order, owed));
                }
                Err(why) => owed.answer(Delivery::DraftFrozen(Box::new((root, draft, order, Err(vec![why.0]))))),
            }
        },
    );
}

/// Only a confirmed maintainer releases the issue. Other accounts can use the full workflow with G1.
fn released(draft: Draft, needed: bool, account: &Account, at: u64) -> Result<Draft, Explained> {
    match super::releases::maintainer(account) {
        Ok(()) => Ok(draft.released(account.name.as_deref(), at)),
        Err(why) if needed => Err(Explained(words::release_refusal(&why))),
        Err(_) => Ok(draft),
    }
}

fn freeze_files(leitstand: &Leitstand, root: PathBuf, project: PathBuf, draft: Draft, order: OrderId, owed: Owed) {
    leitstand.bridge.with_environment(move |login| {
        let queued = ide_core::lane::DISK.try_run(move || {
            let git = ide_git::Git::new(ide_process::Supervisor::global(), login.to_vec());
            let scan = |text: &str| {
                let found = super::freeze::frozen_rules(&root)
                    .map_err(ide_git::Error::from)
                    .and_then(|rules| git.scan_text_frozen(text, &rules));
                match found {
                    Ok(ide_git::SecretScan::Found(_)) => Some(true),
                    Ok(ide_git::SecretScan::Clean) => Some(false),
                    Ok(ide_git::SecretScan::NotInstalled) => None,
                    Err(error) => {
                        ide_core::diag::report("checking a draft's file for secrets", error);
                        None
                    }
                }
            };
            let frozen = freeze(&root, &project, &order, &draft, &scan)
                .map_err(|problems| crate::model::draft::start_problems(&problems));
            owed.answer(Delivery::DraftFrozen(Box::new((root, draft, order, frozen))));
        });
        if queued.is_err() {
            ide_core::diag::report("starting a draft", "the disk lane took no more work");
        }
    });
}

/// The files of a draft are frozen, or what kept them back: the order starts and the draft goes, or the draft
/// stays and its tab says why.
pub(super) fn draft_frozen(leitstand: &Leitstand, cx: &dyn Host, frozen: (PathBuf, Draft, OrderId, Frozen)) {
    let (root, draft, order, frozen) = frozen;
    let outcome = match frozen {
        Ok(attachments) => {
            let context = draft_context(leitstand, &root);
            let new = draft.order(&context, attachments);
            leitstand.new_order_as(&root, order.clone(), new);
            discard_draft(leitstand, &root, draft.id());
            Ok(order)
        }
        Err(problems) => Err(problems),
    };
    cx.draft_started(&root, draft.id(), outcome);
}

/// What a draft of `root` checks against: the stage, the folder's rules, what the app last found of each path and
/// whether the folder still needs its setup. Whether the working copy has uncommitted changes is read when the order
/// comes in.
pub fn draft_context(leitstand: &Leitstand, root: &Path) -> crate::model::draft::DraftContext {
    let folders = leitstand.folders.borrow();
    let (stage, rules, agents) = folders.get(root).map_or_else(Default::default, |f| {
        (
            super::rules::stage(&f.factory),
            f.factory.rules().clone(),
            f.agents.clone(),
        )
    });
    let setup = folders.contains_key(root) && !rules.gates_confirmed();
    crate::model::draft::DraftContext::new(stage, rules, false, agents).with_setup(setup)
}

#[cfg(test)]
#[path = "drafts_tests.rs"]
mod tests;
