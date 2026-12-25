//! How each agent looks in the tab bar.

use ide_session::agents::Agent;
use objc2::rc::Retained;
use objc2_app_kit::NSColor;

use crate::style::{self, Rgb};
use ide_ui_common::paint;

/// How an agent looks in the tab bar.
pub trait AgentLook {
    /// Its colour, which tells its tabs apart in the tab bar, with enough contrast in every appearance; the system's
    /// accent colour for an agent without one.
    fn colour(&self) -> Retained<NSColor>;

    /// The colours of its mark's left, top, right and bottom point in the tab bar, for an agent that shows four.
    fn four_colours(&self) -> Option<[Retained<NSColor>; 4]>;
}

impl AgentLook for Agent {
    fn colour(&self) -> Retained<NSColor> {
        match (self, rgb(self)) {
            (Agent::Claude, _) => style::terracotta(),
            (_, Some(rgb)) => style::accent(rgb),
            (_, None) => paint::accent(),
        }
    }

    fn four_colours(&self) -> Option<[Retained<NSColor>; 4]> {
        four_colours_of(self.id())
    }
}

fn rgb(agent: &Agent) -> Option<Rgb> {
    brand(agent.id()).or_else(|| match agent {
        Agent::Acp(agent) => agent.colour().and_then(rgb_of),
        _ => None,
    })
}

/// The colour the owner gave an agent the app ships with, by the agent's or its CLI's id.
fn brand(id: &str) -> Option<Rgb> {
    match id {
        "claude" | "claude-acp" => Some(style::TERRACOTTA),
        "codex-acp" | "codex" => Some(Rgb(0x1F, 0x6F, 0xEB)),
        "opencode" => Some(Rgb(0x3A, 0x3A, 0x3C)),
        "gemini" | "antigravity-acp" | "agy" => Some(GOOGLE[0]),
        #[cfg(feature = "own-agent")]
        own if own == ide_agent::session::AGENT_ID => Some(Rgb(0x2D, 0xA4, 0x4E)),
        _ => None,
    }
}

/// Google's blue, yellow, red and green, which its agents' marks show as Gemini's star does: blue at the right, yellow
/// at the left, red at the top, green at the bottom.
const GOOGLE: [Rgb; 4] = [
    Rgb(0x42, 0x85, 0xF4),
    Rgb(0xFB, 0xBC, 0x04),
    Rgb(0xEA, 0x43, 0x35),
    Rgb(0x34, 0xA8, 0x53),
];

fn four_colours_of(id: &str) -> Option<[Retained<NSColor>; 4]> {
    let [blue, yellow, red, green] = GOOGLE.map(style::accent);
    matches!(id, "gemini" | "antigravity-acp" | "agy").then(|| [yellow, red, blue, green])
}

fn rgb_of(hex: &str) -> Option<Rgb> {
    let hex = hex.strip_prefix('#')?;
    let value = u32::from_str_radix(hex, 16).ok().filter(|_| hex.len() == 6)?;
    let part = |shift: u32| u8::try_from((value >> shift) & 0xff).unwrap_or(0);
    Some(Rgb(part(16), part(8), part(0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shipped_agent_has_the_colour_the_owner_gave_it() {
        assert_eq!(brand("claude"), Some(style::TERRACOTTA));
        assert_eq!(brand("codex-acp"), brand("codex"), "the agent and its CLI look alike");
        assert!(brand("opencode").is_some());
        assert_eq!(brand("someone-else"), None);
    }

    #[test]
    fn only_googles_agents_show_four_colours() {
        assert!(four_colours_of("antigravity-acp").is_some());
        assert!(four_colours_of("agy").is_some());
        assert!(four_colours_of("codex-acp").is_none());
    }

    #[test]
    fn colours_of_the_register_are_read_as_six_hex_digits() {
        assert_eq!(rgb_of("#1F6FEB"), Some(Rgb(0x1F, 0x6F, 0xEB)));
        assert_eq!(rgb_of("1F6FEB"), None);
        assert_eq!(rgb_of("#FFF"), None);
        assert_eq!(rgb_of("#GGGGGG"), None);
    }
}
