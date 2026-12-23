//! The permission modes of a server session as the iPhone shows and switches them (`Action::SetMode`, E397–E400): a
//! client's tab reports its own list, the only one with Plan+; without a client the server lists them from the
//! catalogue, switches them itself and starts its next sessions of that agent in the last one switched.

use ide_companion::ModeChoice;
use ide_session::modes::{self, Mode, PLAN_PLUS};
use ide_session::{Command, HandleCall, HandleReply, Reply as SessionReply};
use ide_thread::actor::Actor;
use ide_thread::{Capabilities, Thread};
use splat_i18n::t;

use super::Host;
use super::commands::{Handled, refused};
use crate::{catalogue, sessions};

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

/// Has session `id`, which no client shows, run in `mode` for `by`, one it offers.
pub(crate) fn set(hub: &dyn Host, id: u64, mode: &str, by: &Actor) -> Handled {
    if mode == PLAN_PLUS {
        return refused(t("Dafür muss Dango auf dem Mac geöffnet sein."));
    }
    let Some(agent) = sessions::agent(hub.agents(), id) else {
        return refused(t("Die Sitzung gibt es auf dem Server nicht mehr."));
    };
    // A released session offers none, so it is refused here without waking it.
    let offered = super::settings::offered(hub, &agent);
    if !offered
        .modes
        .iter()
        .any(|offered| offered.id == mode && offered.enabled)
    {
        return refused(t("Der Agent bietet diese Wahl nicht mehr an."));
    }
    let taken = if offered.acp {
        let command = Command::SetMode(mode.to_owned());
        super::commands::took_by(sessions::ask_command(hub.agents(), id, command, by), |reply| {
            matches!(reply, SessionReply::Applied(Ok(())))
        })
    } else {
        // Claude answers once it switched, so only then is the mode the session's (C9, F18).
        match sessions::ask_handle(hub.agents(), id, HandleCall::SetPermissionMode(mode.to_owned())) {
            sessions::HandleAsked::Reply(HandleReply::Done) => Handled::Done,
            sessions::HandleAsked::Unknown => super::commands::unknown(),
            sessions::HandleAsked::Reply(_) | sessions::HandleAsked::NotRun => {
                refused(t("Der Agent hat den Befehl nicht angenommen."))
            }
        }
    };
    // Only a mode the agent confirmed starts the next sessions; one still open is not remembered.
    if taken == Handled::Done {
        hub.tabs().remember_mode(&catalogue::key(agent.thread.agent()), mode);
    }
    taken
}

#[cfg(test)]
mod tests {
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
