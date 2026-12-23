//! Automatic intake from issues (E176, E190, R63): while the app runs, the open issues of each trusted folder whose
//! workflow file names an intake label and allowed authors, and whose loosening the user confirmed on this Mac, are
//! read every few minutes through the CI panel's client and token. Each new issue of an allowed author with the label
//! becomes an order once: the issues taken are kept beside the folder's logs before their orders are handed over, so
//! after a restart none is taken twice. A rate limit holds the folder's reads until the service says. Nothing is
//! written to GitHub or GitLab (O2).
//!
//! The same reads, and a read of the one issue when its order's tab opens, tell the factory when the issue of an open
//! order reads differently from what the order froze; the order changes only once the user takes the change over.
//! Comments are never read.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_factory::intake::{IssueOrigin, issue_order, wanted};
use ide_factory::options::{NewOrder, check_new_order};
use ide_factory::{InputKind, Order, OrderId};
use serde::{Deserialize, Serialize};

use super::{Back, Command, Folders, Leitstand, store};
use crate::Host;

/// How often the issues are read; modest, since every read counts against the service's rate limit.
const EVERY: Duration = Duration::from_secs(5 * 60);

/// The first read after the app starts, once the folders' factories have read their rules.
const FIRST: Duration = Duration::from_secs(30);

/// Where intake stands for each folder, while the app runs.
#[derive(Default)]
pub(super) struct Intake {
    ticking: bool,
    folders: BTreeMap<PathBuf, FolderIntake>,
}

#[derive(Default)]
struct FolderIntake {
    reading: bool,
    /// No read before this time, in seconds since 1970, after a rate limit.
    not_before: i64,
    /// The last failure reported, so one that lasts is reported once.
    failure: Option<String>,
    /// The orders whose issue is being read again.
    checking: BTreeSet<OrderId>,
}

/// How long the reads are held back by a rate limit that does not say until when, in seconds.
const HELD: i64 = 15 * 60;

impl FolderIntake {
    /// Whether the folder's issues may be read at `now`; if so, their read counts as on its way.
    fn begin(&mut self, now: i64) -> bool {
        let may = !self.reading && now >= self.not_before;
        self.reading |= may;
        may
    }

    /// Whether the issue of `order` may be read again at `now`; if so, its read counts as on its way.
    fn begin_check(&mut self, order: &OrderId, now: i64) -> bool {
        now >= self.not_before && self.checking.insert(order.clone())
    }

    /// The read of the folder's issues ended with `error`; what to report of it, once for a failure that lasts. A rate
    /// limit is none, it only holds the reads back.
    fn ended(&mut self, error: Option<&ide_ci::Error>, now: i64) -> Option<String> {
        self.reading = false;
        let limited = self.hold_back(error, now);
        self.failed(error.filter(|_| !limited).map(ToString::to_string))
    }

    /// The read ended without its issues for `why`; it, if it is news.
    fn unread(&mut self, why: String) -> Option<String> {
        self.reading = false;
        self.failed(Some(why))
    }

    fn failed(&mut self, failure: Option<String>) -> Option<String> {
        let news = failure != self.failure;
        self.failure.clone_from(&failure);
        failure.filter(|_| news)
    }

    /// Holds the reads back if `error` is a rate limit; whether it is one.
    fn hold_back(&mut self, error: Option<&ide_ci::Error>, now: i64) -> bool {
        let Some(ide_ci::Error::RateLimited { until }) = error else {
            return false;
        };
        self.not_before = until.unwrap_or(now + HELD);
        true
    }
}

/// The issues taken in as orders, by their page, kept per project on this Mac.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Taken {
    taken: BTreeSet<String>,
}

fn taken_file(project: &Path) -> PathBuf {
    project.join("intake.json")
}

/// The issues taken in before. A record that cannot be read is no empty one: every issue would become an order again.
fn load_taken(project: &Path) -> std::io::Result<BTreeSet<String>> {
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
    taken: std::io::Result<BTreeSet<String>>,
}

impl Leitstand {
    /// Reads the issues of every folder whose intake applies and that is not held back.
    fn poll_intake(&self) {
        let now = ide_ci::now();
        let services = self.bridge.services();
        for (root, label, project) in self.folders.intake_folders() {
            let mut intake = self.intake.borrow_mut();
            let state = intake.folders.entry(root.clone()).or_default();
            if !services.is_trusted(&root) || !state.begin(now) {
                continue;
            }
            drop(intake);
            let back = self.back();
            let (folder, done_root, forge) = (root.clone(), root.clone(), services.clone());
            let queued = super::publish::on_lane(
                &*services,
                move || Read {
                    issues: forge.client(&folder).and_then(|client| client.labelled_issues(&label)),
                    taken: load_taken(&project),
                },
                move |read| {
                    back.with(|cx| cx.leitstand().intake_read(cx, &done_root, read));
                },
            );
            if !queued && let Some(state) = self.intake.borrow_mut().folders.get_mut(&root) {
                state.reading = false;
            }
        }
    }

    /// Takes in the new issues `read` found for `root`; the issues it takes are kept before their orders start.
    fn intake_read(&self, cx: &dyn Host, root: &Path, read: Option<Read>) {
        let failure = {
            let mut intake = self.intake.borrow_mut();
            let state = intake.folders.entry(root.to_path_buf()).or_default();
            match read.as_ref().map(|r| (&r.issues, &r.taken)) {
                Some((Ok(_), Err(error))) => state.unread(error.to_string()),
                Some((issues, _)) => state.ended(issues.as_ref().err(), ide_ci::now()),
                None => state.unread("the read panicked".to_string()),
            }
        };
        if let Some(failure) = failure {
            ide_core::diag::report("reading issues for the Leitstand", failure);
        }
        let Some(Read {
            issues: Ok(issues),
            taken,
        }) = read
        else {
            return;
        };
        self.issue_updates(cx, root, &issues);
        let Ok(mut taken) = taken else { return };
        let orders = self.folders.new_issue_orders(root, &issues, &taken);
        if orders.is_empty() {
            return;
        }
        let Some(project) = self.folders.borrow().get(root).map(|f| f.project.clone()) else {
            return;
        };
        taken.extend(orders.iter().filter_map(|o| o.issue.as_ref().map(|i| i.url.clone())));
        let (root, back) = (root.to_path_buf(), self.back());
        let queued = ide_core::lane::DISK.try_run(move || match save_taken(&project, taken) {
            Ok(()) => ide_core::main_thread::main_soon(move || {
                back.with(|cx| {
                    for order in orders {
                        cx.leitstand().command(cx, &root, Command::New(order));
                    }
                });
            }),
            Err(error) => ide_core::diag::report("keeping the issues taken in", error),
        });
        if queued.is_err() {
            ide_core::diag::report("keeping the issues taken in", "the disk lane took no more work");
        }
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
    /// The folders with a confirmed intake and a valid workflow file: root, label and the folder of what is kept.
    pub(super) fn intake_folders(&self) -> Vec<(PathBuf, String, PathBuf)> {
        self.borrow()
            .iter()
            .filter(|(_, f)| f.factory.regime().errors().is_empty())
            .filter_map(|(root, f)| {
                let intake = f.factory.rules().intake()?;
                Some((root.clone(), intake.label.clone(), f.project.clone()))
            })
            .collect()
    }

    /// The orders `issues` make for `root`: those with the label by an allowed author, not taken before, not the
    /// origin of an order the folder has, and that the sheet would let start.
    pub(super) fn new_issue_orders(
        &self,
        root: &Path,
        issues: &[ide_ci::Issue],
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
        let known: BTreeSet<&str> = factory
            .orders()
            .filter_map(|o| o.options().issue.as_ref().map(|i| i.url.as_str()))
            .collect();
        issues
            .iter()
            .filter(|issue| wanted(intake, issue.author(), issue.labels()))
            .filter(|issue| !taken.contains(issue.url()) && !known.contains(issue.url()))
            .map(|issue| {
                let origin = IssueOrigin::freeze(issue.url(), issue.number(), issue.author(), issue.body());
                issue_order(origin, issue.title())
            })
            .filter(|order| {
                check_new_order(order, factory.rules(), factory.regime().stage(), false, &folder.agents).ok()
            })
            .collect()
    }
}

impl Leitstand {
    /// Hands the factory of `root` the text of each issue in `issues` that an open order came from and that reads
    /// differently from what the order froze or last noted (E176).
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
    /// and no rate limit holds its reads back; what the issue says now reaches the factory (E176).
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
        let forge = services.clone();
        let queued = super::publish::on_lane(
            &*services,
            move || forge.client(&folder).and_then(|client| client.issue(number)),
            move |read| {
                back.with(|cx| cx.leitstand().issue_checked(cx, &done_root, &id, &url, read));
            },
        );
        if !queued && let Some(state) = self.intake.borrow_mut().folders.get_mut(root) {
            state.checking.remove(order);
        }
    }

    /// The issue of `order` as read again; a rate limit holds the folder's reads back, other failures leave the order
    /// as it is.
    fn issue_checked(
        &self,
        cx: &dyn Host,
        root: &Path,
        order: &OrderId,
        url: &str,
        read: Option<ide_ci::Result<ide_ci::Issue>>,
    ) {
        if let Some(state) = self.intake.borrow_mut().folders.get_mut(root) {
            state.checking.remove(order);
            state.hold_back(read.as_ref().and_then(|read| read.as_ref().err()), ide_ci::now());
        }
        let Some(Ok(issue)) = read else { return };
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
    fn a_folder_reads_its_issues_once_at_a_time_and_not_before_a_rate_limit_is_over() {
        let mut state = FolderIntake::default();
        assert!(state.begin(100));
        assert!(!state.begin(100), "a read is on its way");
        assert_eq!(
            state.ended(Some(&ide_ci::Error::RateLimited { until: Some(200) }), 100),
            None
        );
        assert!(!state.begin(199) && !state.begin_check(&OrderId("o-1".into()), 199));
        assert!(state.begin(200));
        state.ended(Some(&ide_ci::Error::RateLimited { until: None }), 200);
        assert!(!state.begin(200 + HELD - 1) && state.begin(200 + HELD));
    }

    #[test]
    fn a_failure_that_lasts_is_reported_once() {
        let mut state = FolderIntake::default();
        assert_eq!(state.unread("no".into()).as_deref(), Some("no"));
        assert_eq!(state.unread("no".into()), None);
        assert_eq!(state.ended(None, 0), None);
        assert_eq!(state.unread("no".into()).as_deref(), Some("no"));
    }

    #[test]
    fn an_order_whose_issue_is_being_read_is_not_asked_for_again() {
        let mut state = FolderIntake::default();
        let order = OrderId("o-1".into());
        assert!(state.begin_check(&order, 0) && !state.begin_check(&order, 0));
    }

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
