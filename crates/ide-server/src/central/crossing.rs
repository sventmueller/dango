//! The move of the central workspace over the two servers' own connection (docs/phase-44.md, E639). The user's app has the
//! new server wait for it and the old one bring it; only the server the user named, by the id the new one gave, is
//! listened to. Once the old one gave its right up, both see to it by themselves that the new one hears of it.

use std::sync::{Arc, Weak};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ide_central::carry;
use ide_central::right::{Load, Stage};
use ide_peering::wire::{
    Ask, CentralClaim, CentralMark, CentralPlace, CentralStep, MoveStands, MoveStep, Moved, NOT_ALLOWED,
};
use ide_wire::capability::SERVERS;
use ide_wire::{Content, Refusal, refusal};
use serde::de::DeserializeOwned;
use splat_i18n::t;

use super::moving as central;
use crate::Client;
use crate::hub::Hub;
use crate::linked::{failed, give, gone, not_allowed};
use crate::linked_book::CentralSide;

/// How long the other server may take to say where a move stands.
const ASK: Duration = Duration::from_secs(60);
/// The bytes of a piece, whose text stays below what a server takes at once.
const PIECE: usize = 256 * 1024;

/// What the connections to the other servers have of the central workspace.
pub(super) struct Side(pub(super) Weak<Hub>);

impl CentralSide for Side {
    fn mark(&self) -> Option<CentralMark> {
        central::mark(&*self.0.upgrade()?)
    }

    fn heard(&self, from: &str, claim: CentralClaim) -> CentralClaim {
        self.0.upgrade().map(|hub| heard(&hub, from, claim)).unwrap_or_default()
    }

    fn asked(&self, from: &str, id: &str, step: MoveStep) -> Result<Moved, Refusal> {
        let hub = self.0.upgrade().ok_or_else(over)?;
        asked(&hub, from, id, step)
    }

    fn look(&self, server: &str, client: &Client) {
        if let Some(hub) = self.0.upgrade() {
            look(&hub, server, client);
        }
    }

    fn part(&self, server: &str) -> Result<(), Refusal> {
        self.0.upgrade().map_or(Ok(()), |hub| central::part(&hub, server))
    }
}

fn is_connected(hub: &Hub, server: &str) -> bool {
    hub.network().directory().get(server).is_some()
}

/// Answers what the user's own app wants of the central workspace.
pub(crate) fn answer(hub: &Arc<Hub>, wanted: CentralStep) -> Result<Content, Refusal> {
    Content::of(&step(hub, wanted)?).map_err(failed)
}

fn step(hub: &Arc<Hub>, step: CentralStep) -> Result<CentralPlace, Refusal> {
    match step {
        CentralStep::Look {} => return Ok(central::place(hub)),
        CentralStep::Await { from, id, projects } => {
            is_connected(hub, &from).then_some(()).ok_or_else(gone)?;
            central::expect(hub, &from, id.as_deref(), projects)?;
        }
        CentralStep::Move { to, id } => {
            is_connected(hub, &to).then_some(()).ok_or_else(gone)?;
            central::leave(hub, &to, &id)?;
            begin(hub, to, id);
        }
        CentralStep::Stop {} => central::stop(hub, |from| !is_connected(hub, from))?,
        CentralStep::GiveUp {} => central::give_up(hub)?,
        CentralStep::Begin { arrived: true } => take_over(hub)?,
        CentralStep::Begin { arrived: false } => {
            let right = hub.central().right();
            let is_on_its_way = right.is_some_and(|right| {
                let went = right.went().filter(|went| !went.told);
                went.is_some_and(|went| is_connected(hub, &went.to))
            });
            if is_on_its_way {
                let why = t(
                    "Der andere Server hat die Zentrale noch nicht begonnen. Warte, bis er erreichbar ist, oder trenne die Server.",
                );
                return Err(Refusal::coded(refusal::FAILED, why));
            }
            central::begin_anew(hub)?;
        }
        CentralStep::DropOld {} => central::drop_old(hub)?,
    }
    // The others hear of it at once.
    hub.links().wake();
    Ok(central::place(hub))
}

/// Begins the one that arrived whole though its old server is not connected any more, as the user decided.
fn take_over(hub: &Hub) -> Result<(), Refusal> {
    let arriving = hub.central().right().and_then(|right| right.arriving().cloned());
    let arriving = arriving.ok_or_else(|| Refusal::coded(refusal::GONE, t("Diesen Umzug gibt es nicht mehr.")))?;
    if is_connected(hub, &arriving.from) {
        let why = t("Der bisherige Server ist noch verbunden. Er sagt selbst, ob er die Zentrale abgegeben hat.");
        return Err(Refusal::coded(refusal::FAILED, why));
    }
    let digest = arriving.load.map(|load| load.digest).unwrap_or_default();
    central::begin(hub, &arriving.from, &arriving.id, &digest)
}

/// Brings the one that stopped here to the server `to` on a thread of its own, unless one is at it.
fn begin(hub: &Arc<Hub>, to: String, id: String) {
    {
        let mut progress = hub.central().moving.progress();
        if progress.runs && progress.id == id {
            return;
        }
        *progress = crate::central_book::moving::Progress {
            id: id.clone(),
            runs: true,
            ..Default::default()
        };
    }
    let of = Arc::clone(hub);
    let work = move || {
        let _admitted = of.enter();
        let done = bring(&of, &id, || {
            let reached = give::reach(&of, &to).map_err(failed)?;
            let id = id.clone();
            Ok(move |step| carry_out(&reached, &id, step))
        });
        let problem = done.err().map(|why| why.reason);
        if let Some(why) = &problem {
            ide_core::diag::report("moving the central workspace", why);
        }
        of.central().moving.end(&id, problem);
    };
    ide_core::thread::detach_or_run("server-central-move", work);
}

fn over() -> Refusal {
    Refusal::coded(refusal::GONE, t("Der Umzug wurde abgebrochen."))
}

fn refused(why: carry::Refused) -> Refusal {
    match why {
        carry::Refused::Kept(error) => failed(error),
        other => central::uncarried(other),
    }
}

/// Has the server `server` carry out a step of the move `id`.
fn carry_out(reached: &give::Reached, id: &str, step: MoveStep) -> Result<Moved, Refusal> {
    let id = id.to_owned();
    reached.ask(&Ask::Move { id, step }).map_err(|why| match why {
        give::NotGiven::Refused { why, .. } if why.is(NOT_ALLOWED) => failed(t(
            "Der andere Server erwartet diesen Umzug nicht mehr. Setze ihn fort oder kehre zurück.",
        )),
        why => failed(why),
    })
}

/// Brings all of it by the move `id` to the server that `reach` gives the way to, and gives the right up once that has
/// it.
fn bring<S>(hub: &Hub, id: &str, reach: impl FnOnce() -> Result<S, Refusal>) -> Result<(), Refusal>
where
    S: Fn(MoveStep) -> Result<Moved, Refusal>,
{
    let goes_on = || central::goes_on(hub, id);
    let (vault, settings) = central::settle(hub, id)?;
    let load = carry::Load::of(&vault, &settings, goes_on);
    let load = load.map_err(|why| if goes_on() { refused(why) } else { over() })?;
    hub.central().moving.progress().bytes = Some(load.sum.bytes);
    let there = reach()?;
    let ask = |step: MoveStep| -> Result<Moved, Refusal> {
        goes_on().then_some(()).ok_or_else(over)?;
        there(step)
    };
    let known = ask(MoveStep::Begins {
        form: carry::FORM,
        central: settings.central.clone(),
        number: central::next_number(hub),
        files: load.sum.files,
        bytes: load.sum.bytes,
        digest: load.sum.digest.clone(),
    })?;
    let mut at = 0;
    while let Some((name, content)) = load.file(at).map_err(refused)? {
        at += 1;
        // What came before the last break need not go again.
        if u64::try_from(at).is_ok_and(|at| at > known.files) {
            send(&name, &content, &ask)?;
        }
        hub.central().moving.progress().sent += length(&content);
    }
    ask(MoveStep::Ended {})?;
    let digest = load.sum.digest.clone();
    central::hand_over(hub, id, &digest)?;
    match there(MoveStep::HandedOver { digest }) {
        Ok(_) => central::told(hub, id),
        // Whoever follows the new server says it again, and the new one asks by itself.
        Err(why) => ide_core::diag::report("handing the central workspace over", why.reason),
    }
    hub.links().wake();
    Ok(())
}

fn length(content: &[u8]) -> u64 {
    u64::try_from(content.len()).unwrap_or(u64::MAX)
}

/// Sends the file `name` piece by piece; an empty one is one piece.
fn send(name: &str, content: &[u8], ask: &dyn Fn(MoveStep) -> Result<Moved, Refusal>) -> Result<(), Refusal> {
    let hash = carry::hash(content);
    let mut at = 0;
    let mut left = content;
    loop {
        let (piece, rest) = left.split_at(left.len().min(PIECE));
        ask(MoveStep::Piece {
            name: name.to_owned(),
            size: length(content),
            hash: hash.clone(),
            at,
            content: STANDARD.encode(piece),
        })?;
        at += length(piece);
        left = rest;
        if left.is_empty() {
            return Ok(());
        }
    }
}

/// Answers what the server `from` claims with what this one does.
fn heard(hub: &Hub, from: &str, claim: CentralClaim) -> CentralClaim {
    central::hear(hub, from, claim);
    central::claim(hub)
}

/// Answers a step of the move `id`, by no more than what the user told this server of it.
fn asked(hub: &Hub, from: &str, id: &str, step: MoveStep) -> Result<Moved, Refusal> {
    if hub.central().right().is_none() {
        return Err(not_allowed("this server can have no central workspace"));
    }
    let files = match step {
        MoveStep::Begins {
            form,
            central,
            number,
            files,
            bytes,
            digest,
        } => {
            let load = Load {
                central,
                number,
                files,
                bytes,
                digest,
            };
            central::begins(hub, from, id, (form, load))?
        }
        MoveStep::Piece {
            name,
            size,
            hash,
            at,
            content,
        } => {
            let piece = central::Piece {
                name,
                size,
                hash,
                at,
                content,
            };
            central::takes(hub, from, id, piece)?
        }
        MoveStep::Ended {} => central::ends(hub, from, id)?,
        MoveStep::HandedOver { digest } => {
            central::begin(hub, from, id, &digest)?;
            hub.links().wake();
            Some(0)
        }
        MoveStep::Stands {} => return stands(hub, from, id),
    };
    let files = files.ok_or_else(|| not_allowed("the user does not have this server wait for that"))?;
    Ok(Moved {
        files,
        ..Moved::default()
    })
}

/// Where the move `id` to the server `to` stands, as only this one knows.
fn stands(hub: &Hub, to: &str, id: &str) -> Result<Moved, Refusal> {
    let right = hub.central().right();
    let right = right.ok_or_else(|| not_allowed("this server can have no central workspace"))?;
    let (stands, digest) = match right.stage(to, id) {
        Stage::UnderWay => (MoveStands::UnderWay, None),
        Stage::HandedOver { digest } => (MoveStands::HandedOver, Some(digest)),
        Stage::Ended => (MoveStands::Over, None),
    };
    Ok(Moved {
        files: 0,
        stands,
        digest,
    })
}

fn ask<T: DeserializeOwned>(client: &Client, ask: &Ask) -> Option<T> {
    let answered = client.addon(SERVERS, ask, ASK);
    let content: Option<Content> = answered
        .inspect_err(|error| ide_core::diag::report("asking another server about the central workspace", error))
        .ok()
        .flatten();
    (content?.read())
        .inspect_err(|error| ide_core::diag::report("reading what another server says of the central workspace", error))
        .ok()
}

/// Tells `server` over `client` which central workspace is here and hears of its own, and ends a move between the two
/// that broke off after the old one gave its right up.
fn look(hub: &Hub, server: &str, client: &Client) {
    if hub.central().right().is_none() {
        return;
    }
    let step = |id: &str, step: MoveStep| {
        let id = id.to_owned();
        ask::<Moved>(client, &Ask::Move { id, step })
    };
    finish(hub, server, &step);
    let claim = central::claim(hub);
    if let Some(theirs) = ask::<CentralClaim>(client, &Ask::Central { claim }) {
        central::hear(hub, server, theirs);
    }
}

/// Ends what is left of a move from or to `server`, which `there` asks.
fn finish(hub: &Hub, server: &str, there: &dyn Fn(&str, MoveStep) -> Option<Moved>) {
    let (went, arriving) = {
        let Some(right) = hub.central().right() else { return };
        let went = right.went().filter(|went| !went.told && went.to == server);
        let is_begun = |id: &str| right.brings(server, id).is_some();
        let arriving = right.arriving().filter(|arriving| is_begun(&arriving.id));
        (went.cloned(), arriving.map(|arriving| arriving.id.clone()))
    };
    if let Some(went) = went {
        let step = MoveStep::HandedOver { digest: went.digest };
        if there(&went.id, step).is_some() {
            central::told(hub, &went.id);
        }
    }
    let Some(id) = arriving else { return };
    let Some(moved) = there(&id, MoveStep::Stands {}) else {
        return;
    };
    let done = match (moved.stands, moved.digest) {
        (MoveStands::HandedOver, Some(digest)) => central::begin(hub, server, &id, &digest),
        (MoveStands::Over, _) => central::drop_arrival(hub, &id),
        _ => Ok(()),
    };
    if let Err(why) = done {
        ide_core::diag::report("ending a move of the central workspace", why.reason);
    }
}

#[cfg(test)]
mod tests;
