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

use ide_core::explain::Explain;
use ide_factory::event::BaseRef;
use ide_factory::ids::{BranchName, CommitHash, ConfirmationHash};
use ide_factory::options::NewOrder;
use ide_factory::panel::{Board, Fleet, Panel};
use ide_factory::workflow::WorkflowError;
use ide_factory::workflow::rules::Loosening;
use ide_factory::{InputKind, Order, OrderId, Refusal, RequestId, RestoreProblem, SessionEvent};

pub use ide_leitstand_wire::Command;

use super::delivery::Delivery;
use super::notices::order_name;
use super::owed::Owed;
use super::{Leitstand, ListenerId, diff_reads, git};
use crate::Host;

impl Leitstand {
    /// Calls `listener` with a folder's root after each change of its orders, as long as the app runs.
    pub fn listen(&self, listener: impl Fn(&Path) + 'static) -> ListenerId {
        self.listeners.add(listener)
    }

    /// Whether `root` has a factory: it is trusted and a window showed it.
    pub fn has(&self, root: &Path) -> bool {
        self.folders.borrow().contains_key(root)
    }

    /// The panel's list of `root`'s orders, grouped by station.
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

    /// The errors of `root`'s workflow file; while there are any, no new station starts.
    pub fn errors(&self, root: &Path) -> Vec<WorkflowError> {
        self.folders
            .borrow()
            .get(root)
            .map(|f| f.factory.regime().errors().to_vec())
            .unwrap_or_default()
    }

    /// The loosenings `root`'s workflow file asks for that wait for the user's confirmation.
    pub fn pending_loosenings(&self, root: &Path) -> Vec<Loosening> {
        self.folders
            .borrow()
            .get(root)
            .map(|f| f.factory.rules().pending().to_vec())
            .unwrap_or_default()
    }

    /// The hash of `root`'s gate command set and whether the user confirmed it.
    pub fn gates(&self, root: &Path) -> Option<(ConfirmationHash, bool)> {
        let folders = self.folders.borrow();
        let rules = folders.get(root)?.factory.rules();
        Some((rules.gate_hash()?.clone(), rules.gates_confirmed()))
    }

    /// What was refused since the user's last command for `root`, with why.
    pub fn refusals(&self, root: &Path) -> Vec<Refusal> {
        self.folders
            .borrow()
            .get(root)
            .map(|f| f.refusals.clone())
            .unwrap_or_default()
    }

    /// `command` as the user means it: "Weiter" on an order that waits for changed gate commands confirms the
    /// folder's current set.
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
        self.folders.borrow_mut().get_mut(root)?.refusals.clear();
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
        self.note_arriving(root, &id, &order);
        let folder = root.to_path_buf();
        // Without a base, as without a repository, the order still comes in, and its worktree fails in words the user
        // reads.
        let baseless = || BaseRef {
            branch: None,
            commit: None,
        };
        let owed = {
            let (root, id, order) = (folder.clone(), id.clone(), order.clone());
            let base = baseless();
            Owed::new(self.back(), move |_| {
                let input = InputKind::NewOrder {
                    id,
                    order,
                    base,
                    dirty: false,
                };
                Delivery::Input(root, Box::new(input))
            })
        };
        self.bridge.queue_git(root, move |folder, login| {
            let main = git::open(folder, login);
            let base = main.as_ref().map_err(Explain::explain).and_then(|main| {
                let base = || {
                    Ok(BaseRef {
                        branch: main.current_branch()?.map(BranchName::new),
                        commit: main.head()?.map(|commit| CommitHash::new(commit.as_str())),
                    })
                };
                base().map_err(|error: ide_git::Error| error.explain())
            });
            let base = base.unwrap_or_else(|why| {
                ide_core::diag::report("reading an order's base", why);
                baseless()
            });
            let options = ide_git::StatusOptions {
                untracked: ide_git::Untracked::No,
                ignored: false,
            };
            let dirty = main.is_ok_and(|main| match main.status(options) {
                Ok(status) => !status.entries.is_empty(),
                Err(error) => {
                    ide_core::diag::report("looking for uncommitted changes at an order's start", error.explain());
                    false
                }
            });
            let input = InputKind::NewOrder { id, order, base, dirty };
            owed.answer(Delivery::Input(folder.to_path_buf(), Box::new(input)));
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
    /// a worktree's preparation, a git operation or a retry's wait.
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

    /// Every order that runs, by name, for the question before quitting.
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

    /// The names of the orders with an open session of `agent`, also one that waits for its next prompt.
    pub fn open_with(&self, agent: &ide_factory::routing::Agent) -> Vec<String> {
        let sessions = self.sessions.borrow();
        sessions.open_with(agent).map(|link| order_name(&link.title)).collect()
    }

    /// Tells the views of `root` that its orders changed in a runtime elsewhere, such as the server's.
    pub fn changed_elsewhere(&self, root: &Path) {
        self.changed(root);
    }

    /// The folder of the worktree of `order`, while it has one, as its factory knows it.
    pub fn worktree(&self, root: &Path, order: &OrderId) -> Option<PathBuf> {
        self.with_order(root, order, |o| {
            o.work().worktree().map(|path| path.as_path().to_path_buf())
        })
        .flatten()
    }

    /// The order tab of `order`, with the hunks of its diff once the git lane has read them for the diff the order
    /// holds now; hunks read for an earlier diff never show.
    pub fn detail(&self, root: &Path, order: &OrderId) -> Option<crate::model::detail::Detail> {
        let (sections, failure) = diff_reads::sections(self, root, order)?;
        let (forge, default_branch) = self.forge_access(root);
        let now = self.clock.now().wall;
        let folders = self.folders.borrow();
        let factory = &folders.get(root)?.factory;
        let o = factory.order(order)?;
        let held = ide_factory::panel::Hold::of(factory, o);
        let turns = factory.rules().limits().turns_per_station();
        let detail = crate::model::detail::Detail::new(o, now, sections).with_unread_diff(failure);
        let detail = detail
            .with_hold(held.as_ref())
            .with_family(factory, o)
            .with_forge(forge, default_branch.as_ref());
        drop(folders);
        Some(detail.with_now(super::now::now_steps(self, root, order), turns))
    }
}

/// Whether `order` runs and would pause without a window of its folder: past intake, not finished, and not waiting
/// for a free slot.
fn in_flight(order: &Order) -> bool {
    order.station() != ide_factory::Station::Intake
        && !order.finished()
        && *order.condition() == ide_factory::Condition::Running
        && !matches!(
            order.phase(),
            ide_factory::event::Phase::Slot | ide_factory::event::Phase::Parts
        )
}
