//! The permission modes of a server session as the iPhone lists them (E397–E400): a client's tab reports its own list,
//! the only one with Plan+; without a client the server lists them from the catalogue.

use ide_companion::ModeChoice;
use ide_session::modes::{self, Mode};
use ide_thread::{Capabilities, Thread};

fn choices(modes: Vec<Mode>) -> Vec<ModeChoice> {
    (modes.into_iter())
        .map(|mode| ModeChoice {
            id: mode.id,
            label: mode.label,
            symbol: mode.symbol.map(str::to_owned),
            section: mode.section,
            checked: mode.checked,
            enabled: mode.enabled,
        })
        .collect()
}

/// Claude's modes without Plan+, the one `thread` runs in checked.
pub(crate) fn of_claude(thread: &Thread) -> Vec<ModeChoice> {
    let current = match thread.mode() {
        None | Some("manual") => "default",
        Some(mode) => mode,
    };
    choices(modes::claude(current, false))
}

/// The modes an ACP agent, Codex or OpenCode reports in `caps`.
pub(crate) fn of_acp(thread: &Thread, caps: &Capabilities) -> Vec<ModeChoice> {
    choices(modes::reported(thread.agent(), caps))
}

#[cfg(test)]
mod tests {
    use ide_session::modes::PLAN_PLUS;
    use ide_thread::{Mode as Reported, ThreadId, Update};

    use super::*;

    #[test]
    fn claude_checks_the_threads_mode_and_reads_manual_as_the_default() {
        let mut thread = Thread::new(ThreadId::from("t"), "claude", "/w");
        thread.apply(Update::Mode("manual".into()));
        let modes = of_claude(&thread);
        assert!(modes.iter().all(|mode| mode.id != PLAN_PLUS));
        assert_eq!(
            modes.iter().find(|mode| mode.checked).map(|m| m.id.as_str()),
            Some("default")
        );
        assert_eq!(modes[0].symbol.as_deref(), Some("hand.raised"));
        thread.apply(Update::Mode("plan".into()));
        assert_eq!(
            of_claude(&thread)
                .iter()
                .find(|mode| mode.checked)
                .map(|m| m.id.as_str()),
            Some("plan")
        );
    }

    #[test]
    fn other_agents_list_what_they_report_without_symbols() {
        let thread = Thread::new(ThreadId::from("t"), "codex", "/w");
        let caps = Capabilities {
            modes: vec![Reported {
                id: "read-only".into(),
                name: "Read Only".into(),
                description: None,
            }],
            mode: Some("read-only".into()),
            ..Capabilities::default()
        };
        let modes = of_acp(&thread, &caps);
        assert_eq!(modes.len(), 1);
        assert!(modes[0].checked && modes[0].symbol.is_none());
    }
}
