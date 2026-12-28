//! Automatic intake from issues (E176, E190, R63): while the app runs, the open issues of each trusted folder whose
//! workflow file names an intake label and allowed authors, and whose loosening the user confirmed on this Mac, are
//! read every few minutes through the CI panel's client and token. Each new issue of an allowed author with the label
//! that a maintainer released (E600) becomes an order once: the issues taken are kept beside the folder's logs before their orders are handed over, so
//! after a restart none is taken twice. A rate limit holds the folder's reads until the service says. Nothing is
//! written to GitHub or GitLab (O2).
//!
//! The same reads, and a read of the one issue when its order's tab opens, tell the factory when the issue of an open
//! order reads differently from what the order froze; the order changes only once the user takes the change over.
//! Comments are never read.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_core::explain::Explained;
use ide_factory::intake::{IssueOrigin, issue_order, wanted};
use ide_factory::options::{NewOrder, check_new_order};
use ide_factory::release::IssueRelease;
use ide_factory::workflow::IssueIntake;
use ide_factory::{InputKind, Order, OrderId};
use serde::{Deserialize, Serialize};

use super::issue_reads::Intake;
use super::not_run::NotRun;
use super::releases::{self, Judged, Look, Releases};
use super::reply::Reply;
use super::state::Folders;
use super::{Back, Command, Leitstand, forge, store};
use crate::Host;

/// How often the issues are read; modest, since every read counts against the service's rate limit.
const EVERY: Duration = Duration::from_secs(5 * 60);

/// The first read after the app starts, once the folders' factories have read their rules.
const FIRST: Duration = Duration::from_secs(30);

/// The issues taken in as orders, by their page, kept per project on this Mac.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Taken {
    taken: BTreeSet<String>,
}

fn taken_file(project: &Path) -> PathBuf {
    project.join("intake.json")
}

/// The issues taken in before. A record that cannot be read is no empty one: every issue would become an order again.
pub(super) fn load_taken(project: &Path) -> std::io::Result<BTreeSet<String>> {
    match std::fs::read(taken_file(project)) {
        Ok(bytes) => Ok(serde_json::from_slice::<Taken>(&bytes)?.taken),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(error) => Err(error),
    }
}

fn save_taken(project: &Path, taken: BTreeSet<String>) -> std::io::Result<()> {
    let bytes = serde_json::to_vec_pretty(&Taken { taken }).map_err(std::io::Error::other)?;
    store::write_atomically(&taken_file(project), &bytes)
}

/// What one read of a folder's issues found, with the issues taken before.
struct Read {
    issues: ide_ci::Result<Vec<ide_ci::Issue>>,
    /// The releases of the issues that may become orders, by their page.
    released: BTreeMap<String, IssueRelease>,
    taken: std::io::Result<BTreeSet<String>>,
    judged: Judged,
    /// The error that ended asking about releases.
    stopped: Option<ide_ci::Error>,
}

/// A folder's issues with the intake's label, and which of those that `known` does not name are released.
fn read_issues(
    client: ide_ci::Result<ide_ci::Client>,
    intake: &IssueIntake,
    project: &Path,
    known: &BTreeSet<String>,
    judged: Judged,
) -> Read {
    let taken = load_taken(project);
    let mut read = Read {
        issues: Ok(Vec::new()),
        released: BTreeMap::new(),
        taken,
        judged,
        stopped: None,
    };
    let found = client.and_then(|client| Ok((client.labelled_issues(&intake.label)?, client)));
    let (issues, client) = match found {
        Ok(found) => found,
        Err(error) => {
            read.issues = Err(error);
            return read;
        }
    };
    let kept = kept_releases(project);
    let mut look = Look::new(
        &client,
        Some(intake),
        &kept,
        std::mem::take(&mut read.judged),
        ide_ci::now(),
    );
    if let Ok(taken) = &read.taken {
        let new = |url: &str| !taken.contains(url) && !known.contains(url);
        for issue in &issues {
            if wanted(intake, issue.author(), issue.labels())
                && new(issue.url())
                && let Ok(release) = look.release(issue)
            {
                read.released.insert(issue.url().to_string(), release);
            }
        }
    }
    (read.judged, read.stopped) = (look.judged, look.stopped);
    read.issues = Ok(issues);
    read
}

/// The releases the user gave in the project; ones that cannot be read release nothing.
pub(super) fn kept_releases(project: &Path) -> Releases {
    releases::load(project).unwrap_or_else(|error| {
        ide_core::diag::report("reading the releases of issues", error);
        Releases::default()
    })
}

impl Leitstand {
    /// Reads the issues of every folder whose intake applies and that is not held back.
    fn poll_intake(&self) {
        for (root, wanted, project) in self.folders.intake_folders() {
            self.poll_folder(root, wanted, project);
        }
    }

    /// Reads the issues of `root` now rather than with the next round, after the user released one.
    pub(super) fn poll_soon(&self, root: &Path) {
        let folder = self.folders.intake_folders().into_iter().find(|(r, _, _)| r == root);
        if let Some((root, wanted, project)) = folder {
            self.poll_folder(root, wanted, project);
        }
    }

    fn poll_folder(&self, root: PathBuf, wanted: IssueIntake, project: PathBuf) {
        let services = self.bridge.services();
        let judged = {
            let mut intake = self.intake.borrow_mut();
            let state = intake.folders.entry(root.clone()).or_default();
            if !services.is_trusted(&root) || !state.begin(ide_ci::now()) {
                return;
            }
            state.judged.clone()
        };
        let known = self.known_issues(&root);
        let back = self.back();
        let (folder, done_root, service) = (root.clone(), root.clone(), services.clone());
        let queued = forge::on_lane(
            &*services,
            move || read_issues(service.client(&folder), &wanted, &project, &known, judged),
            move |read| {
                back.with(|cx| cx.leitstand().intake_read(cx, &done_root, read));
            },
        );
        if !queued && let Some(state) = self.intake.borrow_mut().folders.get_mut(&root) {
            state.reading = false;
        }
    }

    /// The pages of the issues of `root` that have an order, or one on its way.
    pub(super) fn known_issues(&self, root: &Path) -> BTreeSet<String> {
        let mut known = self.folders.issues_of(root);
        if let Some(state) = self.intake.borrow().folders.get(root) {
            known.extend(state.claimed.iter().cloned());
        }
        known
    }

    /// Takes in the new issues `read` found for `root`; the issues it takes are kept before their orders start.
    fn intake_read(&self, cx: &dyn Host, root: &Path, mut read: Option<Read>) {
        let failure = {
            let mut intake = self.intake.borrow_mut();
            let state = intake.folders.entry(root.to_path_buf()).or_default();
            if let Some(read) = &mut read {
                state.judged.absorb(std::mem::take(&mut read.judged));
            }
            match read.as_ref().map(|r| (&r.issues, &r.taken, &r.stopped)) {
                Some((Ok(_), Err(error), _)) => state.unread(error.to_string()),
                Some((issues, _, stopped)) => state.ended(issues.as_ref().err().or(stopped.as_ref()), ide_ci::now()),
                None => state.unread("the read panicked".to_string()),
            }
        };
        if let Some(failure) = failure {
            ide_core::diag::report("reading issues for the Leitstand", failure);
        }
        let Some(Read {
            issues: Ok(issues),
            released,
            taken,
            ..
        }) = read
        else {
            return;
        };
        self.issue_updates(cx, root, &issues);
        let Ok(mut taken) = taken else { return };
        taken.extend(self.known_issues(root));
        let orders = self.folders.new_issue_orders(root, &issues, &released, &taken);
        if orders.is_empty() {
            return;
        }
        let asked = root.to_path_buf();
        self.claim_issues(root, pages(&orders), taken, move |cx, kept| {
            if kept.is_ok() {
                for order in orders {
                    cx.leitstand().command(cx, &asked, Command::New(order));
                }
            }
        });
    }

    /// Keeps `issues`, by their page, beside those `taken`, on disk before `then` may start their orders; it hears
    /// why they were not kept. From now on no other read takes them.
    pub(super) fn claim_issues(
        &self,
        root: &Path,
        issues: Vec<String>,
        mut taken: BTreeSet<String>,
        then: impl FnOnce(&dyn Host, Result<(), Explained>) + Send + 'static,
    ) {
        let Some(project) = self.folders.borrow().get(root).map(|f| f.project.clone()) else {
            return;
        };
        {
            let mut intake = self.intake.borrow_mut();
            let claimed = &mut intake.folders.entry(root.to_path_buf()).or_default().claimed;
            claimed.extend(issues.iter().cloned());
            taken.extend(claimed.iter().cloned());
        }
        let (root, back) = (root.to_path_buf(), self.back());
        let ended = move |kept: Result<(), Explained>| {
            back.with(|cx| {
                if let Err(why) = &kept {
                    ide_core::diag::report("keeping the issues taken in", why);
                    let mut intake = cx.leitstand().intake.borrow_mut();
                    if let Some(state) = intake.folders.get_mut(&root) {
                        state.claimed.retain(|url| !issues.contains(url));
                    }
                }
                then(cx, kept);
            });
        };
        let ended = Reply::new(
            Box::new(move |kept| ide_core::main_thread::main_soon(move || ended(kept))),
            Err(Explained::of(&NotRun::Lost)),
        );
        // Without a place on the lane the answer is dropped, which says so.
        let _ = ide_core::lane::DISK.try_run(move || {
            ended.give(save_taken(&project, taken).map_err(|error| Explained::of(&error)));
        });
    }
}

impl Intake {
    /// Starts the reads of issues, once, for as long as the app runs.
    pub(super) fn start_intake(&mut self, back: &Back) {
        if std::mem::replace(&mut self.ticking, true) {
            return;
        }
        let back = back.clone();
        ide_core::main_thread::main_after(FIRST, move || intake_tick(&back));
    }
}

impl Folders {
    /// The folders with a confirmed intake and a valid workflow file: root, intake and the folder of what is kept.
    pub(super) fn intake_folders(&self) -> Vec<(PathBuf, IssueIntake, PathBuf)> {
        self.borrow()
            .iter()
            .filter(|(_, f)| f.factory.regime().errors().is_empty())
            .filter_map(|(root, f)| {
                let intake = f.factory.rules().intake()?;
                Some((root.clone(), intake.clone(), f.project.clone()))
            })
            .collect()
    }

    /// The pages of the issues the orders of `root` came from.
    fn issues_of(&self, root: &Path) -> BTreeSet<String> {
        let folders = self.borrow();
        let orders = folders.get(root).into_iter().flat_map(|f| f.factory.orders());
        orders
            .filter_map(|o| o.options().issue.as_ref().map(|i| i.url.clone()))
            .collect()
    }

    /// The orders `issues` make for `root`: those with the label by an allowed author that are `released`, not taken
    /// before, and that the sheet would let start.
    pub(super) fn new_issue_orders(
        &self,
        root: &Path,
        issues: &[ide_ci::Issue],
        released: &BTreeMap<String, IssueRelease>,
        taken: &BTreeSet<String>,
    ) -> Vec<NewOrder> {
        let folders = self.borrow();
        let Some(folder) = folders.get(root) else {
            return Vec::new();
        };
        let factory = &folder.factory;
        let Some(intake) = factory.rules().intake() else {
            return Vec::new();
        };
        issues
            .iter()
            .filter(|issue| wanted(intake, issue.author(), issue.labels()))
            .filter(|issue| !taken.contains(issue.url()))
            .filter_map(|issue| Some(released_order(issue, released.get(issue.url())?.clone())))
            .filter(|order| {
                check_new_order(order, factory.rules(), factory.regime().stage(), false, &folder.agents).ok()
            })
            .collect()
    }
}

impl Leitstand {
    /// Hands the factory of `root` the text of each issue in `issues` that an open order came from and that reads
    /// differently from what the order froze or last noted.
    fn issue_updates(&self, cx: &dyn Host, root: &Path, issues: &[ide_ci::Issue]) {
        let reads: Vec<InputKind> = {
            let folders = self.folders.borrow();
            let Some(folder) = folders.get(root) else { return };
            folder
                .factory
                .orders()
                .filter(|o| !o.finished())
                .filter_map(|o| {
                    let origin = o.options().issue.as_ref()?;
                    let issue = issues.iter().find(|i| i.url() == origin.url)?;
                    news(o, issue.body()).then(|| InputKind::IssueRead {
                        order: o.id().clone(),
                        body: issue.body().to_string(),
                    })
                })
                .collect()
        };
        for read in reads {
            self.input(cx, root, read);
        }
    }

    /// Reads the issue of `order` of `root` again when the order came from one and is open, the folder is trusted
    /// and no rate limit holds its reads back; what the issue says now reaches the factory.
    pub fn check_issue(&self, root: &Path, order: &OrderId) {
        let origin = self
            .with_order(root, order, |o| {
                let origin = o.options().issue.as_ref().filter(|_| !o.finished())?;
                Some((origin.number, origin.url.clone()))
            })
            .flatten();
        let Some((number, url)) = origin else { return };
        let services = self.bridge.services();
        if !services.is_trusted(root) {
            return;
        }
        {
            let mut intake = self.intake.borrow_mut();
            let state = intake.folders.entry(root.to_path_buf()).or_default();
            if !state.begin_check(order, ide_ci::now()) {
                return;
            }
        }
        let back = self.back();
        let (folder, done_root, id) = (root.to_path_buf(), root.to_path_buf(), order.clone());
        let service = services.clone();
        let queued = forge::on_lane(
            &*services,
            move || service.client(&folder).and_then(|client| client.issue(number)),
            move |read| {
                back.with(|cx| cx.leitstand().issue_checked(cx, &done_root, &id, &url, read));
            },
        );
        if !queued && let Some(state) = self.intake.borrow_mut().folders.get_mut(root) {
            state.checking.remove(order);
        }
    }

    /// The issue of `order` as read again; a rate limit holds the folder's reads back, a failure leaves the order as it
    /// is.
    fn issue_checked(
        &self,
        cx: &dyn Host,
        root: &Path,
        order: &OrderId,
        url: &str,
        read: Option<ide_ci::Result<ide_ci::Issue>>,
    ) {
        let mut limited = false;
        if let Some(state) = self.intake.borrow_mut().folders.get_mut(root) {
            state.checking.remove(order);
            limited = state.hold_back(read.as_ref().and_then(|read| read.as_ref().err()), ide_ci::now());
        }
        let what = "reading an order's issue again";
        let issue = match read {
            Some(Ok(issue)) => issue,
            Some(Err(error)) if !limited => return ide_core::diag::report(what, error),
            Some(Err(_)) => return,
            None => return ide_core::diag::report(what, "the call broke off"),
        };
        if issue.url() == url {
            let body = issue.body().to_string();
            self.input(
                cx,
                root,
                InputKind::IssueRead {
                    order: order.clone(),
                    body,
                },
            );
        }
    }
}

/// The pages of the issues `orders` come from.
pub(super) fn pages(orders: &[NewOrder]) -> Vec<String> {
    let urls = orders.iter().filter_map(|o| o.issue.as_ref());
    urls.map(|issue| issue.url.clone()).collect()
}

/// The order `issue` makes under `release`.
pub(super) fn released_order(issue: &ide_ci::Issue, release: IssueRelease) -> NewOrder {
    let origin = IssueOrigin::freeze(issue.url(), issue.number(), issue.author(), issue.body());
    issue_order(origin.released(release), issue.title())
}

/// Whether `body` is news to `order`: it differs from what the order froze and from the change it noted, or it is
/// the frozen text again while a change is noted.
fn news(order: &Order, body: &str) -> bool {
    let frozen = order
        .options()
        .issue
        .as_ref()
        .is_some_and(|origin| origin.unchanged(body));
    if frozen {
        order.issue_update().is_some()
    } else {
        order.issue_update() != Some(body)
    }
}

/// One round of reads, then the next after [`EVERY`], while the app runs.
fn intake_tick(back: &Back) {
    let running = back.with(|cx| {
        let leitstand = cx.leitstand();
        if leitstand.shared.borrow().quitting {
            return false;
        }
        leitstand.poll_intake();
        true
    });
    if running == Some(true) {
        let back = back.clone();
        ide_core::main_thread::main_after(EVERY, move || intake_tick(&back));
    }
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_record_of_taken_issues_is_not_an_empty_one() {
        let project = ide_core::testing::scratch("leitstand-taken");
        assert!(load_taken(&project).unwrap().is_empty(), "nothing was taken yet");
        save_taken(&project, BTreeSet::from(["28".to_string()])).unwrap();
        assert_eq!(load_taken(&project).unwrap().len(), 1);
        std::fs::write(taken_file(&project), "{").unwrap();
        assert!(load_taken(&project).is_err());
    }
}
