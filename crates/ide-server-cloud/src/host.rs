//! What the iPhone's side of the server reaches of the server around it.

use std::path::Path;

use ide_ci::HostRule;
use ide_server_agents::agents::Agents;
use ide_server_common::clients::Clients;
use ide_server_factory::{OrderAnswer, OrderCall};
use ide_server_tabs::Tabs;
use ide_server_tabs::opening::{NotOpened, Opened};
use ide_server_tabs::place::Place;
use ide_server_tabs::workspace_list::Asker;
use ide_server_terminals::Terminals;
use ide_thread::actor::Actor;
use ide_wire::{NewWorkspace, Opening, Reply};

use crate::companion::Companion;

/// Leave to begin work, until it is dropped.
pub type Admitted = Box<dyn Send>;

/// What the iPhone's side of the server reaches of the rest of it.
pub trait Host: Send + Sync + 'static {
    /// What the server keeps for the iPhone.
    fn companion(&self) -> &Companion;

    fn tabs(&self) -> &Tabs;

    fn terminals(&self) -> &Terminals;

    fn agents(&self) -> &Agents;

    fn connected(&self) -> &Clients;

    /// Leave to begin work, `None` while a restart is decided.
    fn try_enter(&self) -> Option<Admitted>;

    /// Whether the user wants no notices now; what arises meanwhile is told after it.
    fn keeps_quiet(&self) -> bool {
        false
    }

    /// The user's CI host rules.
    fn ci_rules(&self) -> Vec<HostRule>;

    /// Opens a tab running `opening` in `place`, titled `title`, under the key of what asks for it and for whom, and
    /// starts it; a repeat of the same key gives the tab the first one opened.
    fn open_tab(
        &self,
        place: &Place,
        opening: Opening,
        title: Option<String>,
        keyed: (Option<String>, &Actor),
    ) -> Result<Opened, NotOpened>;

    /// Starts what the kept tab `tab` runs for `by`, where nothing runs.
    fn start_tab(&self, tab: &str, by: &Actor) -> Result<Opened, NotOpened>;

    /// Closes tab `tab` with what runs in it, on every device.
    fn close_tab(&self, tab: &str, by: &Actor) -> Reply;

    /// Puts a workspace on the server's list.
    fn create_workspace(&self, new: NewWorkspace, by: &Asker) -> Reply;

    /// Takes workspace `id` off the list, whose running work ends first where `stop` allows it.
    fn remove_workspace(&self, id: &str, stop: bool, by: &Asker) -> Reply;

    fn trust_workspace(&self, id: &str, trusted: bool, by: &Asker) -> Reply;

    /// The factory's answer to `call` about the orders of `root`; `None` where none runs for the folder. Blocks.
    fn orders(&self, root: &Path, call: OrderCall) -> Option<OrderAnswer>;

    /// Whether the server runs a Software Factory.
    fn runs_orders(&self) -> bool;

    /// Why the server runs no Software Factory, where it said so.
    fn orders_off(&self) -> Option<&'static str>;
}
