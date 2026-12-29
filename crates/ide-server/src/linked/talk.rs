//! The conversation of a server that came in. It is no client of the hub, so no event, question or terminal reaches it,
//! and it takes nothing but the handshake, a ping and [`Ask`]: a call that joins the protocol is refused here until
//! somebody lets it through.

use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use ide_core::{Cancel, LockRepairing};
use ide_peering::wire::{Ask, CentralClaim, Contact, NOT_ALLOWED};
use ide_process::framing;
use ide_server_common::seats::Seat;
use ide_wire::capability::SERVERS;
use ide_wire::{Call, Capabilities, Content, Incoming, Message, Refusal, Reply, Welcome, negotiate, refusal};

use super::services::{self, Used};
use super::{shared, works};
use crate::calls;
use crate::hub::Hub;

/// How long it may say nothing; it asks far more often.
const SILENCE: Duration = Duration::from_secs(180);
/// How long it may take nothing of an answer.
const STUCK: Duration = Duration::from_secs(30);
/// The largest message taken, which every [`Ask`] stays far below.
const LARGEST: usize = 512 * 1024;

/// Answers `server`, which proved its key, on a thread of its own until either side hangs up.
pub(crate) fn accept(hub: &Arc<Hub>, server: String, stream: UnixStream, seat: Seat) -> std::io::Result<()> {
    stream.set_read_timeout(Some(SILENCE))?;
    stream.set_write_timeout(Some(STUCK))?;
    // It can be reached, so the way back need not wait for its pause to end.
    if (hub.links().seen().get(&server)).is_none_or(|seen| seen.contact != Contact::Connected) {
        hub.links().wake();
    }
    let hub = Arc::downgrade(hub);
    let work = move || {
        let _seat = seat;
        if let Err(error) = converse(&hub, &server, &stream) {
            ide_core::diag::report("server", format!("the conversation with another server ended: {error}"));
        }
        let _ = stream.shutdown(std::net::Shutdown::Both);
    };
    ide_core::thread::detach("server-linked-in", work).map_err(|unstarted| unstarted.error)
}

/// Where answers go, one whole frame at a time.
struct Out<'a>(Mutex<&'a UnixStream>);

impl Out<'_> {
    fn reply(&self, id: i64, reply: Reply) -> std::io::Result<()> {
        let frame = Message::Reply { id, reply }.to_frame()?;
        let mut stream = self.0.lock_repairing("the answers to another server", |_| {});
        stream.write_all(&frame)
    }
}

fn converse(hub: &Weak<Hub>, server: &str, stream: &UnixStream) -> std::io::Result<()> {
    let out = Out(Mutex::new(stream));
    let waits = &AtomicBool::new(false);
    std::thread::scope(|scope| {
        let mut using: Option<Cancel> = None;
        let read = listen(hub, (server, stream), (&out, waits), |id, used| {
            if waits.swap(true, Ordering::SeqCst) {
                let why = "one use of a connector at a time";
                return out.reply(id, Reply::Refused(Refusal::coded(refusal::BUSY, why)));
            }
            let cancel = Cancel::new();
            let (out, stops) = (&out, cancel.clone());
            let work = move || {
                let served = services::carry_out(hub, server, used, &stops);
                let answer = served.and_then(|served| Content::of(&served).map_err(super::failed));
                let reply = answer.map_or_else(Reply::Refused, |answer| Reply::Answer(Some(answer)));
                // Once it has the answer it may ask for the next at once.
                waits.store(false, Ordering::SeqCst);
                if let Err(error) = out.reply(id, reply) {
                    ide_core::diag::report("answering another server", error);
                }
            };
            using = Some(cancel);
            scope.spawn(work);
            Ok(())
        });
        // Nobody hears the answer any more, so nobody needs to be asked either.
        if let Some(cancel) = &using {
            cancel.cancel();
        }
        read
    })
}

/// Reads and answers until the other side hangs up; `connector` begins the use of a connector, which may wait for the
/// user while the conversation goes on.
fn listen(
    hub: &Weak<Hub>,
    (server, stream): (&str, &UnixStream),
    (out, waits): (&Out<'_>, &AtomicBool),
    mut connector: impl FnMut(i64, Used) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream);
    let mut greeted = false;
    let is_silence = |error: &std::io::Error| matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut);
    loop {
        match reader.fill_buf() {
            // Whoever waits for the user says nothing meanwhile.
            Err(error) if waits.load(Ordering::SeqCst) && is_silence(&error) => continue,
            started => started.map(drop)?,
        }
        let Some(head) = framing::read_head(&mut reader)? else {
            return Ok(());
        };
        if head.length > LARGEST || head.part.is_some() {
            return Err(std::io::Error::other("a message that is too large"));
        }
        let mut body = Vec::new();
        framing::read_body(&mut reader, head.length, &mut body)?;
        let (id, call) = match Incoming::read(&body) {
            Incoming::Call { id, call } => (id, call),
            // It was asked nothing, so it has nothing to tell.
            Incoming::Reply { .. } | Incoming::Event(_) => continue,
            Incoming::Refused(why) | Incoming::Invalid(why) => return Err(std::io::Error::other(why.reason)),
        };
        let Some(hub) = hub.upgrade() else { return Ok(()) };
        match answer(&hub, server, &mut greeted, call) {
            Ok(Heard::Reply(reply)) => out.reply(id, reply)?,
            Ok(Heard::Connector(used)) => connector(id, used)?,
            Err(why) => out.reply(id, Reply::Refused(why))?,
        }
    }
}

/// What a call comes to.
enum Heard {
    Reply(Reply),
    /// Its answer comes later.
    Connector(Used),
}

pub(crate) fn not_allowed(why: &str) -> Refusal {
    Refusal::coded(NOT_ALLOWED, why)
}

fn answer(hub: &Arc<Hub>, server: &str, greeted: &mut bool, call: Result<Call, Refusal>) -> Result<Heard, Refusal> {
    let only = || not_allowed("another server may ask this one nothing else");
    match call {
        Ok(Call::Hello(hello)) if !*greeted => {
            let protocol = negotiate(&hello)?;
            *greeted = true;
            let offers = Capabilities::default().with(&[SERVERS]);
            let welcome = Welcome::new(hub.instance(), hub.version(), protocol, offers);
            // Its other half would be the client's limits, and it sends nothing that comes near them.
            Ok(Heard::Reply(Reply::Welcome(welcome)))
        }
        _ if !*greeted => Err(Refusal::coded(refusal::OUT_OF_TURN, "the handshake must come first")),
        Ok(Call::Ping) => Ok(Heard::Reply(Reply::Pong {
            instance: hub.instance().to_owned(),
        })),
        Ok(Call::Addon { addon, call }) if addon == SERVERS => {
            let ask = calls::read_addon(SERVERS, &call).map_err(|_| only())?;
            let called = std::mem::discriminant(&ask);
            asked(hub, server, ask).inspect_err(|why| {
                let told = format!("refused {called:?} to the server {server}: {}", why.reason);
                ide_core::diag::report("server", told);
            })
        }
        Ok(_) | Err(_) => Err(only()),
    }
}

/// Answers `ask` by what the user allows `server` at this moment.
fn asked(hub: &Arc<Hub>, server: &str, ask: Ask) -> Result<Heard, Refusal> {
    let content = match ask {
        Ask::State { claim } => Content::of(&shared::state(hub, server, claim.as_ref())?),
        Ask::Offers { claim } => Content::of(&services::offers(hub, server, claim.as_ref())?),
        Ask::Work { claim, id, errand } => Content::of(&works::take(hub, server, claim.as_ref(), (&id, &errand))?),
        Ask::Central { claim } => Content::of(
            &(hub.links().central()).map_or_else(CentralClaim::default, |central| central.heard(server, claim)),
        ),
        Ask::Move { id, step } => Content::of(
            &(hub.links().central())
                .ok_or_else(|| not_allowed("this server can have no central workspace"))?
                .asked(server, &id, step)?,
        ),
        Ask::Look { id } => Content::of(&works::look(hub, server, &id)?),
        Ask::Services {
            claim,
            project,
            query,
            connection,
        } => {
            let wanted = (project.as_str(), query.as_str(), connection.as_deref());
            Content::of(&services::find(hub, server, claim.as_ref(), wanted)?)
        }
        Ask::Connector {
            claim,
            project,
            connection,
            action,
            arguments,
        } => {
            return Ok(Heard::Connector(Used {
                claim,
                project,
                connection,
                action,
                arguments,
            }));
        }
    };
    let content = content.map_err(super::failed)?;
    Ok(Heard::Reply(Reply::Answer(Some(content))))
}
