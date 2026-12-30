//! What only a client with windows can carry out: the browser, showing something and changes through the language
//! servers. The client is looked for at every call, so an agent whose user opens or closes the app goes on with what is
//! there.

use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use ide_agent_core::language::Cancellation;
use ide_core::LockRepairing;
use ide_mcp::catalog::Group;
use ide_mcp::link::{Outcome, Reason};
use ide_mcp::wire::{ANSWERING, Carry, Errand};
use ide_thread::ThreadId;
use ide_wire::{Content, Event, capability};
use serde::de::DeserializeOwned;

use super::asking::{self, Agreed};
use super::calls::{Call, Project, Who};
use super::{REMEMBERED, allow, connectors, is_proven, permits, taken_back, words};
use crate::clients::Client;
use crate::hub::Hub;
use crate::tool_book::Carried;

/// How long a client may take beyond the user's answer to a question on the way, as a language server starts first.
const CARRYING: Duration = Duration::from_secs(3 * 60);
/// How much longer than the connection the server waits, which ends an unanswered question itself.
const BEYOND: Duration = Duration::from_secs(5);

/// Lists a call as carried out until this is dropped.
struct Carrying<'a> {
    hub: &'a Hub,
    id: String,
    over: Cancellation,
}

impl<'a> Carrying<'a> {
    fn begin(hub: &'a Hub, id: &str, agent: &str, cancel: &Cancellation) -> Carrying<'a> {
        let over = Cancellation::new();
        let ends = over.clone();
        cancel.on_cancel(move || ends.cancel());
        (hub.tool_server().carried.lock_repairing(CARRIED, |_| {})).push(Carried {
            id: id.to_owned(),
            agent: agent.to_owned(),
            over: over.clone(),
        });
        let id = id.to_owned();
        Carrying { hub, id, over }
    }
}

impl Drop for Carrying<'_> {
    fn drop(&mut self) {
        (self.hub.tool_server().carried.lock_repairing(CARRIED, |_| {})).retain(|carried| carried.id != self.id);
        self.over.cancel();
    }
}

const CARRIED: &str = "the calls a client carries out";

pub(super) fn needs_app(group: Group) -> bool {
    match group {
        Group::Show | Group::Code | Group::CodeChanges | Group::Browser | Group::Running => true,
        Group::Read | Group::Notify | Group::Agents | Group::Effects | Group::Connectors | Group::Mac => false,
    }
}

/// The client that carries something out in `project`: the one that has it open, else the newest with windows.
pub(super) fn app(hub: &Hub, project: &Project) -> Option<Arc<dyn Client>> {
    apps(hub, project).map(|(_, client)| client).next()
}

/// As [`app`], but surely the user's own.
pub(super) fn own_app(hub: &Hub, project: &Project) -> Option<Arc<dyn Client>> {
    let mut apps = apps(hub, project);
    apps.find(|(id, _)| is_proven(hub, *id)).map(|(_, client)| client)
}

/// Whether the client of connection `id` is there and can carry something out.
pub(super) fn is_app(hub: &Hub, id: u64) -> bool {
    hub.connected().get(id).is_some_and(|client| carries(&*client))
}

fn carries(client: &dyn Client) -> bool {
    client.has_windows() && client.can(capability::TOOLS) && client.can(capability::EVENTS)
}

fn apps(hub: &Hub, project: &Project) -> impl Iterator<Item = (u64, Arc<dyn Client>)> {
    let holds = project.client.and_then(|id| Some((id, hub.connected().get(id)?)));
    (holds.into_iter())
        .chain(hub.connected().with_windows_by_id())
        .filter(|(_, client)| carries(&**client))
}

/// Why a tool of `group` does nothing while no client is there, and what the agent does instead.
pub(super) fn missing(group: Group) -> Reason {
    let instead = match group {
        Group::Browser => "Go on without the browser and tell the user what you could not check.",
        Group::Code | Group::CodeChanges => {
            "Edit the files with your own tools meanwhile; `diagnostics`, `definition` and the other tools that only read code work without it."
        }
        Group::Running => "Run the tests with your own tools meanwhile.",
        _ => "Name the file and line in your answer instead.",
    };
    format!(
        "This needs the window of {}, which is not open now. {instead} It works again once the user opens it.",
        ide_product::NAME
    )
    .into()
}

/// Hears the client's answer, also that none comes any more once the client lets go of it.
struct Hearing(Sender<Option<Content>>);

impl Drop for Hearing {
    fn drop(&mut self) {
        // An answer that came before counts, and nobody waits any longer once the call is cancelled.
        let _ = self.0.send(None);
    }
}

/// Has `client` do `errand`, named `id`, and reads its answer; tells it when `cancel` takes the errand back.
pub(super) fn send<T: DeserializeOwned>(
    client: &dyn Client,
    errand: &Errand,
    id: &str,
    wait: Duration,
    cancel: &Cancellation,
) -> Result<T, Reason> {
    let asked = Content::of(errand).map_err(|error| error.to_string())?;
    let (tell, heard) = channel();
    let withdrawn = tell.clone();
    cancel.on_cancel(move || {
        // The answer may have come this moment.
        let _ = withdrawn.send(None);
    });
    let hearing = Hearing(tell);
    client.ask(
        capability::TOOLS,
        asked,
        wait,
        Box::new(move |answer| {
            // Nobody waits any longer once the call is cancelled.
            let _ = hearing.0.send(answer);
        }),
    );
    let answer: Option<Content> = heard.recv_timeout(wait + BEYOND).ok().flatten();
    if cancel.is_cancelled() {
        match Content::of(&Errand::Drop { id: id.to_owned() }) {
            Ok(event) => client.send_event(Event::Addon {
                addon: capability::TOOLS.to_owned(),
                event,
            }),
            Err(error) => ide_core::diag::report("taking an agent's call back", error),
        }
        return Err("Cancelled.".into());
    }
    let answer = answer.ok_or_else(|| {
        format!(
            "{} was closed meanwhile or did not answer, so this may not have happened.",
            ide_product::NAME
        )
    })?;
    answer.read().map_err(|error| Reason::from(error.to_string()))
}

pub(super) fn carry(hub: &Hub, call: &Call, who: &Who, project: &Project) -> Result<Outcome, Reason> {
    let app = app(hub, project).ok_or_else(|| missing(call.tool.group))?;
    {
        let mut callers = hub.tool_server().callers.lock_or_reset("the agents that call");
        callers.retain(|caller| caller.key != who.key);
        callers.push(who.clone());
        let over = callers.len().saturating_sub(REMEMBERED);
        callers.drain(..over);
    }
    let errand = Carry {
        id: ThreadId::new().to_string(),
        agent: who.key.clone(),
        tool: call.tool.name.to_owned(),
        arguments: call.arguments.clone(),
        project: project.folder.clone(),
        cwd: who.cwd.clone(),
    };
    let id = errand.id.clone();
    if call.tool.group == Group::Browser {
        connectors::strange(hub, who);
    }
    call.go_on()?;
    let _carrying = Carrying::begin(hub, &id, &who.key, &call.cancel);
    send(&*app, &Errand::Carry(errand), &id, ANSWERING + CARRYING, &call.cancel)
}

/// The agent `key`, as it last called.
fn caller(hub: &Hub, key: &str) -> Result<Who, Reason> {
    let callers = hub.tool_server().callers.lock_or_reset("the agents that call");
    let found = callers.iter().find(|caller| caller.key == key).cloned();
    found.ok_or_else(|| "This agent used nothing yet that needs the app.".into())
}

/// The end of the call `errand` of the agent `key`, while it runs.
fn running(hub: &Hub, key: &str, errand: &str) -> Option<Cancellation> {
    let carried = hub.tool_server().carried.lock_repairing(CARRIED, |_| {});
    let found = (carried.iter()).find(|carried| carried.id == errand && carried.agent == key);
    found.map(|carried| carried.over.clone())
}

/// Lets the browser of the agent `key` show pages of `origin`. The user is asked where nothing says so yet and
/// `errand`, the call the page belongs to, still runs; the question ends with it.
pub(super) fn site(hub: &Hub, key: &str, origin: &str, errand: Option<&str>) -> Result<(), Reason> {
    let book = hub.tool_server();
    let who = caller(hub, key)?;
    // Before the look, so that taking permits back in between counts.
    let since = taken_back(hub);
    let once = (key.to_owned(), origin.to_owned());
    let known = permits().allows_site(&who.home.folder, origin)
        || (book.sites.lock_or_reset("the sites agents may open")).contains(&once);
    if known {
        return Ok(());
    }
    let over = (errand.and_then(|errand| running(hub, key, errand))).ok_or("The user has not allowed this site.")?;
    let words = words::site(&who, origin);
    match asking::ask(hub, (&who, &who.home), "browser_open", words, &over)? {
        Agreed::Always => allow(hub, since, |permits| permits.allow_site(&who.home.folder, origin)),
        Agreed::Once => {
            let taken_back = book.taken_back.lock_repairing("what agents may do", |_| {});
            if *taken_back == since {
                let mut sites = book.sites.lock_or_reset("the sites agents may open");
                sites.push(once);
                let over = sites.len().saturating_sub(REMEMBERED);
                sites.drain(..over);
            }
        }
    }
    Ok(())
}

/// Lets the browser of the agent `key` give `files` to the page of `origin`, if the user agrees this time.
pub(super) fn upload(hub: &Hub, key: &str, origin: &str, files: &[String], errand: &str) -> Result<(), Reason> {
    let who = caller(hub, key)?;
    let over = running(hub, key, errand).ok_or("This call is over, so nothing was uploaded.")?;
    let words = words::upload(&who, origin, files)?;
    asking::ask(hub, (&who, &who.home), "browser_upload", words, &over)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use ide_server_common::clients::Heard;
    use ide_server_common::origin::Origin;
    use ide_wire::ClientInfo;

    use super::*;

    /// A client whose connection fails as it is asked, which lets go of who waits.
    struct Failing;

    impl Client for Failing {
        fn origin(&self) -> &Origin {
            &Origin::Local
        }
        fn info(&self) -> Option<ClientInfo> {
            None
        }
        fn has_windows(&self) -> bool {
            true
        }
        fn can(&self, _: &str) -> bool {
            true
        }
        fn send_event(&self, _: Event) {}
        fn ask(&self, _: &str, _: Content, _: Duration, _: Heard) {}
    }

    #[test]
    fn an_errand_that_could_not_be_sent_ends_at_once() {
        let errand = Errand::Drop { id: "1".into() };
        let long = Duration::from_secs(600);
        let since = std::time::Instant::now();
        let told = send::<bool>(&Failing, &errand, "1", long, &Cancellation::new());
        assert!(told.is_err_and(|why| why.to_string().contains("did not answer")));
        assert!(since.elapsed() < Duration::from_secs(60));
    }
}
