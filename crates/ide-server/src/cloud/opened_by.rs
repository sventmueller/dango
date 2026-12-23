//! Which iPhone command opened which of the server's agent sessions (E417): a new thread the server starts is noted
//! under the command's id, and the snapshot names that id at the session, so the iPhone's row for the thread it asked
//! for gives way to this session and no other.

use std::collections::HashSet;
use std::sync::Mutex;

use ide_companion::{Action, Born};
use ide_core::LockRepairing;

use super::Host;
use super::commands::Handled;
use crate::sessions;
use ide_core::clock::now_ms_f64 as now_ms;

/// The sessions opened by an iPhone's command lately.
#[derive(Default)]
pub(crate) struct Opened {
    born: Mutex<Born>,
}

impl Opened {
    /// Each change is one map operation, so a panic leaves nothing half done.
    fn lock(&self) -> std::sync::MutexGuard<'_, Born> {
        self.born
            .lock_repairing("the sessions the iPhone's commands opened", |_| {})
    }

    /// The iPhone command that opened agent session `agent`, while the iPhone may still wait for it.
    pub(crate) fn command(&self, agent: u64) -> Option<String> {
        self.lock().command(&key(agent), now_ms())
    }
}

/// Carries out `action` of command `command` with `carry`; the one agent session a new thread adds is noted as
/// opened by the command. Two that start at once leave it open which, so neither is noted.
pub(crate) fn noting(hub: &dyn Host, command: &str, action: &Action, carry: impl FnOnce() -> Handled) -> Handled {
    if !matches!(action, Action::NewThread { .. }) {
        return carry();
    }
    let before = running(hub);
    let handled = carry();
    if matches!(handled, Handled::Done)
        && let (Some(before), Some(after)) = (before, running(hub))
        && let Some(agent) = only_new(&before, &after)
    {
        hub.companion().opened().lock().note(&key(agent), command, now_ms());
    }
    handled
}

fn running(hub: &dyn Host) -> Option<HashSet<u64>> {
    sessions::running(hub.agents()).map(|agents| agents.iter().map(|agent| agent.id).collect())
}

/// The one id of `after` that `before` lacks.
fn only_new(before: &HashSet<u64>, after: &HashSet<u64>) -> Option<u64> {
    let mut new = after.difference(before);
    match (new.next(), new.next()) {
        (Some(id), None) => Some(*id),
        _ => None,
    }
}

fn key(agent: u64) -> String {
    format!("agent-{agent}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_single_new_session_counts_as_the_commands() {
        let before: HashSet<u64> = [1, 2].into();
        assert_eq!(only_new(&before, &[1, 2, 3].into()), Some(3));
        assert_eq!(only_new(&before, &[1, 2].into()), None);
        assert_eq!(only_new(&before, &[1, 2, 3, 4].into()), None, "two at once");
        assert_eq!(
            only_new(&before, &[2, 5].into()),
            Some(5),
            "one that ended meanwhile does not matter"
        );
        let opened = Opened::default();
        opened.lock().note(&key(5), "c-1", now_ms());
        assert_eq!(opened.command(5), Some("c-1".into()));
        assert_eq!(opened.command(3), None);
    }
}
