//! How much an agent does without asking, compared across agents, so that one started by another works in the mode
//! closest to its starter's (E581).

use serde::{Deserialize, Serialize};

use crate::agents::{CLAUDE, CODEX_PRESET, OPENCODE_PRESET};

/// The more an agent does without asking, the greater.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Freedom {
    /// It plans and changes nothing.
    Plan,
    /// It asks before each change.
    Ask,
    /// It changes files in the project and asks for the rest.
    Edits,
    /// It asks only where something looks risky.
    Auto,
    /// It never asks.
    Full,
}

use Freedom::{Ask, Auto, Edits, Full, Plan};

/// The modes agents over ACP name, whose ids are no fixed set.
const ACP: [(&str, Freedom); 16] = [
    ("plan", Plan),
    ("default", Ask),
    ("ask", Ask),
    ("manual", Ask),
    ("read-only", Ask),
    ("accept-edits", Edits),
    ("acceptEdits", Edits),
    ("autoEdit", Edits),
    ("auto_edit", Edits),
    ("workspace-write", Edits),
    ("auto", Auto),
    ("agent", Auto),
    ("code", Auto),
    ("yolo", Full),
    ("autopilot", Full),
    ("bypassPermissions", Full),
];

const CLAUDE_MODES: [(&str, Freedom); 5] = [
    ("plan", Plan),
    ("default", Ask),
    ("acceptEdits", Edits),
    ("auto", Auto),
    ("bypassPermissions", Full),
];

const CODEX_MODES: [(&str, Freedom); 3] = [("read-only", Ask), ("auto", Edits), ("full-access", Full)];

/// OpenCode's agents: `build` asks as its configuration says, which is not at all unless the user wrote rules.
const OPENCODE_MODES: [(&str, Freedom); 2] = [("plan", Plan), ("build", Auto)];

/// The own agent's profile and approval, as the app remembers them.
const OWN_MODES: [(&str, Freedom); 4] = [
    ("ask manual", Plan),
    ("write manual", Ask),
    ("write edits", Edits),
    ("write all", Full),
];

fn known(agent: &str) -> &'static [(&'static str, Freedom)] {
    match agent {
        CLAUDE => &CLAUDE_MODES,
        CODEX_PRESET => &CODEX_MODES,
        OPENCODE_PRESET => &OPENCODE_MODES,
        "own-agent" => &OWN_MODES,
        _ => &ACP,
    }
}

impl Freedom {
    /// How free `agent` is in its mode `mode`; `None` for a mode nobody here knows.
    pub fn of(agent: &str, mode: &str) -> Option<Freedom> {
        if mode == crate::modes::PLAN_PLUS || (agent == "own-agent" && mode.starts_with("ask")) {
            return Some(Plan);
        }
        let named = known(agent)
            .iter()
            .find(|(id, _)| *id == ide_acp::launch::mode_name(mode));
        named.map(|(_, freedom)| *freedom)
    }

    /// This freedom for an agent without the sandbox its starter has: it asks before what the sandbox would hold back.
    pub fn without_sandbox(self) -> Freedom {
        match self {
            Auto | Full => Edits,
            asks => asks,
        }
    }

    /// The modes of `agent`, the closest to this freedom first. Only a planning agent has others plan, since a plan
    /// alone does no work.
    pub fn modes_of(self, agent: &str) -> Vec<&'static str> {
        let order: &[Freedom] = match self {
            Plan => &[Plan, Ask, Edits, Auto, Full],
            Ask => &[Ask, Edits, Auto, Full],
            Edits => &[Edits, Ask, Auto, Full],
            Auto => &[Auto, Edits, Ask, Full],
            Full => &[Full, Auto, Edits, Ask],
        };
        let known = known(agent);
        (order.iter())
            .flat_map(|wanted| known.iter().filter(move |(_, freedom)| freedom == wanted))
            .map(|(id, _)| *id)
            .collect()
    }

    /// Whether `agent` in its mode `mode` does no more unasked than this freedom allows, where asking before each change
    /// is always careful enough; not for a mode nobody here knows.
    pub fn covers(self, agent: &str, mode: &str) -> bool {
        Freedom::of(agent, mode).is_some_and(|freedom| freedom <= self.max(Ask))
    }

    /// What an OpenCode session asks for beyond the rules of its agent.
    pub(crate) fn opencode_asks(self) -> Option<ide_opencode::Asks> {
        match self {
            Ask => Some(ide_opencode::Asks::Everything),
            Edits => Some(ide_opencode::Asks::AllButEdits),
            Plan | Auto | Full => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn closest(from: (&str, &str), to: &str) -> Option<&'static str> {
        Freedom::of(from.0, from.1)?.modes_of(to).first().copied()
    }

    #[test]
    fn a_started_agent_takes_the_mode_closest_to_its_starters() {
        for (from, to, mode) in [
            (("claude", "default"), "codex-acp", "read-only"),
            (("claude", "acceptEdits"), "codex-acp", "auto"),
            (("claude", "auto"), "codex-acp", "auto"),
            (("claude", "bypassPermissions"), "codex-acp", "full-access"),
            (("claude", "bypassPermissions"), "own-agent", "write all"),
            (("claude", "planPlus"), "opencode", "plan"),
            (("codex-acp", "auto"), "claude", "acceptEdits"),
            (("opencode", "build"), "claude", "auto"),
            (("own-agent", "ask manual"), "claude", "plan"),
            (("own-agent", "write edits"), "claude", "acceptEdits"),
            (("antigravity-acp", "accept-edits"), "claude", "acceptEdits"),
        ] {
            assert_eq!(closest(from, to), Some(mode), "{from:?} to {to}");
        }
        assert_eq!(closest(("some-acp", "future"), "claude"), None);
    }

    #[test]
    fn a_mode_covers_only_what_is_no_freer_and_known() {
        let acp = "some-acp";
        assert!(Ask.covers(acp, "ask") && Ask.covers(acp, "plan") && Plan.covers(acp, "default"));
        assert!(!Ask.covers(acp, "accept-edits") && !Edits.covers(acp, "code") && !Auto.covers(acp, "yolo"));
        assert!(!Auto.covers(acp, "future"));
        let modes = Auto.modes_of(acp);
        let at = |mode: &str| modes.iter().position(|known| *known == mode);
        assert!(at("ask") < at("yolo"), "a freer mode comes last: {modes:?}");
    }

    #[test]
    fn every_mode_the_app_sets_is_known() {
        for (id, _, _) in crate::modes::claude_table() {
            assert!(Freedom::of(CLAUDE, id).is_some(), "{id}");
        }
        for mode in ide_codex::MODES {
            assert!(Freedom::of(CODEX_PRESET, mode.id).is_some(), "{}", mode.id);
        }
    }
}
