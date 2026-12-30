//! The server as a tool server for coding agents (docs/phase-40.md): it listens for what the program `ide-mcp` hands
//! on, gives the agents of its sessions the program as they start, and carries their calls out.
//!
//! 1. `listening` takes the connections, has `identity` prove whose they are and gives each call a thread of its own;
//! 2. `calls` finds out who calls on what and has the user asked (`asking`) before the call runs;
//! 3. `reading` with `past`, `threads`, `telling` and `effects` with `terminals` and `automations` carry out what the
//!    server can by itself;
//! 4. `code` asks the language servers, those of the app that has the project open or the server's own;
//! 5. `mac` has other apps of the user's Mac used;
//! 6. `errand` hands the rest to a client with windows, or tells the agent at once that none is there.

mod asking;
mod automations;
mod calls;
mod code;
mod connectors;
mod effects;
mod errand;
pub(crate) mod for_central;
mod identity;
mod listening;
mod mac;
mod order_services;
mod past;
mod reading;
mod servers;
mod telling;
mod terminals;
mod threads;
mod words;

use std::sync::Arc;
use std::sync::atomic::Ordering;

use ide_core::LockRepairing;
use ide_core::settings::Settings;
use ide_mcp::place::Place;
use ide_mcp::policy::Permits;
use ide_mcp::settings::PERMITS;
use ide_mcp::wire::Call;
use ide_wire::{Content, Refusal};

use crate::hub::Hub;

pub(crate) use crate::own_app::reaches_central;
pub(crate) use crate::proven::is_proven;
pub(crate) use identity::app_came;

use crate::tool_book::offered;
pub use crate::tool_book::{COMMAND, folder};

/// How many agents are remembered with what the user allowed them once.
const REMEMBERED: usize = 64;

/// Has `hub` listen for agents from now on. `alone` is a server without an app, whose own program the agents start.
pub fn start(hub: &Arc<Hub>, alone: bool) {
    if alone {
        let place = Place {
            offered: offered(&Settings::load_user()),
            ..Place::default()
        };
        if let Err(error) = std::fs::create_dir_all(folder()).and_then(|()| place.write(&folder())) {
            ide_core::diag::report("writing the tool server's place", error);
        }
    }
    code::start(hub, alone);
    hub.tool_server().listens.store(true, Ordering::Release);
    listening::start(hub);
}

/// Serves the agent at the standard input and output, as `ide-server mcp` with `args` after it does.
pub fn serve_agent(args: &[String]) -> std::io::Result<()> {
    ide_mcp::program::serve(args, &folder())
}

/// Answers `call` of the client with windows of connection `client`.
pub(crate) fn answer(hub: &Arc<Hub>, client: u64, call: Call) -> Result<Content, Refusal> {
    match call {
        Call::Site {
            agent,
            origin,
            errand,
            asks,
        } => {
            let errand = asks.then_some(errand.as_str());
            errand::site(hub, &agent, &origin, errand).map_err(|why| Refusal::from(String::from(why)))?;
        }
        Call::Upload {
            agent,
            origin,
            files,
            errand,
        } => errand::upload(hub, &agent, &origin, &files, &errand).map_err(|why| Refusal::from(String::from(why)))?,
        Call::LanguageServers { folder, runs } => code::of_app(hub, client, &folder, runs),
        Call::Forget {} => forget(hub, client).map_err(|error| Refusal::from(error.to_string()))?,
    }
    Content::of(&true).map_err(|error| Refusal::from(error.to_string()))
}

fn permits() -> Permits {
    ide_mcp::settings::permits().get(&PERMITS)
}

/// How often the user took back what agents may do, for [`allow`].
fn taken_back(hub: &Hub) -> u64 {
    *(hub.tool_server().taken_back).lock_repairing("what agents may do", |_| {})
}

/// Keeps what the user allowed for good, unless all of it was taken back since `asked`, when the question went out.
fn allow(hub: &Hub, asked: u64, change: impl FnOnce(&mut Permits)) {
    let taken_back = (hub.tool_server().taken_back).lock_repairing("what agents may do", |_| {});
    if *taken_back != asked {
        return;
    }
    let mut state = ide_mcp::settings::permits();
    let mut permits = state.get(&PERMITS);
    change(&mut permits);
    if let Err(error) = state.set(&PERMITS, &permits) {
        ide_core::diag::report("keeping what agents may do", error);
    }
}

/// Takes back what agents may do; on the user's Mac only where the user's own app asks, as for every change there.
fn forget(hub: &Hub, client: u64) -> std::io::Result<()> {
    let book = hub.tool_server();
    let mut taken_back = book.taken_back.lock_repairing("what agents may do", |_| {});
    *taken_back += 1;
    book.sites.lock_or_reset("the sites agents may open").clear();
    ide_mcp::settings::permits().set(&PERMITS, &Permits::default())?;
    if crate::central::reaches(hub, client) {
        let done = hub.mac_control().forget_all();
        done.map_err(|why| std::io::Error::other(ide_core::explain::Explain::explain(&why)))?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests;
