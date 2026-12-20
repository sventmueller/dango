//! What the Leitstand's views (B42) and the rest of the app use: the models of `ide_factory::panel` for a folder, the
//! user's commands, and a notice after every change. Everything runs on the main thread; a view reads the models
//! anew when its listener hears of its folder.
//!
//! ```text
//! cx.leitstand().listen(move |root| view.refresh(root));
//! let panel = cx.leitstand().panel(&root);
//! cx.leitstand().command(&cx, &root, Command::Approve(order));
//! ```

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_core::json::named_field;
use ide_factory::event::BaseRef;
use ide_factory::options::{NewOrder, OptionChange};
use ide_factory::panel::{Board, Fleet, Panel};
use ide_factory::workflow::WorkflowError;
use ide_factory::workflow::rules::Loosening;
use ide_factory::{HunkId, InputKind, Order, OrderId, Refusal, RequestId, RestoreProblem, SessionEvent};

use super::{Delivery, GIT, Leitstand, git, order_name};
use crate::Host;

/// A listener's id, to stop listening.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListenerId(u64);

named_field!(of_order, order);
named_field!(of_hash, hash);
named_field!(of_loosening, loosening);

/// What the user can tell the Leitstand.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Command {
    /// A new order from the sheet (E185); it starts at the working copy's branch and HEAD.
    New(#[serde(with = "of_order")] NewOrder),
    /// G1: approve the specification.
    Approve(#[serde(with = "of_order")] OrderId),
    /// Comment the specification for the planner.
    CommentSpec {
        order: OrderId,
        text: String,
    },
    /// The user opened the order's diff, which G2 at class high needs first (R70).
    DiffOpened(#[serde(with = "of_order")] OrderId),
    /// G2: accept the evidence of `fingerprint`, without the `rejected` hunks (C55), named by their file and content
    /// in the diff of the order since its base.
    Accept {
        order: OrderId,
        /// The fingerprint of the evidence the user saw.
        fingerprint: String,
        rejected: Vec<HunkId>,
    },
    /// G2 with the order's branch kept instead of taken over (E177 without O2), without the `rejected` hunks.
    KeepBranch {
        order: OrderId,
        /// The fingerprint of the evidence the user saw.
        fingerprint: String,
        /// The hunks the user rejected.
        rejected: Vec<HunkId>,
    },
    /// Push the kept branch, open a merge request and comment the issue, with G2 when `fingerprint` is given (E177),
    /// which rejects the `rejected` hunks.
    Publish {
        order: OrderId,
        /// The fingerprint of the evidence the user saw, for G2 on the way.
        fingerprint: Option<String>,
        /// The hunks the user rejected.
        rejected: Vec<HunkId>,
        /// The texts of the merge request and the comment.
        texts: ide_factory::publish::Outgoing,
    },
    /// Send the order back to the builder with these words.
    BackToBuilder {
        order: OrderId,
        text: String,
    },
    /// New criteria, one per line (E184).
    ChangeCriteria {
        order: OrderId,
        text: String,
    },
    /// Change one of the order's options.
    ChangeOption {
        order: OrderId,
        change: OptionChange,
    },
    /// Take the order over by hand.
    ByHand(#[serde(with = "of_order")] OrderId),
    /// Hand an order taken over by hand back to the Leitstand.
    BackToLeitstand(#[serde(with = "of_order")] OrderId),
    /// The user edited the order's worktree in its review (E368), a new state to commit and review again.
    Edited(#[serde(with = "of_order")] OrderId),
    Abort(#[serde(with = "of_order")] OrderId),
    /// Delete the finished order with its log and kept reports.
    Delete(#[serde(with = "of_order")] OrderId),
    /// Resume one paused order, or all of them (E167).
    Resume(#[serde(with = "of_order")] Option<OrderId>),
    /// Let a wait pass, such as a ref change or a changed agent configuration.
    Continue(#[serde(with = "of_order")] OrderId),
    /// Answer a question of the order's session in the user's words.
    Answer {
        order: OrderId,
        request: RequestId,
        text: String,
    },
    /// Allow or refuse a permission request outside the order's bounds, which reaches the user without O1 (C72).
    Decide {
        order: OrderId,
        request: RequestId,
        allow: bool,
    },
    /// Confirm the gate command set of this hash (E190).
    ConfirmGates(#[serde(with = "of_hash")] String),
    /// Take the change of the order's issue over (E176).
    TakeIssueChange(#[serde(with = "of_order")] OrderId),
    /// Confirm a loosening the workflow file asks for (E190).
    ConfirmLoosening(#[serde(with = "of_loosening")] Loosening),
    /// Answer the planner's questions, one answer per question (E221).
    AnswerQuestions {
        order: OrderId,
        /// One answer per question.
        answers: Vec<String>,
    },
    /// G1 of a split with the user's edits (E222).
    ApproveSplit {
        order: OrderId,
        /// The user's edits of the split.
        edits: Vec<ide_factory::split::SplitEdit>,
    },
}

impl Leitstand {
    /// Calls `listener` with a folder's root after each change of its orders, as long as the app runs.
    pub fn listen(&self, listener: impl Fn(&Path) + 'static) -> ListenerId {
        let mut listeners = self.listeners.borrow_mut();
        let id = ListenerId(listeners.last().map_or(1, |(id, _)| id.0 + 1));
        listeners.push((id, Rc::new(listener)));
        id
    }

    /// Whether `root` has a factory: it is trusted and a window showed it.
    pub fn has(&self, root: &Path) -> bool {
        self.folders.borrow().contains_key(root)
    }

    /// The panel's list of `root`'s orders, grouped by station (E175).
    pub fn panel(&self, root: &Path) -> Option<Panel> {
        let now = self.clock.now();
        self.folders.borrow().get(root).map(|f| Panel::new(&f.factory, now))
    }

    /// The Leitstand tab's station strip and table of `root`'s orders.
    pub fn board(&self, root: &Path) -> Option<Board> {
        let now = self.clock.now();
        self.folders.borrow().get(root).map(|f| Board::new(&f.factory, now))
    }

    /// The fleet line of `root`, with the quotas and the daily account across projects.
    pub fn fleet(&self, root: &Path) -> Option<Fleet> {
        let now = self.clock.now();
        let (_, day_start) = super::clock::local_day(now.wall);
        let shared = self.shared.borrow();
        self.folders
            .borrow()
            .get(root)
            .map(|f| Fleet::new(&f.factory, &shared.quotas, now, day_start, f.worktree_bytes))
    }

    /// What `read` gives of the order `order` of `root`: its log, evidence, criteria, sessions.
    pub fn with_order<R>(&self, root: &Path, order: &OrderId, read: impl FnOnce(&Order) -> R) -> Option<R> {
        self.folders.borrow().get(root)?.factory.order(order).map(read)
    }

    /// The errors of `root`'s workflow file; while there are any, no new station starts (E190).
    pub fn errors(&self, root: &Path) -> Vec<WorkflowError> {
        self.folders
            .borrow()
            .get(root)
            .map(|f| f.factory.errors().to_vec())
            .unwrap_or_default()
    }

    /// The loosenings `root`'s workflow file asks for that wait for the user's confirmation (E190).
    pub fn pending_loosenings(&self, root: &Path) -> Vec<Loosening> {
        self.folders
            .borrow()
            .get(root)
            .map(|f| f.factory.rules().pending().to_vec())
            .unwrap_or_default()
    }

    /// The hash of `root`'s gate command set and whether the user confirmed it (E190).
    pub fn gates(&self, root: &Path) -> Option<(String, bool)> {
        let folders = self.folders.borrow();
        let rules = folders.get(root)?.factory.rules();
        Some((rules.gate_hash().to_string(), rules.gates_confirmed()))
    }

    /// The commands the last step of `root` refused, with why.
    pub fn refusals(&self, root: &Path) -> Vec<Refusal> {
        self.folders
            .borrow()
            .get(root)
            .map(|f| f.refusals.clone())
            .unwrap_or_default()
    }

    /// `command` as the user means it: "Weiter" on an order that waits for changed gate commands confirms the
    /// folder's current set (E190).
    pub fn confirming_gates(&self, root: &Path, command: Command) -> Command {
        let Command::Continue(order) = &command else {
            return command;
        };
        let waits = self
            .with_order(root, order, |o| {
                *o.condition() == ide_factory::Condition::Waiting(ide_factory::WaitReason::GateCommandsChanged)
            })
            .unwrap_or(false);
        match self.gates(root) {
            Some((hash, false)) if waits => Command::ConfirmGates(hash),
            _ => command,
        }
    }

    /// What went wrong reading `root`'s order logs at the start.
    pub fn restore_problems(&self, root: &Path) -> Vec<RestoreProblem> {
        self.folders
            .borrow()
            .get(root)
            .map(|f| f.problems.clone())
            .unwrap_or_default()
    }

    /// Carries out the user's `command` for the orders of `root`; a refused one shows in `refusals`. A new order's id,
    /// which its first change names.
    pub fn command(&self, cx: &dyn Host, root: &Path, command: Command) -> Option<OrderId> {
        if !self.has(root) {
            return None;
        }
        let input = match command {
            Command::New(order) => return Some(self.new_order(root, order)),
            Command::Decide { order, request, allow } => return self.decide_request(cx, root, &order, request, allow),
            Command::ConfirmLoosening(loosening) => {
                self.confirm(root, loosening.hash());
                return None;
            }
            Command::Approve(order) => InputKind::Approve(order),
            Command::CommentSpec { order, text } => InputKind::CommentSpec(order, text),
            Command::DiffOpened(order) => InputKind::DiffOpened(order),
            Command::Accept {
                order,
                fingerprint,
                rejected,
            } => InputKind::Accept {
                order,
                fingerprint,
                rejected,
            },
            Command::KeepBranch {
                order,
                fingerprint,
                rejected,
            } => InputKind::KeepBranch {
                order,
                fingerprint,
                rejected,
            },
            Command::Publish {
                order,
                fingerprint,
                rejected,
                texts,
            } => InputKind::Publish {
                order,
                fingerprint,
                rejected,
                texts,
            },
            Command::BackToBuilder { order, text } => InputKind::BackToBuilder(order, text),
            Command::ChangeCriteria { order, text } => InputKind::ChangeCriteria(order, text),
            Command::ChangeOption { order, change } => InputKind::ChangeOption(order, change),
            Command::ByHand(order) => InputKind::ByHand(order),
            Command::BackToLeitstand(order) => InputKind::BackToLeitstand(order),
            Command::Edited(order) => InputKind::Edited(order),
            Command::Abort(order) => InputKind::Abort(order),
            Command::Delete(order) => InputKind::Delete(order),
            Command::Resume(order) => InputKind::Resume(order),
            Command::Continue(order) => InputKind::Continue(order),
            Command::Answer { order, request, text } => InputKind::Answer { order, request, text },
            Command::ConfirmGates(hash) => InputKind::ConfirmGates(hash),
            Command::TakeIssueChange(order) => InputKind::TakeIssueChange(order),
            Command::AnswerQuestions { order, answers } => InputKind::AnswerQuestions { order, answers },
            Command::ApproveSplit { order, edits } => InputKind::ApproveSplit { order, edits },
        };
        self.input(cx, root, input);
        None
    }

    /// A new order's id, unique in the app's data folder and as a branch name.
    pub(super) fn order_id(&self, root: &Path) -> OrderId {
        // An order's id reaches its factory only later through the git lane, so ids given out count as taken.
        let mut n = self.clock.now().wall.max(self.last_order.get() + 1);
        loop {
            let id = OrderId(format!("o-{n}"));
            let taken = self
                .folders
                .borrow()
                .get(root)
                .is_some_and(|f| f.taken.contains(&id) || f.factory.order(&id).is_some());
            if !taken {
                self.last_order.set(n);
                return id;
            }
            n += 1;
        }
    }

    /// Reads the working copy's branch, HEAD and whether it has uncommitted changes, then hands the new order over.
    pub(super) fn new_order(&self, root: &Path, order: NewOrder) -> OrderId {
        let id = self.order_id(root);
        self.new_order_as(root, id.clone(), order);
        id
    }

    /// Starts `order` in `root` under the id `id`, which [`Leitstand::order_id`] gave out.
    pub(super) fn new_order_as(&self, root: &Path, id: OrderId, order: NewOrder) {
        let (folder, new) = (root.to_path_buf(), id.clone());
        let back = self.back();
        self.bridge.with_environment(move |login| {
            let queued = GIT.try_run(move || {
                // Without a repository the order still comes in, and its worktree fails in words the user reads.
                let main = git::open(&folder, login).ok();
                let main = main.as_ref();
                let branch = main.and_then(|m| m.current_branch().ok().flatten()).unwrap_or_default();
                let commit = (main.and_then(|m| m.head().ok().flatten()))
                    .map(|c| c.to_string())
                    .unwrap_or_default();
                let options = ide_git::StatusOptions {
                    untracked: ide_git::Untracked::No,
                    ignored: false,
                };
                let dirty = main.is_some_and(|m| m.status(options).is_ok_and(|status| !status.entries.is_empty()));
                let input = InputKind::NewOrder {
                    id: new,
                    order,
                    base: BaseRef { branch, commit },
                    dirty,
                };
                back.deliver(Delivery::Input(folder, Box::new(input)));
            });
            if queued.is_err() {
                ide_core::diag::report("starting an order", "the lane took no more work");
            }
        });
    }

    fn decide_request(
        &self,
        cx: &dyn Host,
        root: &Path,
        order: &OrderId,
        request: RequestId,
        allow: bool,
    ) -> Option<OrderId> {
        let session = self.with_order(root, order, |o| {
            let role = o.crew().turn().map(|t| t.role())?;
            o.crew().session(role).map(|s| s.session().clone())
        })??;
        if self.sessions.borrow_mut().decide(&session, &request.0, allow) {
            let answered = InputKind::Session(order.clone(), session, SessionEvent::Answered { request });
            self.input(cx, root, answered);
        }
        None
    }

    /// The orders of `root` that run, by name: a session works for them, or they have work in flight such as a gate,
    /// a worktree's preparation, a git operation or a retry's wait (E166).
    pub fn running_in(&self, root: &Path) -> Vec<String> {
        let mut names: Vec<String> = self
            .sessions
            .borrow()
            .working()
            .into_iter()
            .filter(|link| link.root == root)
            .map(|link| order_name(&link.title))
            .collect();
        names.dedup();
        if let Some(folder) = self.folders.borrow().get(root) {
            for order in folder.factory.orders().filter(|o| in_flight(o)) {
                let name = order_name(order.title());
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        names
    }

    /// Every order that runs, by name, for the question before quitting (E23, C58).
    pub fn running(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for root in self.folders.roots() {
            for name in self.running_in(&root) {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        names
    }

    /// Tells the views of `root` that its orders changed in a runtime elsewhere, such as the server's.
    pub fn changed_elsewhere(&self, root: &Path) {
        self.changed(root);
    }

    /// The folder of the worktree of `order`, while it has one, as its factory knows it.
    pub fn worktree(&self, root: &Path, order: &OrderId) -> Option<PathBuf> {
        self.with_order(root, order, |o| o.work().worktree().map(PathBuf::from))
            .flatten()
    }

    /// The order tab of `order` (E175), with the hunks of its diff once the git lane has read them for the diff the
    /// order holds now; hunks read for an earlier diff never show.
    pub fn detail(&self, root: &Path, order: &OrderId) -> Option<crate::model::detail::Detail> {
        let key = self.with_order(root, order, diff_key)?;
        let cached = self
            .folders
            .borrow()
            .get(root)
            .and_then(|f| f.sections.get(order))
            .filter(|cached| cached.key == key)
            .map(|cached| cached.read.clone());
        let sections = match cached {
            Some(read) => read,
            None => {
                self.read_sections(root, order, key);
                None
            }
        };
        let (forge, default_branch) = self.forge_access(root);
        let now = self.clock.now().wall;
        let folders = self.folders.borrow();
        let factory = &folders.get(root)?.factory;
        let o = factory.order(order)?;
        let held = ide_factory::panel::Hold::of(factory, o);
        let turns = factory.rules().limits().turns_per_station();
        let detail = crate::model::detail::Detail::new(o, now, sections.unwrap_or_default());
        let detail = detail
            .with_hold(held.as_ref())
            .with_family(factory, o)
            .with_forge(forge, default_branch.as_deref());
        drop(folders);
        Some(detail.with_now(super::now::now_steps(self, root, order), turns))
    }

    /// Reads the hunks of the order's diff since its base on the git lane, named as G2 rejects them, for the diff
    /// `key` names.
    fn read_sections(&self, root: &Path, order: &OrderId, key: String) {
        let Some((base, worktree)) = self.with_order(root, order, |o| {
            (o.base().commit.clone(), o.work().worktree().map(PathBuf::from))
        }) else {
            return;
        };
        if let Some(folder) = self.folders.borrow_mut().get_mut(root) {
            let pending = Sections {
                key: key.clone(),
                read: None,
                files: Vec::new(),
            };
            folder.sections.insert(order.clone(), pending);
        }
        let (folder, id) = (root.to_path_buf(), order.clone());
        let back = self.back();
        self.bridge.with_environment(move |login| {
            let queued = GIT.try_run(move || {
                let sections = worktree
                    .and_then(|tree| {
                        let repos = git::open(&folder, login).ok()?;
                        git::open_in(&repos, &tree).ok()
                    })
                    .and_then(|copy| copy.diff_since(&base, &[] as &[PathBuf]).ok())
                    .map(|diffs| (sections_of(&diffs), files_of(diffs)))
                    .unwrap_or_default();
                back.deliver(Delivery::Sections(folder, id, key, Box::new(sections)));
            });
            if queued.is_err() {
                ide_core::diag::report("reading an order's diff", "the lane took no more work");
            }
        });
    }

    /// The hunks of the order's diff named by `key` were read; they show while the order still holds that diff.
    pub(super) fn sections_read(
        &self,
        root: &Path,
        order: &OrderId,
        key: String,
        (sections, files): (Vec<crate::model::detail::Section>, Vec<ReviewFile>),
    ) {
        if let Some(folder) = self.folders.borrow_mut().get_mut(root)
            && folder.sections.get(order).is_some_and(|cached| cached.key == key)
        {
            let read = Sections {
                key,
                read: Some(sections),
                files,
            };
            folder.sections.insert(order.clone(), read);
        }
        self.changed(root);
    }
}

/// The hunks of an order's diff as last read, or being read, with the diff they belong to.
pub(super) struct Sections {
    key: String,
    read: Option<Vec<crate::model::detail::Section>>,
    /// The diff of each file with the id of each of its hunks, for acceptance in the order's tab (E224).
    files: Vec<ReviewFile>,
}

/// A file's diff with the id of each of its hunks.
pub(super) type ReviewFile = (ide_git::FileDiff, Vec<ide_factory::HunkId>);

/// `diffs` with the id of each hunk, as [`sections_of`] names them.
fn files_of(diffs: Vec<ide_git::FileDiff>) -> Vec<ReviewFile> {
    diffs
        .into_iter()
        .filter_map(|diff| {
            let file = diff
                .new_path
                .as_ref()
                .or(diff.old_path.as_ref())?
                .to_string_lossy()
                .into_owned();
            let ids = diff.hunks.iter().map(|hunk| git::hunk_id(&file, hunk)).collect();
            Some((diff, ids))
        })
        .collect()
}

/// What names the diff of `order` the order tab offers hunks of: the head of its branch, the evidence it holds and
/// whether its worktree is the same.
fn diff_key(order: &Order) -> String {
    format!(
        "{}|{}|{}",
        order.work().head().map_or("", |(commit, _)| commit),
        order.review().evidence().map_or("", |evidence| evidence.fingerprint()),
        order.work().worktree().unwrap_or_default()
    )
}

/// Whether `order` runs and would pause without a window of its folder: past intake, not finished, and not waiting
/// for a free slot (E166, E168).
fn in_flight(order: &Order) -> bool {
    order.station() != ide_factory::Station::Intake
        && !order.finished()
        && *order.condition() == ide_factory::Condition::Running
        && !matches!(
            order.phase(),
            ide_factory::event::Phase::Slot | ide_factory::event::Phase::Parts
        )
}

/// The hunks of `diffs` as the order tab lists them for partial acceptance (C55), each named by its content.
fn sections_of(diffs: &[ide_git::FileDiff]) -> Vec<crate::model::detail::Section> {
    let mut sections = Vec::new();
    for diff in diffs {
        let Some(path) = diff.new_path.as_ref().or(diff.old_path.as_ref()) else {
            continue;
        };
        let file = path.to_string_lossy();
        for hunk in &diff.hunks {
            let header = format!(
                "@@ -{},{} +{},{} @@ {}",
                hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count, hunk.section
            );
            sections.push(crate::model::detail::Section::new(
                git::hunk_id(&file, hunk),
                &file,
                header.trim_end(),
            ));
        }
    }
    sections
}

/// The diff of `order` by file with its hunks' ids, as last read for the diff the order holds now (E224).
pub fn review_files(leitstand: &Leitstand, root: &Path, order: &OrderId) -> Vec<ReviewFile> {
    let Some(key) = leitstand.with_order(root, order, diff_key) else {
        return Vec::new();
    };
    leitstand
        .folders
        .borrow()
        .get(root)
        .and_then(|f| f.sections.get(order))
        .filter(|cached| cached.key == key)
        .map(|cached| cached.files.clone())
        .unwrap_or_default()
}
