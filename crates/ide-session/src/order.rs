//! Work orders (E162, E173, E189), which only Dango's Leitstand runs (phase 15 G5): the roles, the bounds a
//! session runs in and the rule that answers its requests. An order's bounds per path (E173):
//!
//! | Path | Builder | Readers |
//! |---|---|---|
//! | Claude | `ide_claude::OrderBounds`: `dontAsk` (or `default` without O1, where `reset --hard` and `clean` ask), edits allowed in worktree and build folder, git beyond the worktree denied, sandbox with `failIfUnavailable` and no unsandboxed commands, both read blocks, `network.allowedDomains`, no MCP, no web tools, no bypass; only user settings plus the frozen folder's `CLAUDE.md` files and deny and ask rules | the same without edit rules, the writing tools denied and both folders closed to commands' writes |
//! | Codex | `ide_codex::Confinement`: a server of its own, `never`, `workspace-write` with the build folder as write root, no network, apps, plugins, web search, MCP and subagents off; no project `AGENTS.md` or `.codex/`, the frozen `AGENTS.md` as developer instructions | `read-only` |
//! | Own agent | `ide_agent::Policy::order`: sandbox on, nothing asks but destructive git, which with O1 runs when it discards only the worktree's own work; rules files from the frozen folder | the "Nur fragen" profile |
//! | OpenCode, ACP | refused: [`LaunchError::NoRole`] (C48, C72) | refused |
//!
//! An allow-list of domains is refused with [`LaunchError::Unsupported`] on Codex and the own agent, which can only
//! switch the network off (C59). Each turn of an order starts after a checkpoint in the thread
//! [`Order::checkpoint_thread`]; a failed checkpoint fails the turn. An order's session queues what
//! `Driver::steer` hands it instead of steering the running turn.

use std::path::{Path, PathBuf};

use crate::launch::{Launch, LaunchError};
use crate::rule::{Request, RequestRule, UserRule, Verdict};

/// What the model reads when an order refuses a call; for the model, so not translated.
pub const OUTSIDE_ORDER: &str = "This work order does not allow this call: it reaches beyond the order's worktree, \
build folder or network. Carry on within those bounds, or say in your answer what you could not do.";

/// What the model reads when an order refuses a plan; for the model, so not translated.
pub const NO_PLANS: &str = "A work order approves no plans. Carry on with the order and its acceptance criteria \
without leaving plan mode.";

/// The roles of a work order (E162).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    /// Writes the specification; only reads.
    Planner,
    /// Writes in the worktree.
    Builder,
    /// Judges the result; only reads.
    Reviewer,
    /// Reads and sums up; only reads.
    Scout,
}

impl Role {
    /// Whether the role writes; every other role only reads, on paths that block writing (C48).
    pub fn builds(self) -> bool {
        self == Role::Builder
    }

    /// Its name in ids, such as the checkpoint thread's.
    pub fn id(self) -> &'static str {
        match self {
            Role::Planner => "planner",
            Role::Builder => "builder",
            Role::Reviewer => "reviewer",
            Role::Scout => "scout",
        }
    }
}

/// The bounds a work order's session runs in (E173): its worktree, its build folder, what it may read and reach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Order {
    pub order: String,
    pub role: Role,
    /// The order's worktree, which is the session's folder.
    pub worktree: PathBuf,
    /// The order's build folder.
    pub build_dir: Option<PathBuf>,
    /// Folders that may be read besides the worktree and the build folder, such as toolchains, where the path can
    /// keep reads to named folders.
    pub read_roots: Vec<PathBuf>,
    /// The domains commands may reach; none means no network.
    pub allowed_domains: Vec<String>,
    /// Whether requests outside the bounds are refused and the agent told why; without the owner's decision O1 they
    /// go to the user instead (C72). With it, git that discards only the worktree's own work runs without asking,
    /// since the checkpoint before each turn brings it back (E173, C47).
    pub refuse_outside: bool,
    /// The agent configuration frozen from the user's working copy (E172): the project settings and instruction files
    /// the session loads instead of the worktree's.
    pub frozen: Option<PathBuf>,
    /// The user's working copy the worktree belongs to, whose trust a path may hand on to the worktree.
    pub repository: Option<PathBuf>,
    /// The MCP servers the path's own configuration would start, each switched off by name (E191).
    pub mcp_servers: Vec<String>,
}

impl Order {
    /// The name of the checkpoint thread of this order and role (F67): the order's id, with what a ref name cannot
    /// hold replaced, and the role.
    pub fn checkpoint_thread(&self) -> String {
        let id: String = self
            .order
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '-' })
            .collect();
        let id = id.trim_matches('-');
        let id = if id.is_empty() { "order" } else { id };
        let mut name = format!("{id}-{}", self.role.id());
        if name.len() > 128 {
            name = format!("{}-{}", &id[..100.min(id.len())], self.role.id());
        }
        name
    }
}

/// The rule of a work order (E173, E189): the path's bounds let through what lies inside them, so a permission
/// request that still comes reaches beyond them and is refused with a reason, or goes to the user without the owner's
/// decision O1 (C72). Questions always wait for the user, plans are refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrderRule {
    /// Whether requests outside the bounds are refused rather than left to the user.
    pub refuse_outside: bool,
}

impl RequestRule for OrderRule {
    fn decide(&self, request: &Request<'_>) -> Verdict {
        match request {
            Request::Permission(_) if self.refuse_outside => Verdict::Deny(OUTSIDE_ORDER.into()),
            Request::Permission(_) | Request::Question(_) => Verdict::User,
            Request::Plan(_) => Verdict::Deny(NO_PLANS.into()),
        }
    }
}

impl Launch {
    /// A launch of `path` in `folder`, the order's worktree, with `env` for `order`, with the path's own model and no
    /// checkpoints.
    pub fn ordered(
        path: crate::AgentPath,
        folder: impl Into<PathBuf>,
        env: Vec<(String, String)>,
        order: Order,
    ) -> Launch {
        let mut launch = Launch::new(path, folder, env, crate::UserChoices::default());
        launch.order = Some(order);
        launch
    }

    /// The rule the launch implies: the order's, or the user's.
    pub fn rule(&self) -> Box<dyn RequestRule> {
        match &self.order {
            None => Box::new(UserRule),
            Some(order) => Box::new(OrderRule {
                refuse_outside: order.refuse_outside,
            }),
        }
    }
}

/// Writes the words of an order's launch error.
pub(crate) fn describe(error: &LaunchError, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match error {
        LaunchError::NoRole { path } => write!(f, "{path:?} takes no role in work orders: it has no sandbox"),
        LaunchError::Unsupported { path, missing } => write!(f, "{path:?} offers no {missing}"),
        LaunchError::Folder { folder, worktree } => write!(
            f,
            "an order's session works in {}, not in {}",
            worktree.display(),
            folder.display()
        ),
        LaunchError::Untrusted(_) | LaunchError::NotFound(_) | LaunchError::Start(_) => Ok(()),
    }
}

/// Whether `a` and `b` name the same folder, links resolved where they exist.
pub(crate) fn same_folder(a: &Path, b: &Path) -> bool {
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    real(a) == real(b)
}

#[cfg(test)]
mod tests {
    use ide_thread::{PermissionRequest, PlanApproval, Question, RequestState};
    use serde_json::Value;

    use super::*;
    use crate::rule::RequestKind;

    fn order(id: &str, role: Role) -> Order {
        Order {
            order: id.into(),
            role,
            worktree: "/w".into(),
            build_dir: None,
            read_roots: Vec::new(),
            allowed_domains: Vec::new(),
            refuse_outside: true,
            frozen: None,
            repository: None,
            mcp_servers: Vec::new(),
        }
    }

    #[test]
    fn the_checkpoint_thread_is_the_order_and_the_role_in_what_a_ref_name_holds() {
        assert_eq!(order("o-17", Role::Builder).checkpoint_thread(), "o-17-builder");
        assert_eq!(
            order("CSV export/2", Role::Reviewer).checkpoint_thread(),
            "CSV-export-2-reviewer"
        );
        assert_eq!(order("..", Role::Scout).checkpoint_thread(), "order-scout");
        let long = order(&"x".repeat(300), Role::Planner).checkpoint_thread();
        assert!(long.len() <= 128 && long.ends_with("-planner"), "{long}");
        for name in [
            order("a.b", Role::Builder).checkpoint_thread(),
            order("ref.lock", Role::Builder).checkpoint_thread(),
        ] {
            assert!(ide_git::CheckpointThread::new(name.clone()).is_ok(), "{name}");
        }
    }

    #[test]
    fn only_the_builder_writes() {
        assert!(Role::Builder.builds());
        for role in [Role::Planner, Role::Reviewer, Role::Scout] {
            assert!(!role.builds(), "{role:?}");
        }
    }

    fn permission() -> PermissionRequest {
        PermissionRequest {
            request_id: "r1".into(),
            tool_call: None,
            tool_name: "Bash".into(),
            title: None,
            description: None,
            reason: None,
            blocked_path: Some("/etc".into()),
            input: Value::Null,
            options: Vec::new(),
            default_to_no: false,
            state: RequestState::Pending,
            answered_by: None,
        }
    }

    #[test]
    fn an_order_refuses_what_lies_outside_asks_the_user_for_questions_and_refuses_plans() {
        let permission = permission();
        let question = Question {
            request_id: Some("q1".into()),
            tool_call: "c1".into(),
            items: Vec::new(),
            state: RequestState::Pending,
            answered_by: None,
        };
        let plan = PlanApproval {
            request_id: Some("p1".into()),
            tool_call: "c2".into(),
            plan: "Do it".into(),
            state: RequestState::Pending,
            answered_by: None,
        };
        let with_o1 = OrderRule { refuse_outside: true };
        assert_eq!(
            with_o1.decide(&Request::Permission(&permission)),
            Verdict::Deny(OUTSIDE_ORDER.into())
        );
        assert_eq!(with_o1.decide(&Request::Question(&question)), Verdict::User);
        assert_eq!(with_o1.decide(&Request::Plan(&plan)), Verdict::Deny(NO_PLANS.into()));
        let without = OrderRule { refuse_outside: false };
        assert_eq!(without.decide(&Request::Permission(&permission)), Verdict::User);
        assert_eq!(without.decide(&Request::Plan(&plan)), Verdict::Deny(NO_PLANS.into()));
        assert_eq!(UserRule.decide(&Request::Plan(&plan)), Verdict::User);
        assert_eq!(Request::Question(&question).kind(), RequestKind::Question);
    }
}
