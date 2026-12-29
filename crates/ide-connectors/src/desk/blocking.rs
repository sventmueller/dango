//! The block list at work on the connections of a server.

use std::time::Duration;

use ide_net::Reaches;

use super::Desk;
use crate::wire::Held;

/// How long the place of the list may stay silent.
const SILENCE: Duration = Duration::from_secs(30);

impl Desk {
    /// Whether this build has a block list to look for.
    pub fn has_block_list(&self) -> bool {
        self.blocks.is_in_force()
    }

    /// Loads the block list where that is due, and ends the programs of what is off.
    pub fn look_for_blocks(&self) {
        if let Err(why) = (self.blocks).load(|| (self.dial)(Reaches::Public, SILENCE)) {
            ide_core::diag::report("loading the block list", why);
        }
        let off: Vec<String> = (self.list().connections.into_iter())
            .filter(|one| (one.hold.as_ref()).is_some_and(|hold| matches!(hold.kind, Held::Blocked | Held::All)))
            .map(|one| one.id)
            .collect();
        for id in off {
            self.programs.end(&id);
        }
    }
}
