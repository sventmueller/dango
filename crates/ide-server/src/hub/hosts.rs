//! What each part of the server reaches of the others through the hub.

use std::path::Path;
use std::sync::Weak;
use std::time::SystemTime;

use ide_agent_host::notify::{Notice, Notifier};
use ide_ci::HostRule;
use ide_core::explain::Explained;
use ide_server_cloud::host::Admitted;
use ide_session::Prompt;
use ide_session::accounts::{Chosen, Harness};
use ide_thread::Thread;
use ide_thread::actor::Actor;
use ide_wire::{NewWorkspace, Opening, Reply};

use super::Hub;
use crate::agents::{self, Agents};
use crate::calls::WorkspaceCall;
use crate::clients::Clients;
use crate::cloud::companion::Companion;
use crate::cloud::{self, prompt_lines};
use crate::factory::{OrderAnswer, OrderCall};
use crate::tabs::Tabs;
use crate::tabs::opening::{NotOpened, Opened};
use crate::tabs::place::Place;
use crate::tabs::workspace_list::Asker;
use crate::terminals::{self, Terminals};
use crate::{tab_calls, workspaces};

/// Posts notices as the sessions of the hub post theirs.
pub(super) struct ThroughHub(pub(super) Weak<Hub>);

impl Notifier for ThroughHub {
    fn post(&self, notice: &Notice) {
        if let Some(hub) = self.0.upgrade() {
            hub.agents().post_notice(notice);
        }
    }
}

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
        match tab_calls::start(self.work(), tab, None, by) {
            Ok(opened) => Ok(opened.session),
            Err(why) => Err(Explained(why.reason().to_owned())),
        }
    }

    fn prompt_goes(&self, key: &str, session: u64, print: &str, thread: &Thread) {
        self.companion().prompted().note(key, session, print, thread);
    }

    fn prompt_waits(&self, key: &str, prompt: &Prompt) {
        self.links().note_waiting(key);
        prompt_lines::note_waiting(self.companion().once(), key, prompt);
    }

    fn tools(&self, thread: &ide_thread::ThreadId, folder: &Path) -> Option<ide_session::ToolServer> {
        let mut tools = crate::tool_book::for_thread(self.tool_server(), self.tabs(), thread, folder)?;
        tools.known =
            crate::known_services::to_thread(self.tool_server(), self.connectors(), self.tabs(), (thread, folder));
        Some(tools)
    }

    fn begins(&self, thread: &ide_thread::ThreadId, resumes: Option<&str>) {
        // A conversation may go on in a thread with a new name.
        let earlier = resumes.and_then(|conversation| {
            let index = ide_thread::ThreadIndex::open(&ide_thread::ThreadIndex::default_dir());
            index.of_session(conversation).map(|entry| entry.id.to_string())
        });
        if let Some(earlier) = &earlier {
            self.links().pass(earlier, thread.as_str());
        }
        let Some(desk) = self.connectors().desk() else { return };
        (desk.threads()).begin(thread.as_str(), resumes.is_some(), earlier.as_deref());
    }

    fn proof(&self, thread: &str) -> Option<(String, String)> {
        let secret = self.tool_server().proofs.issue(thread)?;
        Some((ide_mcp::PROOF_VAR.to_owned(), secret))
    }

    fn account(&self, harness: Harness) -> Option<Chosen> {
        self.accounts().chosen(harness)
    }

    fn limit_reached(&self, harness: Harness, id: &str, resets: Option<SystemTime>) -> Option<String> {
        self.accounts().limit_reached(harness, id, resets)
    }
}

impl cloud::Host for Hub {
    fn companion(&self) -> &Companion {
        Hub::companion(self)
    }

    fn tabs(&self) -> &Tabs {
        Hub::tabs(self)
    }

    fn terminals(&self) -> &Terminals {
        Hub::terminals(self)
    }

    fn agents(&self) -> &Agents {
        Hub::agents(self)
    }

    fn connected(&self) -> &Clients {
        Hub::connected(self)
    }

    fn try_enter(&self) -> Option<Admitted> {
        Some(Box::new(self.gate.try_enter()?))
    }

    fn keeps_quiet(&self) -> bool {
        self.central().is_quiet()
    }

    fn ci_rules(&self) -> Vec<HostRule> {
        self.ci_hosts().rules()
    }

    fn open_tab(
        &self,
        place: &Place,
        opening: Opening,
        title: Option<String>,
        keyed: (Option<String>, &Actor),
    ) -> Result<Opened, NotOpened> {
        tab_calls::open_in(self.work(), place, opening, (title, None), keyed)
    }

    fn start_tab(&self, tab: &str, by: &Actor) -> Result<Opened, NotOpened> {
        tab_calls::start(self.work(), tab, None, by)
    }

    fn close_tab(&self, tab: &str, by: &Actor) -> Reply {
        tab_calls::close(self.work(), tab, by)
    }

    fn create_workspace(&self, new: NewWorkspace, by: &Asker) -> Reply {
        workspaces::answer(self.work(), self.factory(), WorkspaceCall::Create(new), by)
    }

    fn remove_workspace(&self, id: &str, stop: bool, by: &Asker) -> Reply {
        let call = WorkspaceCall::Remove {
            id: id.to_owned(),
            stop,
        };
        workspaces::answer(self.work(), self.factory(), call, by)
    }

    fn trust_workspace(&self, id: &str, trusted: bool, by: &Asker) -> Reply {
        let call = WorkspaceCall::Trust {
            id: id.to_owned(),
            trusted,
        };
        workspaces::answer(self.work(), self.factory(), call, by)
    }

    fn orders(&self, root: &Path, call: OrderCall) -> Option<OrderAnswer> {
        self.factory().orders(root, call)
    }

    fn runs_orders(&self) -> bool {
        self.factory().is_installed()
    }

    fn orders_off(&self) -> Option<&'static str> {
        self.factory().off_why()
    }
}
