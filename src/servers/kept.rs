//! What an added server keeps for the user, its automations and accounts (E574, E575), as the settings' window asks for
//! it: every question goes to the server without the main thread waiting, and a sign-in runs in a terminal there.

use ide_accounts::wire::Call as Accounts;
use ide_automations::wire::Call as Automations;
use ide_core::explain::Explained;
use ide_ui_settings::model::kept::{Answer, Ask, Offers, Place};
use ide_wire::capability::{ACCOUNTS, AUTOMATIONS};
use ide_wire::{Call, Reply};
use objc2::MainThreadMarker;
use splat_i18n::tf;

use crate::app_host::AppHost;
use crate::server_workspaces::Failure;
use crate::window::AppContext;

/// What server `key` offers to keep; none while it is not connected.
pub(crate) fn offers(cx: &AppContext, key: &str) -> Option<Offers> {
    let client = cx.servers().client(key)?;
    Some(Offers {
        accounts: client.can(ACCOUNTS),
        automations: client.can(AUTOMATIONS),
    })
}

fn said(why: &impl std::fmt::Display) -> Explained {
    Explained(why.to_string())
}

/// What the server's reply says to `ask`.
fn answer(ask: &Ask, reply: Result<Reply, Failure>) -> Result<Answer, Explained> {
    let content = match reply {
        Ok(Reply::Answer(Some(content))) => content,
        Ok(other) => return Err(said(&Failure::unexpected(&other))),
        Err(why) => return Err(said(&why)),
    };
    let read = match ask {
        Ask::Accounts(Accounts::Add { .. }) => content.read().map(Answer::Added),
        Ask::Accounts(_) => content.read().map(Answer::Accounts),
        Ask::Automations(Automations::Output { .. }) => content.read().map(Answer::Run),
        Ask::Automations(_) => content.read().map(Answer::Automations),
    };
    read.map_err(|why| said(&why))
}

impl ide_ui_settings::KeptHost for AppHost {
    fn offers(&self, server: &str) -> Option<Offers> {
        offers(&self.context(), server)
    }

    fn places(&self, server: &str) -> Vec<Place> {
        let sections = self.context().servers().sections();
        let listed = sections.into_iter().find(|(key, _, _)| key == server);
        let entries = listed.map(|(_, _, entries)| entries).unwrap_or_default();
        (entries.into_iter())
            .map(|entry| Place {
                id: entry.id,
                name: entry.name,
            })
            .collect()
    }

    fn ask_kept(&self, server: &str, ask: Ask, then: Box<dyn FnOnce(Result<Answer, Explained>)>) {
        let call = match &ask {
            Ask::Accounts(call) => Call::addon(ACCOUNTS, call),
            Ask::Automations(call) => Call::addon(AUTOMATIONS, call),
        };
        match call {
            Ok(call) => {
                let answered = move |_: &_, reply| then(answer(&ask, reply));
                crate::server_workspaces::ask_on(&self.context(), Some(server.to_owned()), call, answered);
            }
            Err(why) => then(Err(said(&why))),
        }
    }

    fn sign_in_on(&self, server: &str, line: &str) {
        let cx = self.context();
        let Some(mtm) = MainThreadMarker::new() else { return };
        let (Some(target), Some(controller)) = (cx.servers().target(server), crate::window::frontmost_in(&cx, mtm))
        else {
            return;
        };
        cx.beyond().terminals.open_passing(
            &controller,
            &ide_core::home(),
            &tf("Anmeldung: {}", &[server]),
            target.terminal_line(line),
        );
        if let Some(window) = controller.window() {
            window.makeKeyAndOrderFront(None);
        }
    }
}
