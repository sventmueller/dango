//! The sessions the iPhone's commands opened.

use std::sync::Mutex;

use ide_companion::Born;
use ide_core::LockRepairing;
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

    /// Notes that the iPhone's command `command` opened agent session `agent`.
    pub(crate) fn note(&self, agent: u64, command: &str) {
        self.lock().note(&key(agent), command, now_ms());
    }
}

fn key(agent: u64) -> String {
    format!("agent-{agent}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_names_the_command_that_opened_it() {
        let opened = Opened::default();
        opened.note(5, "c-1");
        assert_eq!(opened.command(5), Some("c-1".into()));
        assert_eq!(opened.command(3), None);
    }
}
