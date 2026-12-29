//! This server's way to the others: one thread for each, which tries again less and less often while it does not answer.

use std::sync::{Arc, Weak};
use std::time::Duration;

use ide_peering::wire::{Ask, Contact, NOT_ALLOWED, SharedState};
use ide_server_client::AskError;
use ide_wire::ClientKind;
use ide_wire::capability::SERVERS;
use ide_wire_net::dial::{self, Refusal as Closed};

use super::{account, credentials, give, note};
use crate::Client;
use crate::hub::Hub;

/// The first and the longest pause before another try.
const FIRST: Duration = Duration::from_secs(5);
const LONGEST: Duration = Duration::from_secs(15 * 60);
/// How often a connected server is asked how it stands.
const LOOK: Duration = Duration::from_secs(30);
/// How long it may take to answer, which its agents may have to do first.
const ASK: Duration = Duration::from_secs(30);

/// Follows every server of the directory that nobody follows yet.
pub(super) fn follow_all(hub: &Arc<Hub>) {
    if !hub.links().are_kept() {
        return;
    }
    let servers: Vec<String> = (hub.network().directory().all().iter())
        .map(|server| server.id.clone())
        .collect();
    for server in servers {
        if !hub.links().followed().insert(server.clone()) {
            continue;
        }
        let (weak, followed) = (Arc::downgrade(hub), server.clone());
        if let Err(unstarted) = ide_core::thread::detach("server-linked", move || follow(&weak, &followed)) {
            ide_core::diag::report("following another server", unstarted.error);
            hub.links().followed().remove(&server);
        }
    }
}

/// The pause after one of `pause` that brought nothing.
fn longer(pause: Duration) -> Duration {
    (pause * 2).min(LONGEST)
}

fn follow(hub: &Weak<Hub>, server: &str) {
    let mut pause = FIRST;
    while let Some(served) = hub.upgrade() {
        // Under the lock, so that a server connected again right now finds itself either followed or free to be.
        let mut followed = served.links().followed();
        if !(served.network().directory().all().iter()).any(|known| known.id == server) {
            followed.remove(server);
            return;
        }
        drop(followed);
        let heard = served.links().now();
        let links = Arc::clone(served.links());
        let reached = reach(&served, server);
        drop(served);
        if let Some(client) = reached {
            pause = FIRST;
            stay(hub, server, &client);
        }
        if links.rest(pause, heard) {
            pause = FIRST;
        } else {
            pause = longer(pause);
        }
    }
}

/// Notes how `server` stands, unless it was disconnected meanwhile.
fn stands(hub: &Hub, server: &str, contact: Contact) {
    // Asked under the lock, which disconnecting takes last.
    hub.links().see(|seen| {
        if hub.network().directory().get(server).is_some() {
            seen.entry(server.to_owned()).or_default().contact = contact;
        }
    });
}

fn reach(hub: &Hub, server: &str) -> Option<Client> {
    // One that lapsed has to be connected anew.
    hub.network().directory().get(server)?;
    let account = account(server);
    let opened = hub.network().reach_server(server, &credentials(hub, &account)?);
    let stream = match opened {
        Ok(stream) => stream,
        Err(error) => {
            let contact = match dial::refusal(&error) {
                Some(Closed::Unpaired | Closed::OtherCertificate) => Contact::Ended,
                Some(Closed::TooOld) => Contact::Outdated,
                _ => Contact::Away,
            };
            stands(hub, server, contact);
            return None;
        }
    };
    match Client::over(stream, ClientKind::Bridge, hub.version()) {
        Ok(client) => {
            stands(hub, server, Contact::Connected);
            Some(client)
        }
        Err(error) => {
            let contact = if error.is_of_another_version() {
                Contact::Outdated
            } else {
                Contact::Away
            };
            stands(hub, server, contact);
            None
        }
    }
}

/// Asks `server` again and again how it stands, as long as the connection lasts.
fn stay(hub: &Weak<Hub>, server: &str, client: &Client) {
    while client.is_open() {
        let answered = client.addon(SERVERS, &Ask::State { claim: None }, ASK);
        let Some(served) = hub.upgrade() else { return };
        let shown = match answered {
            Ok(Some(content)) => match content.read::<SharedState>() {
                Ok(state) => Some(Some(state)),
                Err(error) => {
                    ide_core::diag::report("reading how another server stands", error);
                    None
                }
            },
            Err(AskError::Refused(why)) if why.is(NOT_ALLOWED) => Some(None),
            Ok(None) | Err(_) => None,
        };
        if let Some(state) = shown {
            show(&served, server, state);
        }
        give::look(&served, server, client);
        if let Some(central) = served.links().central() {
            central.look(server, client);
        }
        let links = Arc::clone(served.links());
        let heard = links.now();
        drop(served);
        links.rest(LOOK, heard);
    }
    if let Some(served) = hub.upgrade() {
        stands(&served, server, Contact::Away);
        note(&served);
    }
}

/// Takes over what `server` showed, nothing where it allows no look any more.
fn show(hub: &Hub, server: &str, state: Option<SharedState>) {
    let mut differs = false;
    hub.links().see(|seen| {
        if hub.network().directory().get(server).is_none() {
            return;
        }
        let kept = seen.entry(server.to_owned()).or_default();
        let timeless = |state: &Option<SharedState>| state.clone().map(|state| SharedState { at: 0, ..state });
        differs = timeless(&kept.state) != timeless(&state);
        kept.state = state;
    });
    if differs {
        note(hub);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pauses_grow_up_to_a_quarter_of_an_hour() {
        let pauses: Vec<u64> = std::iter::successors(Some(FIRST), |pause| Some(longer(*pause)))
            .take(10)
            .map(|pause| pause.as_secs())
            .collect();
        assert_eq!(pauses, [5, 10, 20, 40, 80, 160, 320, 640, 900, 900]);
    }
}
