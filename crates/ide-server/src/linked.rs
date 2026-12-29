//! The other servers this one is connected with (docs/phase-44.md, E634–E636, E638). The user's own app introduces two
//! of them ([`answer`]); from then on each follows the other by itself ([`follow`]) and answers it in a conversation that
//! is no client of the hub ([`talk`]). What it gives this one to do goes through [`works`] and [`services`], what this
//! one gives it through [`give`], and the central workspace goes from one to the other through `crate::central`.

mod cards;
mod follow;
pub(crate) mod give;
mod services;
mod shared;
mod talk;
mod works;

pub(crate) use self::talk::not_allowed;

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use ide_central::holds_credentials;
use ide_core::atomic_write;
use ide_peering::rights;
use ide_peering::wire::{
    Call, Claim, Contact, Invitation, Known, NOT_YET, Project, Right, ServerGrant, Servers, SharedState,
};
use ide_server_net::{INVITED, Kept, keep, kept};
use ide_wire::capability::SERVERS;
use ide_wire::{Content, Refusal, refusal};
use ide_wire_net::{Credentials, Fingerprint, KeyPair, Secret};
use splat_i18n::{t, tf};

use crate::hub::Hub;
use crate::linked_book::{Invited, Seen};
use crate::net::devices;
use crate::origin::Origin;
use crate::tabs::Workspace;

pub(crate) use talk::accept;

/// How many invitations are open at once.
const MOST_INVITED: usize = 8;

/// Keeps the keys of the connected servers in `secrets` and what they show beside `folder`, and follows them from now on.
pub(crate) fn start(hub: &Arc<Hub>, folder: &Path, secrets: Arc<dyn ide_secrets::SecretStore>) {
    let file = folder.with_extension("json");
    let shown = atomic_write::read_json::<std::collections::BTreeMap<String, SharedState>>(&file)
        .inspect_err(|error| ide_core::diag::report("reading what other servers showed", error))
        .ok()
        .flatten()
        .unwrap_or_default();
    let shown = shown.into_iter().map(|(server, state)| {
        let seen = Seen {
            contact: Contact::Away,
            state: Some(state),
        };
        (server, seen)
    });
    hub.links().seen().extend(shown);
    drop(hub.links().file.set(file));
    drop(hub.links().secrets.set(secrets));
    works::start(hub, &beside(folder, "taken"));
    give::start(hub, &beside(folder, "given"));
    follow::follow_all(hub);
}

/// The file `name` beside those of the servers in `folder`.
fn beside(folder: &Path, name: &str) -> std::path::PathBuf {
    let stem = folder.file_name().unwrap_or_default().to_string_lossy();
    folder.with_file_name(format!("{stem}-{name}.json"))
}

/// Keeps them with secrets that no other program sees.
#[cfg(test)]
pub(crate) fn stand_in(hub: &Arc<Hub>, folder: &Path) {
    start(hub, folder, Arc::new(ide_secrets::Memory::default()));
}

/// The name under which the credentials for `server` are kept.
fn account(server: &str) -> String {
    format!("linked/{server}")
}

/// Whether client `client` may see and change which servers this one is connected with: the user's own app, which a Mac
/// tells by its signature and nothing elsewhere can.
pub(crate) fn may_manage(hub: &Hub, client: u64) -> bool {
    let Some(asker) = hub.connected().get(client) else {
        return false;
    };
    is_the_app(
        asker.origin(),
        crate::proven::is_proven(hub, client),
        cfg!(target_os = "macos"),
    ) && !crate::proven::is_below_an_agent(hub, client)
}

fn is_the_app(origin: &Origin, is_proven: bool, on_a_mac: bool) -> bool {
    origin.is_the_users() && (is_proven || (!on_a_mac && matches!(origin, Origin::Local)))
}

/// The projects another server may be allowed to see something of.
fn projects_of(hub: &Hub) -> Vec<Workspace> {
    let kept = hub.tabs().kept().workspaces.into_iter();
    kept.filter(|workspace| workspace.owned() && workspace.remote.is_none() && !holds_credentials(&workspace.folder))
        .collect()
}

/// The projects in which `server` has `right` at this moment.
fn granted(hub: &Hub, server: &str, right: &Right, claim: Option<&Claim>) -> Result<Vec<String>, Refusal> {
    let directory = hub.network().directory();
    let known = (directory.get(server)).ok_or_else(|| talk::not_allowed("the servers are not connected any more"))?;
    let projects = rights::projects(&known.allowed, (right, hub.links().grantable()), claim);
    Ok(projects.into_iter().map(str::to_owned).collect())
}

/// Whether `server` still has `right` in `project`.
fn still_may(hub: &Hub, server: &str, (right, claim): (&Right, Option<&Claim>), project: &str) -> bool {
    let granted = granted(hub, server, right, claim)
        .inspect_err(|why| ide_core::diag::report("looking what another server may do", &why.reason));
    granted.unwrap_or_default().iter().any(|allowed| allowed == project)
}

/// Whether the thread `id` does what another server gave, or took that over from one that did.
pub(crate) fn is_from_elsewhere(hub: &Hub, thread: &str) -> bool {
    hub.links().taken().is_some_and(|taken| taken.origin(thread).is_some())
}

/// What `server` is called here.
pub(crate) fn name_of(hub: &Hub, server: &str) -> String {
    let name = hub
        .network()
        .directory()
        .get(server)
        .map(|known| cards::plain(&known.name));
    name.filter(|name| !name.is_empty())
        .unwrap_or_else(|| server.chars().take(8).collect())
}

/// Carries out `call` of a client that [`may_manage`] let through.
pub(crate) fn answer(hub: &Arc<Hub>, call: Call) -> Result<Content, Refusal> {
    let answer = match call {
        // Carried out by `central`, which lies above the connections.
        Call::Central { .. } => return Err(not_allowed("not a call about the connections")),
        Call::List {} => Content::of(&list(hub)?),
        Call::Invite {} => Content::of(&invite(hub)?),
        Call::Link { own, server, allowed } => {
            link(hub, &own, &server, allowed)?;
            Content::of(&list(hub)?)
        }
        Call::Allow { server, allowed } => {
            allow(hub, &server, allowed)?;
            Content::of(&list(hub)?)
        }
        Call::Unlink { server } => {
            unlink(hub, &server)?;
            Content::of(&list(hub)?)
        }
    };
    answer.map_err(failed)
}

pub(crate) fn failed(error: impl std::fmt::Display) -> Refusal {
    Refusal::coded(refusal::FAILED, error.to_string())
}

fn own_id(hub: &Hub) -> Result<String, Refusal> {
    let (_, fingerprint) = hub.network().tls().map_err(failed)?;
    Ok(fingerprint.to_hex())
}

fn list(hub: &Hub) -> Result<Servers, Refusal> {
    let seen = hub.links().seen().clone();
    let known = (hub.network().directory().all().iter())
        .map(|server| {
            let shown = seen.get(&server.id).cloned().unwrap_or_default();
            Known {
                server: server.id.clone(),
                name: server.name.clone(),
                mac: server.mac,
                allowed: server.allowed.clone(),
                contact: if server.has_lapsed() {
                    Contact::Lapsed
                } else {
                    shown.contact
                },
                seen: server.seen,
                state: shown.state,
            }
        })
        .collect();
    let projects = projects_of(hub).into_iter().map(|project| Project {
        project: project.id,
        name: project.name,
    });
    Ok(Servers {
        server: own_id(hub)?,
        name: hub.companion().identity().name,
        mac: cfg!(target_os = "macos"),
        rights: hub.links().grantable().to_vec(),
        projects: projects.collect(),
        known,
    })
}

fn store(hub: &Hub) -> Result<&Arc<dyn ide_secrets::SecretStore>, Refusal> {
    (hub.links().secrets.get()).ok_or_else(|| crate::calls::no_addon(SERVERS))
}

fn invite(hub: &Hub) -> Result<Invitation, Refusal> {
    // A store that is shut would only say so once the other server has been told of the key.
    store(hub)?.get(&account("")).map_err(failed)?;
    let addresses = hub.network().await_server();
    if addresses.is_empty() {
        return Err(t(
            "Dieser Server ist im Tailnet nicht erreichbar. Starte dort Tailscale und erlaube den Zugang über das Netzwerk.",
        )
        .into());
    }
    let pair = KeyPair::new().map_err(failed)?;
    let public = pair.public().to_text();
    let mut invited = hub.links().invited();
    invited.retain(|invited| Instant::now() < invited.until);
    let excess = (invited.len() + 1).saturating_sub(MOST_INVITED);
    invited.drain(..excess);
    invited.push(Invited {
        pair,
        until: Instant::now() + INVITED,
    });
    Ok(Invitation {
        server: own_id(hub)?,
        name: hub.companion().identity().name,
        mac: cfg!(target_os = "macos"),
        public,
        addresses,
    })
}

/// Refuses what this version cannot grant beyond what was `kept`, and projects this server does not have.
fn check(hub: &Hub, allowed: &[ServerGrant], kept: &[ServerGrant]) -> Result<(), Refusal> {
    if rights::ungrantable(allowed, kept, hub.links().grantable()).is_some() {
        return Err(not_yet());
    }
    let projects = projects_of(hub);
    let is_known = |grant: &ServerGrant| {
        kept.iter().any(|kept| kept.project == grant.project) || projects.iter().any(|own| own.id == grant.project)
    };
    if allowed.iter().all(is_known) {
        Ok(())
    } else {
        Err(Refusal::coded(
            refusal::GONE,
            t("Dieses Projekt gibt es auf dem Server nicht mehr."),
        ))
    }
}

/// The refusal of a right that nobody can be given yet.
fn not_yet() -> Refusal {
    let why = t("Dieser Server kann das einem anderen Server noch nicht erlauben.");
    Refusal::coded(NOT_YET, why)
}

fn link(hub: &Arc<Hub>, own: &str, server: &Invitation, allowed: Vec<ServerGrant>) -> Result<(), Refusal> {
    let store = store(hub)?;
    if server.server == own_id(hub)? {
        return Err(t("Ein Server lässt sich nicht mit sich selbst verbinden.").into());
    }
    let malformed = |why: &str| Refusal::coded(refusal::MALFORMED, why);
    let fingerprint = Fingerprint::from_hex(&server.server).ok_or_else(|| malformed("not a fingerprint"))?;
    check(hub, &allowed, &[])?;
    let pair = {
        let mut invited = hub.links().invited();
        invited.retain(|invited| Instant::now() < invited.until);
        let place = invited
            .iter()
            .position(|invited| invited.pair.public().to_text() == own);
        place.map(|place| invited.remove(place).pair)
    };
    let name = account(&server.server);
    let Some(pair) = pair else {
        // The answer to the same call may have been lost.
        let is_done = hub.network().directory().get(&server.server).is_some()
            && kept(&**store, &name)
                .is_some_and(|kept| matches!(kept.key, Secret::Pair(pair) if pair.public().to_text() == own));
        return if is_done {
            Ok(())
        } else {
            Err(Refusal::coded(
                refusal::GONE,
                t("Die Einladung ist abgelaufen. Verbinde die Server noch einmal."),
            ))
        };
    };
    let credentials = Credentials::of_pair(pair, devices::now(), fingerprint);
    keep(&**store, &name, &credentials).map_err(failed)?;
    hub.links().seen().remove(&server.server);
    (hub.network().link(server, allowed)).map_err(failed)?;
    note(hub);
    follow::follow_all(hub);
    hub.links().wake();
    Ok(())
}

pub(crate) fn gone() -> Refusal {
    Refusal::coded(refusal::GONE, t("Die Server sind nicht mehr verbunden."))
}

fn allow(hub: &Hub, server: &str, allowed: Vec<ServerGrant>) -> Result<(), Refusal> {
    let kept = hub.network().directory().get(server).map(|known| known.allowed.clone());
    check(hub, &allowed, &kept.ok_or_else(gone)?)?;
    (hub.network().directory().allow(server, allowed)).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => gone(),
        _ => failed(error),
    })
}

/// Ends all with `server` first, so nothing that fails after that leaves a way open. Each step is tried whatever became
/// of the others, and the refusal tells what could not be finished.
fn unlink(hub: &Hub, server: &str) -> Result<(), Refusal> {
    let known = hub.network().unlink(server);
    hub.links().seen().remove(server);
    note(hub);
    let store = store(hub);
    let name = format!("{}{}", ide_server_net::ACCOUNT, account(server));
    let forgotten = store.as_ref().map(|store| store.delete(&name));
    hub.links().wake();
    let mut unfinished = works::part(hub, server);
    unfinished.extend(give::part(hub, server).err().map(|error| error.to_string()));
    if let Some(central) = hub.links().central() {
        unfinished.extend(central.part(server).err().map(|why| why.reason));
    }
    if let Some(Err(why)) = hub.connectors().desk().map(|desk| desk.take_from(server, None, None)) {
        unfinished.push(why);
    }
    if let Ok(Err(error)) = forgotten {
        unfinished.push(error.to_string());
    }
    let was_there = known.unwrap_or_else(|error| {
        unfinished.push(error.to_string());
        true
    });
    if !unfinished.is_empty() {
        let unfinished = unfinished.join(" ");
        ide_core::diag::report("disconnecting another server", &unfinished);
        return Err(failed(tf(
            "Die Server sind getrennt, aber nicht alles ließ sich abschließen: {}",
            &[&unfinished],
        )));
    }
    store?;
    if was_there { Ok(()) } else { Err(gone()) }
}

/// Writes down what the others showed, so its time is known after a restart.
fn note(hub: &Hub) {
    let Some(file) = hub.links().file.get() else { return };
    let seen = hub.links().seen();
    let shown: std::collections::BTreeMap<&String, &SharedState> = (seen.iter())
        .filter_map(|(server, seen)| Some((server, seen.state.as_ref()?)))
        .collect();
    let bytes = serde_json::to_vec(&shown).unwrap_or_default();
    if let Err(error) = atomic_write::write_private(file, &bytes) {
        ide_core::diag::report("keeping what other servers showed", error);
    }
}

fn credentials<'a>(hub: &'a Hub, account: &'a str) -> Option<Kept<'a>> {
    Some(Kept::new(&**hub.links().secrets.get()?, account))
}

#[cfg(test)]
mod tests;
