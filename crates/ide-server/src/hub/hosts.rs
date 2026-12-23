//! What each part of the server reaches of the others through the hub.

use ide_core::explain::Explained;
use ide_session::Prompt;
use ide_thread::Thread;
use ide_thread::actor::Actor;

use super::Hub;
use crate::agents::{self, Agents};
use crate::ci_hosts::CiHosts;
use crate::clients::Clients;
use crate::cloud::companion::Companion;
use crate::cloud::{self, prompt_lines};
use crate::factory::Slot;
use crate::restart_gate::Admitted;
use crate::tabs::Tabs;
use crate::terminals::{self, Terminals};
use crate::work::Work;

impl terminals::Host for Hub {
    fn terminals(&self) -> &Terminals {
        Hub::terminals(self)
    }

    fn tabs(&self) -> &Tabs {
        Hub::tabs(self)
    }

    fn connected(&self) -> &Clients {
        Hub::connected(self)
    }
}

impl agents::Host for Hub {
    fn tabs(&self) -> &Tabs {
        Hub::tabs(self)
    }

    fn connected(&self) -> &Clients {
        Hub::connected(self)
    }

    fn agents(&self) -> &Agents {
        Hub::agents(self)
    }

    fn start_tab(&self, tab: &str, by: &Actor) -> Result<Option<u64>, Explained> {
        match crate::tab_calls::start(self.work(), tab, None, by) {
            Ok(opened) => Ok(opened.session),
            Err(why) => Err(Explained(why.reason().to_owned())),
        }
    }

    fn prompt_goes(&self, key: &str, session: u64, print: &str, thread: &Thread) {
        self.companion().prompted().note(key, session, print, thread);
    }

    fn prompt_waits(&self, key: &str, prompt: &Prompt) {
        prompt_lines::note_waiting(self.companion().once(), key, prompt);
    }
}

impl cloud::Host for Hub {
    fn work(&self) -> &Work {
        Hub::work(self)
    }

    fn companion(&self) -> &Companion {
        Hub::companion(self)
    }

    fn factory(&self) -> &Slot {
        Hub::factory(self)
    }

    fn ci_hosts(&self) -> &CiHosts {
        Hub::ci_hosts(self)
    }

    fn connected(&self) -> &Clients {
        Hub::connected(self)
    }

    fn try_enter(&self) -> Option<Admitted> {
        self.gate.try_enter()
    }
}
