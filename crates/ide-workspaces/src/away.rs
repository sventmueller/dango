//! When the windows of a workspace off screen go: each departure gets a number, and the timer of one releases the
//! windows only while it is still the workspace's last departure and the workspace has not come back.

use std::collections::HashMap;

/// The departures of a window's workspaces from the screen that have yet to come due.
#[derive(Debug, Default)]
pub struct Departures {
    last: HashMap<u64, u64>,
    count: u64,
}

impl Departures {
    /// Workspace `id` left the screen; the number of this departure, which its timer brings back.
    pub fn went(&mut self, id: u64) -> u64 {
        self.count += 1;
        self.last.insert(id, self.count);
        self.count
    }

    /// Workspace `id` shows again, so no timer of an earlier departure releases its windows.
    pub fn came_back(&mut self, id: u64) {
        self.last.remove(&id);
    }

    /// Whether the timer of departure `number` of workspace `id` releases its windows: only while it is the last one
    /// and the workspace is not `kept`, such as while it is selected; a due departure is done with.
    pub fn due(&mut self, id: u64, number: u64, kept: bool) -> bool {
        if kept || self.last.get(&id) != Some(&number) {
            return false;
        }
        self.last.remove(&id);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_departure_releases_the_windows() {
        let mut away = Departures::default();
        let first = away.went(7);
        let second = away.went(7);
        assert!(!away.due(7, first, false), "an earlier departure's timer");
        assert!(away.due(7, second, false));
        assert!(!away.due(7, second, false), "once");
    }

    #[test]
    fn coming_back_or_being_kept_holds_the_windows() {
        let mut away = Departures::default();
        let gone = away.went(3);
        away.came_back(3);
        assert!(!away.due(3, gone, false));
        let gone = away.went(3);
        assert!(!away.due(3, gone, true), "selected meanwhile");
        assert!(away.due(3, gone, false), "a kept departure stays the last one");
        let other = away.went(4);
        assert!(away.due(4, other, false), "each workspace counts on its own");
    }
}
