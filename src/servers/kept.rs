//! The accounts an added server keeps for the user (E575), as the settings' window asks for them: every question goes
//! to the server without the main thread waiting, and a sign-in runs in a terminal there.

use ide_accounts::wire::Call as Accounts;
use ide_core::explain::Explained;
use ide_ui_settings::model::kept::Answer;
use ide_wire::capability::ACCOUNTS;
use ide_wire::{Call, Reply};
use objc2::MainThreadMarker;
use splat_i18n::tf;

use crate::app_host::AppHost;
use crate::server_workspaces::Failure;
use crate::window::AppContext;

/// Whether server `key` keeps accounts; not known while it is not connected.
pub(crate) fn has_accounts(cx: &AppContext, key: &str) -> bool {
    cx.servers().client(key).is_some_and(|client| client.can(ACCOUNTS))
}

fn said(why: &impl std::fmt::Display) -> Explained {
    Explained(why.to_string())
}

/// What the server's reply says to a call; `adds` where it asked for a sign-in.
fn answer(adds: bool, reply: Result<Reply, Failure>) -> Result<Answer, Explained> {
    let content = match reply {
        Ok(Reply::Answer(Some(content))) => content,
        Ok(other) => return Err(said(&Failure::unexpected(&other))),
        Err(why) => return Err(said(&why)),
    };
    let read = if adds {
        content.read().map(Answer::Added)
    } else {
        content.read().map(Answer::Accounts)
    };
    read.map_err(|why| said(&why))
}

impl ide_ui_settings::KeptHost for AppHost {
    fn has_accounts(&self, server: &str) -> bool {
        has_accounts(&self.context(), server)
    }

    fn ask_kept(&self, server: &str, ask: Accounts, then: Box<dyn FnOnce(Result<Answer, Explained>)>) {
        let adds = matches!(ask, Accounts::Add { .. });
        match Call::addon(ACCOUNTS, &ask) {
            Ok(call) => {
                let answered = move |_: &_, reply| then(answer(adds, reply));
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
