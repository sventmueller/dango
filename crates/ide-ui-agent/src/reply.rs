//! The answers a request in an agent tab takes, why one did not reach the agent, and what the tab's agent hears of one.

use ide_thread::{EntryKind, PermissionOption};

use crate::cards::request::{ALLOW_ONCE, DENY, DENY_ALWAYS};
use crate::tab::AgentTab;

/// An answer to a request, given outside the tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// The option of a permission request at this index of its options.
    Permission(usize),
    /// Option `option` of question `question`; the answers go out once every question has one.
    Question { question: u8, option: u8 },
    /// What becomes of a plan.
    Plan(PlanReply),
}

/// What becomes of a plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanReply {
    Approve,
    Revise,
    /// It is not carried out and the agent stops.
    Reject,
}

/// Why an answer given outside the tab did not reach the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// The request no longer waits, or never did.
    NotWaiting,
    /// The answer does not fit the request.
    Unfit,
    /// The agent cannot decline the request without stopping its turn (E284).
    NotDeclinable,
    /// The agent did not take the answer; the request still waits (E283).
    Failed,
}

/// Whether the agent of `tab` can decline a request of `kind` without stopping its turn, which the card's close
/// button needs (E284).
pub fn declinable(tab: &AgentTab, kind: &EntryKind) -> bool {
    declines(kind, matches!(tab.identity.agent(), crate::Agent::Claude))
}

/// Whether a request of `kind` can be declined with the turn going on; `claude` when Claude asks, whose plan goes
/// back to planning when the user declines it.
pub(crate) fn declines(kind: &EntryKind, claude: bool) -> bool {
    match kind {
        // Every agent hears a declined question as its answer.
        EntryKind::Question(_) => true,
        // Refusing once goes on with the turn; refusing always would keep a rule the user did not ask for.
        EntryKind::PermissionRequest(request) => request.options.contains(&PermissionOption::Deny),
        EntryKind::PlanApproval(_) => claude,
        _ => false,
    }
}

/// The option of `options` the button tagged `what` stands for, but allowing always with a rule.
pub(crate) fn option_of(options: &[PermissionOption], what: u8) -> Option<usize> {
    let wanted = match what {
        ALLOW_ONCE => PermissionOption::AllowOnce,
        DENY => PermissionOption::Deny,
        DENY_ALWAYS => PermissionOption::DenyAlways,
        _ => return None,
    };
    options.iter().position(|o| *o == wanted)
}

/// Whether the agent of `tab` hears why the user refused a tool: Claude does, an ACP agent and the own one only
/// get the refusal.
pub fn hears_reasons(tab: &AgentTab) -> bool {
    !tab.identity.agent().is_acp() && !tab.identity.agent().is_own()
}
