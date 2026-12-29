//! What this server has the others do (E638): work under an id that is written down before it goes out, looks at how it
//! stands, and the services connected there. What went out without an answer is unclear until the other server tells
//! what became of the id, and is never sent again.

use std::fmt;
use std::path::Path;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use ide_peering::sent::{Entry, Sent, State};
use ide_peering::wire::{Ask, Claim, Contact, Errand, Offers, Served, Services, Standing};
use ide_server_client::AskError;
use ide_thread::ThreadId;
use ide_wire::capability::SERVERS;
use ide_wire::{ClientKind, Content, Refusal, refusal};
use serde::de::DeserializeOwned;
use splat_i18n::{t, tf};

use super::{account, credentials, name_of};
use crate::Client;
use crate::hub::Hub;
use crate::linked_book::Key;
use crate::net::devices::now;

/// How long another server may take to answer what it need not ask its user about.
const ASK: Duration = Duration::from_secs(60);
/// How long the use of a connector there may take, which its user may have to allow first.
const USE: Duration = Duration::from_secs(60 * 60);
/// How often a waiting use looks whether its agent still wants it.
const LOOK: Duration = Duration::from_millis(250);

/// Why another server did nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NotGiven {
    /// This server is connected with none of that id.
    Unknown,
    /// It sleeps or cannot be reached, so nothing was sent.
    Away(String),
    /// It is of a version that does not take this.
    Outdated(String),
    Refused {
        server: String,
        why: Refusal,
    },
    /// It went out, and nobody knows what became of it.
    Unclear(String),
    /// It could not be written down, so nothing was sent.
    Unkept,
    Cancelled,
}

impl fmt::Display for NotGiven {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let said = match self {
            NotGiven::Unknown => t("Die Server sind nicht mehr verbunden.").to_owned(),
            NotGiven::Away(server) => tf(
                "{} ist nicht erreichbar, vielleicht schläft er. Es wurde nichts gesendet und es wartet dort auch nichts.",
                &[server],
            ),
            NotGiven::Outdated(server) => tf("{} braucht dafür eine neuere Version.", &[server]),
            NotGiven::Refused { server, why } => tf("{} hat abgelehnt: {}", &[server, &why.reason]),
            NotGiven::Unclear(server) => tf("Ob das bei {} angekommen ist, ist ungeklärt.", &[server]),
            NotGiven::Unkept => t("Der Server konnte das nicht festhalten, darum wurde nichts gesendet.").to_owned(),
            NotGiven::Cancelled => t("Abgebrochen.").to_owned(),
        };
        f.write_str(&said)
    }
}

impl NotGiven {
    /// The same for an agent.
    pub(crate) fn told(&self) -> String {
        match self {
            NotGiven::Unknown => "There is no connected server with this id; list them with `servers`.".to_owned(),
            NotGiven::Away(server) => format!(
                "{server} cannot be reached now; it may sleep. Nothing was sent, and nothing waits there. Tell the user \
                 instead of trying again and again."
            ),
            NotGiven::Outdated(server) => format!("{server} has to be updated before it can do this."),
            NotGiven::Refused { server, why } => format!("{server} refused: {}", why.reason),
            NotGiven::Unclear(server) => format!(
                "It was sent to {server}, but nobody knows whether it was carried out. Do not repeat it; ask the user."
            ),
            NotGiven::Unkept => "This server could not write it down, so nothing was sent.".to_owned(),
            NotGiven::Cancelled => "Cancelled.".to_owned(),
        }
    }
}

/// Who has another server do something.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Giver<'a> {
    /// The id of the thread or automation.
    pub(crate) key: &'a str,
    pub(crate) name: &'a str,
    /// Whether nobody is there who could answer a question.
    pub(crate) is_automation: bool,
}

impl Giver<'_> {
    fn claim(self) -> Claim {
        Claim {
            by: self.name.to_owned(),
            automation: self.is_automation,
            from: None,
        }
    }
}

/// Another server as an agent hears of it.
pub(crate) struct Other {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) is_connected: bool,
}

pub(super) fn start(hub: &Hub, file: &Path) {
    match Sent::open(file.to_owned()) {
        Ok(sent) => drop(hub.links().sent.set(std::sync::Mutex::new(sent))),
        Err(error) => ide_core::diag::report("reading the work given to other servers", error),
    }
}

pub(super) fn part(hub: &Hub, server: &str) -> std::io::Result<()> {
    hub.links().sent().map_or(Ok(()), |mut sent| sent.part(server))
}

pub(crate) fn others(hub: &Hub) -> Vec<Other> {
    let seen = hub.links().seen().clone();
    let known = hub.network().directory().all().to_vec();
    (known.into_iter())
        .map(|server| Other {
            is_connected: seen
                .get(&server.id)
                .is_some_and(|seen| seen.contact == Contact::Connected),
            name: super::cards::plain(&server.name),
            id: server.id,
        })
        .collect()
}

pub(crate) struct Reached {
    client: Client,
    name: String,
    /// Ends the conversation, also while an answer is waited for.
    stream: std::os::unix::net::UnixStream,
}

pub(crate) fn reach(hub: &Hub, server: &str) -> Result<Reached, NotGiven> {
    if hub.network().directory().get(server).is_none() {
        return Err(NotGiven::Unknown);
    }
    let name = name_of(hub, server);
    let away = |why: &dyn fmt::Display| {
        ide_core::diag::report("reaching another server", why);
        NotGiven::Away(name.clone())
    };
    let account = account(server);
    let credentials = credentials(hub, &account).ok_or(NotGiven::Unknown)?;
    let opened = hub.network().reach_server(server, &credentials);
    let stream = opened.map_err(|error| away(&error))?;
    let ends = stream.try_clone().map_err(|error| away(&error))?;
    match Client::over(stream, ClientKind::Bridge, hub.version()) {
        Ok(client) => Ok(Reached {
            client,
            name,
            stream: ends,
        }),
        Err(error) if error.is_of_another_version() => Err(NotGiven::Outdated(name)),
        Err(error) => Err(away(&error)),
    }
}

impl Reached {
    fn failed(&self, error: AskError) -> NotGiven {
        let server = self.name.clone();
        match error {
            AskError::NotSent => NotGiven::Away(server),
            AskError::Refused(why) if why.is(refusal::UNCLEAR) => NotGiven::Unclear(server),
            AskError::Refused(why) => NotGiven::Refused { server, why },
            AskError::Unsupported(_) => NotGiven::Outdated(server),
            AskError::Closed | AskError::Expired | AskError::Unreadable(_) => NotGiven::Unclear(server),
        }
    }

    fn read<T: DeserializeOwned>(&self, answer: Result<Option<Content>, AskError>) -> Result<T, NotGiven> {
        let content = answer.map_err(|error| self.failed(error))?;
        let read = content.and_then(|content| {
            (content.read())
                .inspect_err(|why| ide_core::diag::report("reading another server's answer", why))
                .ok()
        });
        read.ok_or_else(|| NotGiven::Unclear(self.name.clone()))
    }

    pub(crate) fn ask<T: DeserializeOwned>(&self, ask: &Ask) -> Result<T, NotGiven> {
        self.read(self.client.addon(SERVERS, ask, ASK))
    }
}

/// What `server` lets this one do.
pub(crate) fn offers(hub: &Hub, server: &str) -> Result<Offers, NotGiven> {
    reach(hub, server)?.ask(&Ask::Offers { claim: None })
}

/// Has `server` do `errand`; the id it is known by at both, and how far it came.
pub(crate) fn work(hub: &Hub, server: &str, by: Giver<'_>, errand: Errand) -> Result<Entry, NotGiven> {
    let reached = reach(hub, server)?;
    let entry = Entry {
        server: server.to_owned(),
        id: ThreadId::new().to_string(),
        at: now(),
        by: by.key.to_owned(),
        errand: errand.clone(),
        state: State::Unclear,
    };
    let id = entry.id.clone();
    // A look at it before it arrived would have the other server refuse it.
    let _hand = hub.links().take_in_hand(&on_its_way(&id));
    let kept = hub.links().sent().map(|mut sent| sent.begin(entry.clone()));
    match kept {
        Some(Ok(())) => {}
        Some(Err(error)) => {
            ide_core::diag::report("keeping the work for another server", error);
            return Err(NotGiven::Unkept);
        }
        None => return Err(NotGiven::Unkept),
    }
    let ask = Ask::Work {
        claim: Some(by.claim()),
        id: id.clone(),
        errand,
    };
    match reached.ask::<Standing>(&ask) {
        Ok(standing) => heard(hub, (server, &id), &standing),
        Err(NotGiven::Unclear(_)) => {
            ide_core::diag::report("giving work to another server", "nobody knows yet whether it arrived");
        }
        Err(why) => {
            learn(hub, |sent| sent.became(&id, State::NotSent));
            return Err(why);
        }
    }
    let kept = hub.links().sent().and_then(|sent| sent.get(&id).cloned());
    Ok(kept.unwrap_or(entry))
}

/// Work that goes out right now; no server has an empty id.
fn on_its_way(id: &str) -> Key {
    (String::new(), id.to_owned())
}

fn learn(hub: &Hub, change: impl FnOnce(&mut Sent) -> std::io::Result<()>) {
    if let Some(Err(error)) = hub.links().sent().map(|mut sent| change(&mut sent)) {
        ide_core::diag::report("keeping how work at another server stands", error);
    }
}

/// Takes in what `server` answered when it was asked about the work `id`.
fn heard(hub: &Hub, (server, id): (&str, &str), standing: &Standing) {
    learn(hub, |sent| {
        if !sent.told((server, id), standing)? {
            let why = format!("the server {server} was asked about the work {id} and told of another");
            ide_core::diag::report("asking how work at another server stands", why);
        }
        Ok(())
    });
}

/// Asks `server` over `client` how each open piece of work stands.
pub(super) fn look(hub: &Hub, server: &str, client: &Client) {
    let open = hub.links().sent().map(|sent| sent.open_at(server)).unwrap_or_default();
    for id in open.into_iter().filter(|id| !hub.links().is_in_hand(&on_its_way(id))) {
        let answer = client.addon(SERVERS, &Ask::Look { id: id.clone() }, ASK);
        let content = match answer {
            Ok(Some(content)) => content,
            Ok(None) => return,
            Err(error) => return ide_core::diag::report("asking how work at another server stands", error),
        };
        match content.read::<Standing>() {
            Ok(standing) => heard(hub, (server, &id), &standing),
            Err(error) => ide_core::diag::report("reading how work at another server stands", error),
        }
    }
}

/// The work `id` as this server knows it, after another look where it is still open and the other server is there.
pub(crate) fn given(hub: &Hub, id: &str) -> Option<Entry> {
    let find = || hub.links().sent()?.get(id).cloned();
    let entry = find()?;
    if entry.state.is_over() {
        return Some(entry);
    }
    match reach(hub, &entry.server) {
        Ok(reached) => look(hub, &entry.server, &reached.client),
        Err(why) => ide_core::diag::report("asking how work at another server stands", why.told()),
    }
    find()
}

/// The last work of the giver `key`.
pub(crate) fn last_of(hub: &Hub, key: &str) -> Option<Entry> {
    hub.links().sent()?.last_of(key).cloned()
}

/// What an agent looks for among the services of a project of another server.
pub(crate) fn services(
    hub: &Hub,
    (server, project): (&str, &str),
    by: Giver<'_>,
    (query, connection): (&str, Option<&str>),
) -> Result<Services, NotGiven> {
    reach(hub, server)?.ask(&Ask::Services {
        claim: Some(by.claim()),
        project: project.to_owned(),
        query: query.to_owned(),
        connection: connection.map(str::to_owned),
    })
}

/// Has `server` use a connector, for as long as `is_wanted`.
pub(crate) fn connector(
    hub: &Hub,
    (server, project): (&str, &str),
    by: Giver<'_>,
    (connection, action, arguments): (&str, &str, serde_json::Value),
    is_wanted: &dyn Fn() -> bool,
) -> Result<Served, NotGiven> {
    let reached = reach(hub, server)?;
    let ask = Ask::Connector {
        claim: Some(by.claim()),
        project: project.to_owned(),
        connection: connection.to_owned(),
        action: action.to_owned(),
        arguments,
    };
    std::thread::scope(|scope| {
        let (tell, heard) = channel();
        let client = &reached.client;
        // The receiver outlives the thread.
        scope.spawn(move || drop(tell.send(client.addon(SERVERS, &ask, USE))));
        loop {
            match heard.recv_timeout(LOOK) {
                Ok(answer) => return reached.read(answer),
                Err(RecvTimeoutError::Timeout) if is_wanted() => {}
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                    if let Err(error) = reached.stream.shutdown(std::net::Shutdown::Both) {
                        ide_core::diag::report("leaving another server", error);
                    }
                    return Err(NotGiven::Cancelled);
                }
            }
        }
    })
}
