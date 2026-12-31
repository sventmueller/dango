//! The central workspace of a paired server (docs/phase-43.md, E632). What it holds comes only over this connection,
//! which proved the server's certificate and this iPhone's key; iCloud never carries any of it (E649, E654).

use ide_central::wire::{Call as Asked, CentralOverview, Talk};
use ide_companion::deliver::Failure;
use serde::de::DeserializeOwned;
use splat_i18n::t;

use super::*;
use crate::hub_model::Answer;

/// The code of the refusal the app gives itself where a server has no central workspace for it.
const NO_HUB: &str = "no_central";

impl Connection {
    /// The server's answer to `call` about its central workspace.
    fn central<T: DeserializeOwned>(&mut self, call: &Asked) -> io::Result<T> {
        if !self.can.can(CENTRAL) {
            return Err(Refusal::coded(NO_HUB, no_hub()).into());
        }
        match self.exchange.ask(Call::addon(CENTRAL, call)?)? {
            Reply::Answer(Some(answer)) => answer.read().map_err(invalid),
            _ => Err(other_answer()),
        }
    }
}

fn no_hub() -> &'static str {
    t("Dieser Server ist zu alt für die Zentrale. Aktualisiere ihn.")
}

/// What `server` says of its central workspace: the conversation past the revision `since` and, where `overview` asks
/// for it, what waits there.
pub(crate) fn look(server: &Server, version: &str, since: Option<u64>, overview: bool) -> Answer {
    let looked = pool::with(server, version, |connection| {
        if !connection.can.can(CENTRAL) {
            return Ok(Answer::Lacks);
        }
        let overview = overview.then(|| connection.central::<Box<CentralOverview>>(&Asked::Overview {}));
        let overview = overview.transpose()?;
        if overview.as_ref().is_some_and(|overview| !overview.on) {
            return Ok(Answer::Off);
        }
        let talk: Talk = connection.central(&Asked::Talk { since })?;
        Ok(match talk.operator {
            Some(_) => Answer::On { overview, talk },
            None => Answer::Unset,
        })
    });
    looked.unwrap_or_else(|why| Answer::Silent(fit::words(&why)))
}

/// The answer of `server` to `call`, which only reads.
pub(crate) fn read<T: DeserializeOwned>(server: &Server, version: &str, call: &Asked) -> Result<T, Failure> {
    pool::with(server, version, |connection| connection.central(call)).map_err(|why| failure(&why))
}

/// Has `server` carry out `call`, which changes something. It goes on a connection of its own, as the server
/// may take a while to start an agent, and is never sent twice from here.
pub(crate) fn change<T: DeserializeOwned>(server: &Server, version: &str, call: &Asked) -> Result<T, Failure> {
    let changed = pool::alone(server, version, |connection| {
        connection.exchange.stream().set_read_timeout(Some(START))?;
        connection.central(call)
    });
    changed.map_err(|why| failure(&why))
}

/// Whether the server said no, which it would again, or nobody knows what became of the call.
fn failure(why: &io::Error) -> Failure {
    match Refusal::of_error(why) {
        Some(refused) if !refused.passing => Failure::Refused(refused.reason.clone()),
        _ => Failure::Lost(fit::words(why)),
    }
}

#[cfg(test)]
mod tests {
    use ide_wire_types::refusal::{BUSY, FAILED};

    use super::*;

    #[test]
    fn a_servers_no_is_final_and_its_silence_is_not() {
        let refused = |code: &str| failure(&Refusal::coded(code, "Nein.").into());
        assert_eq!(refused(FAILED), Failure::Refused("Nein.".into()));
        assert_eq!(refused(NO_HUB), Failure::Refused("Nein.".into()));
        assert!(matches!(refused(BUSY), Failure::Lost(_)));
        assert!(matches!(
            failure(&io::ErrorKind::TimedOut.into()),
            Failure::Lost(why) if !why.is_empty()
        ));
    }
}
