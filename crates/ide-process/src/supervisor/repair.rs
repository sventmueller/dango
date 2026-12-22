//! The register as it is after a panic halfway through a change: whatever was left half done is brought back in line,
//! and processes, listeners and fences stay as they are, since without them nothing ends or is heard of.

use std::sync::{Mutex, MutexGuard};

use ide_core::LockRepairing;

use super::{ENDINGS_KEPT, Register};

/// The register's lock, which repairs the register after a panic under it.
pub(super) trait Locked {
    fn locked(&self) -> MutexGuard<'_, Register>;
}

impl Locked for Mutex<Register> {
    fn locked(&self) -> MutexGuard<'_, Register> {
        self.lock_repairing("process register", Register::repair)
    }
}

impl Register {
    fn repair(&mut self) {
        let last = self.entries.keys().chain(self.agent_trees.keys()).map(|id| id.0).max();
        self.next = self.next.max(last.unwrap_or(0));
        let last = self.listeners.iter().map(|(id, _)| *id).max();
        self.next_listener = self.next_listener.max(last.unwrap_or(0));
        while self.ended.len() > ENDINGS_KEPT {
            self.ended.pop_front();
        }
        let entries = &self.entries;
        self.awaited.retain(|id| entries.contains_key(id));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::SystemTime;

    use super::*;
    use crate::supervisor::{Entry, Kind, Origin, ProcessInfo};
    use crate::{Ending, ProcessId};

    fn entry(id: u64) -> Entry {
        Entry {
            info: ProcessInfo {
                id: ProcessId(id),
                pid: 1,
                kind: Kind::Tool,
                label: "tool".into(),
                started: SystemTime::now(),
                origin: Origin::Registered,
            },
            graceful: None,
        }
    }

    #[test]
    fn a_register_left_halfway_is_brought_back_in_line_and_keeps_its_processes() {
        let shared = Arc::new(Mutex::new(Register::default()));
        let held = Arc::clone(&shared);
        let _ = std::thread::spawn(move || {
            let mut register = held.lock().unwrap();
            register.entries.insert(ProcessId(7), entry(7));
            register.listeners.push((4, Arc::new(|_: &super::super::Event| {})));
            register.awaited.extend([ProcessId(7), ProcessId(8)]);
            register
                .ended
                .extend((0..=ENDINGS_KEPT as u64).map(|n| (ProcessId(100 + n), Ending::Unknown)));
            panic!("halfway through a change");
        })
        .join();

        let register = shared.locked();
        assert!(!shared.is_poisoned());
        assert!(register.next >= 7, "a new process takes a number no process has");
        assert!(register.next_listener >= 4);
        assert_eq!(register.ended.len(), ENDINGS_KEPT);
        assert_eq!(register.awaited.iter().copied().collect::<Vec<_>>(), [ProcessId(7)]);
        assert!(register.entries.contains_key(&ProcessId(7)));
        assert_eq!(register.listeners.len(), 1);
    }
}
