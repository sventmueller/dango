//! What runs in the server, for the parts of it that start and end work: its tabs, its terminals and its agent sessions.

use crate::agents::Agents;
use crate::tabs::Tabs;
use crate::terminals::Terminals;

pub(crate) struct Work {
    tabs: Tabs,
    terminals: Terminals,
    agents: Agents,
    /// The launch new agent threads start with in tests, in place of the agent installed on this machine.
    #[cfg(test)]
    stand_in: std::sync::Mutex<Option<ide_session::PortableLaunch>>,
}

impl Work {
    pub(crate) fn new(terminals: Terminals, agents: Agents) -> Work {
        Work {
            tabs: Tabs::default(),
            terminals,
            agents,
            #[cfg(test)]
            stand_in: std::sync::Mutex::default(),
        }
    }

    pub(crate) fn tabs(&self) -> &Tabs {
        &self.tabs
    }

    pub(crate) fn terminals(&self) -> &Terminals {
        &self.terminals
    }

    pub(crate) fn agents(&self) -> &Agents {
        &self.agents
    }

    /// Has new agent threads start `launch` in their folder.
    #[cfg(test)]
    pub(crate) fn use_stand_in(&self, launch: ide_session::PortableLaunch) {
        *ide_core::LockIgnoringPoison::lock_ignoring_poison(&self.stand_in) = Some(launch);
    }

    /// The launch of [`Self::use_stand_in`] moved to `folder`.
    #[cfg(test)]
    pub(crate) fn stand_in(&self, folder: &std::path::Path) -> Option<ide_session::PortableLaunch> {
        let mut launch = ide_core::LockIgnoringPoison::lock_ignoring_poison(&self.stand_in).clone()?;
        launch.folder = folder.to_path_buf();
        Some(launch)
    }
}
