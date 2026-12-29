//! The hub's part in a move of the central workspace (docs/phase-44.md, E639): it stops the one here and lets it go for
//! good, or takes one in and begins it. What passes between the servers is in `crossing`; the right on the
//! disk (`ide_central::right`) decides at every step, so an end of the server in between leaves at most one that works.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ide_central::carry::{self, Arrived, Settings};
use ide_central::right::{Arrival, Barred, Claimed, FIRST_FOLDER, Load, OLD};
use ide_central::seal::{self, Vault};
use ide_central::wire::DraftState;
use ide_core::LockRepairing;
use ide_peering::wire::{
    ArrivalStage, CentralArrives, CentralClaim, CentralHere, CentralLeaves, CentralMark, CentralPlace, CentralWent,
};
use ide_wire::{Refusal, refusal};
use splat_i18n::t;

use super::kept;
use crate::automation_book::now;
use crate::central_book::moving::{Coming, File};
use crate::hub::Hub;

/// How long whatever is under way may take to end once it was told to.
const SETTLES: Duration = Duration::from_secs(90);

fn failed(why: impl ToString) -> Refusal {
    Refusal::coded(refusal::FAILED, why.to_string())
}

fn without() -> Refusal {
    failed(t("Dieser Server kann keine Zentrale haben."))
}

fn barred(why: Barred) -> Refusal {
    let words = match why {
        Barred::NotHere => t("Auf diesem Server arbeitet keine Zentrale."),
        Barred::Here => t("Dieser Server hat schon eine eigene Zentrale. Lass zuerst sie umziehen oder gib sie auf."),
        Barred::Claimed => t("Ein verbundener Server hat schon eine Zentrale."),
        Barred::Only => t("Das ist die einzige Zentrale der verbundenen Server."),
        Barred::NoMove => t("Diesen Umzug gibt es nicht mehr."),
        Barred::HandedOver => {
            t("Die Zentrale ist schon übergeben. Sie beginnt auf dem anderen Server, sobald er erreichbar ist.")
        }
        Barred::Whole => t(
            "Der Inhalt ist vollständig angekommen. Nur der bisherige Server kann jetzt noch sagen, wo die Zentrale arbeitet.",
        ),
        Barred::Kept(error) => return failed(error),
    };
    failed(words)
}

pub(crate) fn uncarried(why: carry::Refused) -> Refusal {
    let words = match why {
        carry::Refused::Strange => {
            t("In der Zentrale liegt etwas, das diese Version nicht kennt. Aktualisiere beide Server.")
        }
        carry::Refused::TooMuch => {
            t("Die Zentrale ist für einen Umzug zu groß. Lösche alte Entwürfe mit Anhängen oder kürze den Verlauf.")
        }
        carry::Refused::Other => t("Was ankam, ist nicht, was gesendet wurde."),
        carry::Refused::Kept(error) => return failed(error),
    };
    failed(words)
}

/// Whether anything is kept of the one here.
fn is_used(hub: &Hub) -> bool {
    let names = hub.central().sealed().map(|folder| seal::names(&folder)).transpose();
    names
        .inspect_err(|error| ide_core::diag::report("looking into the central workspace", error))
        // What cannot be read may well be something.
        .map_or(true, |names| names.is_some_and(|names| !names.is_empty()))
}

/// The one here as the other servers see it; none where it is switched off.
pub(crate) fn mark(hub: &Hub) -> Option<CentralMark> {
    let number = {
        let right = hub.central().right()?;
        (right.is_here() && right.leaving().is_none()).then(|| right.number())?
    };
    let book = hub.central().book().ok().filter(|book| book.is_on())?;
    Some(CentralMark {
        id: book.central().to_owned(),
        number,
    })
}

/// What this server claims to the others. One that holds nothing gives way to theirs.
pub(crate) fn claim(hub: &Hub) -> CentralClaim {
    let moves = hub.central().right().is_some_and(|right| right.leaving().is_some());
    CentralClaim {
        own: mark(hub).filter(|_| is_used(hub)),
        moves,
    }
}

/// Notes what the server `from` claims. Where it has one too, the one here holds until the user decided.
pub(crate) fn hear(hub: &Hub, from: &str, claim: CentralClaim) {
    if claim.moves {
        return;
    }
    let claimed = claim.own.map(|mark| Claimed {
        id: mark.id,
        number: mark.number,
    });
    let holds = claimed.is_some();
    let heard = hub.central().right().map(|mut right| {
        let is_here = right.is_here();
        right.hear(from, claimed).map(|is_new| is_new && is_here)
    });
    match heard {
        Some(Ok(true)) => {
            if holds {
                halt(hub);
            }
            changed(hub);
        }
        Some(Ok(false)) | None => {}
        Some(Err(why)) => ide_core::diag::report("noting where the central workspace is", barred(why).reason),
    }
}

/// Stops whatever the one here is at.
fn halt(hub: &Hub) {
    if let Err(why) = super::talk::stop(hub) {
        ide_core::diag::report("stopping the central agent", why.reason);
    }
    super::briefs::stop(hub);
}

fn changed(hub: &Hub) {
    super::changed(hub);
    hub.central().plans.ring();
}

/// Whether the user may switch the one here `on` or off, which also settles that two servers have one.
pub(super) fn may_switch(hub: &Hub, on: bool) -> Result<(), Refusal> {
    let right = hub.central().right().ok_or_else(without)?;
    if right.is_active() || (!on && right.is_here() && right.leaving().is_none()) {
        return Ok(());
    }
    drop(right);
    hub.central().enter().map(drop)
}

fn here(hub: &Hub) -> Option<CentralHere> {
    let (number, is_active) = {
        let right = hub.central().right().filter(|right| right.is_here())?;
        (right.number(), right.is_active())
    };
    let (id, on) = {
        let book = hub.central().book().ok()?;
        (book.central().to_owned(), book.is_on())
    };
    let count = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
    let kept = kept::where_any(hub, |kept| {
        let drafts = kept.drafts.waiting().filter(|draft| draft.state == DraftState::Open);
        let drafts = drafts.count();
        let mut bytes = 0_u64;
        for name in kept.vault.names()? {
            bytes = bytes.saturating_add(kept.vault.size(&name)?);
        }
        Ok((bytes, drafts))
    });
    let used = is_used(hub);
    let (bytes, drafts) = kept.unwrap_or_default();
    let cards = if used { super::cards::waiting(hub).len() } else { 0 };
    Some(CentralHere {
        mark: CentralMark { id, number },
        on,
        used,
        bytes,
        cards: count(cards),
        drafts: count(drafts),
        works: is_active && !hub.central().talking.working().is_empty(),
    })
}

/// How the central workspace of this server stands, for the user's own app.
pub(crate) fn place(hub: &Hub) -> CentralPlace {
    let here = here(hub);
    let progress = hub.central().moving.progress().clone();
    let Some(right) = hub.central().right() else {
        return CentralPlace::default();
    };
    let leaves = right.leaving().map(|leaving| {
        let known = Some(progress)
            .filter(|progress| progress.id == leaving.id)
            .unwrap_or_default();
        CentralLeaves {
            id: leaving.id.clone(),
            to: leaving.to.clone(),
            runs: known.runs,
            bytes: known.bytes,
            sent: known.sent,
            problem: known.problem,
        }
    });
    let arrives = right.arriving().map(|arriving| CentralArrives {
        id: arriving.id.clone(),
        from: arriving.from.clone(),
        stage: match arriving.stage {
            Arrival::Awaited => ArrivalStage::Awaited,
            Arrival::Comes => ArrivalStage::Comes,
            Arrival::Whole => ArrivalStage::Whole,
        },
    });
    let went = right.went().map(|went| CentralWent {
        id: went.id.clone(),
        to: went.to.clone(),
        at: went.at,
        told: went.told,
    });
    CentralPlace {
        can: hub.connectors().secrets.get().is_some(),
        here,
        leaves,
        arrives,
        went,
        others: right.others().cloned().collect(),
        old_until: right.old().iter().map(|old| old.since.saturating_add(OLD)).max(),
    }
}

/// Stops the one here for the move `id` to the server `to`, unless it cannot move at all.
pub(crate) fn leave(hub: &Hub, to: &str, id: &str) -> Result<(), Refusal> {
    let is_known = {
        let right = hub.central().right().ok_or_else(without)?;
        right
            .leaving()
            .is_some_and(|leaving| leaving.id == id && leaving.to == to)
    };
    if is_known {
        return Ok(());
    }
    if is_used(hub) {
        kept::with(hub, |kept| Ok(carry::check(&kept.vault)))?.map_err(uncarried)?;
    }
    (hub.central().right().ok_or_else(without)?)
        .leave(to, id)
        .map_err(barred)?;
    changed(hub);
    Ok(())
}

/// Whether the move `id` still goes on.
pub(crate) fn goes_on(hub: &Hub, id: &str) -> bool {
    (hub.central().right()).is_some_and(|right| right.leaving().is_some_and(|leaving| leaving.id == id))
}

/// Ends what the stopped one is at and what waits in it; all that goes, which nothing changes any more.
pub(crate) fn settle(hub: &Hub, id: &str) -> Result<(Arc<Vault>, Settings), Refusal> {
    halt(hub);
    if !hub.central().wait_let_go(SETTLES) {
        return Err(failed(t(
            "Die Zentrale ist noch mit etwas beschäftigt, das sich nicht abbrechen lässt. Setze den Umzug später fort.",
        )));
    }
    let vault = kept::with(hub, |kept| {
        // Asked while the conversation is held, as going back opens it anew.
        Ok(goes_on(hub, id).then(|| {
            kept.vault.freeze();
            Arc::clone(&kept.vault)
        }))
    })?;
    let vault = vault.ok_or_else(|| barred(Barred::NoMove))?;
    let book = hub.central().book()?;
    let settings = Settings {
        central: book.central().to_owned(),
        on: book.is_on(),
        quiet: book.quiet(),
    };
    Ok((vault, settings))
}

/// The number the one here gets at the next server.
pub(crate) fn next_number(hub: &Hub) -> u64 {
    hub.central().right().map(|right| right.number()).unwrap_or_default() + 1
}

/// Gives the right up for good by the move `id`, all of which is there as `digest`.
pub(crate) fn hand_over(hub: &Hub, id: &str, digest: &str) -> Result<(), Refusal> {
    (hub.central().right().ok_or_else(without)?)
        .hand_over(id, digest, now())
        .map_err(barred)?;
    let_go(hub);
    Ok(())
}

/// Leaves nothing in memory of the one that is gone.
fn let_go(hub: &Hub) {
    *hub.central().talking.kept() = None;
    hub.mac_sources().drafts().clear();
    // A version from before a move could happen looks at the switch alone.
    if let Some(Err(error)) = hub.central().book().ok().map(|mut book| book.switch(false)) {
        ide_core::diag::report("switching off the central workspace that moved", error);
    }
    changed(hub);
}

/// Goes back while that is still possible: the one here works again, or nothing comes here any more. `is_apart` says
/// that the server it came from is not connected any more.
pub(crate) fn stop(hub: &Hub, is_apart: impl Fn(&str) -> bool) -> Result<(), Refusal> {
    let mut right = hub.central().right().ok_or_else(without)?;
    if let Some(arriving) = right.arriving().filter(|_| right.leaving().is_none()) {
        let (id, is_apart) = (arriving.id.clone(), is_apart(&arriving.from));
        right.drop_arrival(&id, is_apart).map_err(barred)?;
        drop(right);
        tidy(hub);
        return Ok(());
    }
    right.stay().map_err(barred)?;
    drop(right);
    // What is open now takes no change any more.
    *hub.central().talking.kept() = None;
    changed(hub);
    Ok(())
}

/// Gives the one here up for the one of another connected server.
pub(crate) fn give_up(hub: &Hub) -> Result<(), Refusal> {
    halt(hub);
    (hub.central().right().ok_or_else(without)?)
        .give_up(now())
        .map_err(barred)?;
    let_go(hub);
    Ok(())
}

/// Waits for the one of the server `from`, by the move `id` where one goes on.
pub(crate) fn expect(hub: &Hub, from: &str, id: Option<&str>, projects: Vec<String>) -> Result<(), Refusal> {
    if hub.connectors().secrets.get().is_none() {
        return Err(without());
    }
    let is_used = is_used(hub);
    (hub.central().right().ok_or_else(without)?)
        .expect((from, projects), (id, crate::tabs::new_id()), is_used, now())
        .map_err(barred)?;
    tidy(hub);
    Ok(())
}

/// What the server `from` brings by the move `id`, where the user has this server wait for it.
fn announced(hub: &Hub, from: &str, id: &str) -> Option<(std::path::PathBuf, Load)> {
    let (folder, load) = hub.central().right()?.brings(from, id)?;
    Some((hub.central().base.get()?.join(folder), load))
}

/// Takes what the server `from` announces for the move `id`; how many files of it are here already, none where no such
/// move is awaited.
pub(crate) fn begins(hub: &Hub, from: &str, id: &str, (form, load): (u64, Load)) -> Result<Option<u64>, Refusal> {
    let is_awaited = hub.central().right().is_some_and(|right| {
        let arriving = right.arriving();
        arriving.is_some_and(|arriving| arriving.id == id && arriving.from == from)
    });
    if !is_awaited {
        return Ok(None);
    }
    if form != carry::FORM {
        return Err(failed(t(
            "Die Server haben verschiedene Versionen. Aktualisiere beide und setze den Umzug dann fort.",
        )));
    }
    if load.files > carry::FILES || load.bytes > carry::BYTES {
        return Err(uncarried(carry::Refused::TooMuch));
    }
    // Held throughout, so that two conversations never write at once.
    let mut coming = hub.central().moving.coming();
    *coming = None;
    let begun = hub.central().right().ok_or_else(without)?.arrives(from, id, load);
    let (folder, is_new) = begun.map_err(barred)?;
    let base = hub.central().base.get().ok_or_else(without)?;
    let vault = kept::vault(hub, &base.join(folder))?;
    let arrived = Arrived::open(vault, is_new).map_err(uncarried)?;
    let files = arrived.sum().files;
    *coming = Some(Coming {
        id: id.to_owned(),
        arrived,
        file: None,
    });
    Ok(Some(files))
}

/// A piece of a file.
pub(crate) struct Piece {
    pub(crate) name: String,
    pub(crate) size: u64,
    pub(crate) hash: String,
    pub(crate) at: u64,
    pub(crate) content: String,
}

/// Takes the next `piece` that the server `from` brings by the move `id`; how many files are here now, none where no
/// such move is awaited.
pub(crate) fn takes(hub: &Hub, from: &str, id: &str, piece: Piece) -> Result<Option<u64>, Refusal> {
    let mut coming = hub.central().moving.coming();
    let Some((_, load)) = announced(hub, from, id) else {
        return Ok(None);
    };
    let Some(coming) = coming.as_mut().filter(|coming| coming.id == id) else {
        return Ok(None);
    };
    let other = || uncarried(carry::Refused::Other);
    let left = load.bytes.saturating_sub(coming.arrived.sum().bytes);
    if piece.size > left.min(carry::LARGEST) {
        return Err(uncarried(carry::Refused::TooMuch));
    }
    if piece.at == 0 {
        coming.file = Some(File {
            name: piece.name.clone(),
            size: piece.size,
            hash: piece.hash.clone(),
            content: Vec::new(),
        });
    }
    let length = |content: &[u8]| u64::try_from(content.len()).unwrap_or(u64::MAX);
    let file = coming.file.as_mut().ok_or_else(other)?;
    let is_next = file.name == piece.name && file.size == piece.size && file.hash == piece.hash;
    if !is_next || length(&file.content) != piece.at {
        return Err(other());
    }
    let content = STANDARD.decode(&piece.content).map_err(|_| other())?;
    if piece.at.saturating_add(length(&content)) > piece.size {
        return Err(other());
    }
    file.content.extend(content);
    if length(&file.content) == file.size
        && let Some(file) = coming.file.take()
    {
        (coming.arrived)
            .add(&file.name, file.content, &file.hash)
            .map_err(uncarried)?;
    }
    Ok(Some(coming.arrived.sum().files))
}

/// Notes that all of the move `id` is here, where it is what was announced; how many files, none where no such move is
/// awaited.
pub(crate) fn ends(hub: &Hub, from: &str, id: &str) -> Result<Option<u64>, Refusal> {
    let mut coming = hub.central().moving.coming();
    let Some((_, load)) = announced(hub, from, id) else {
        return Ok(None);
    };
    let Some(coming) = coming.as_mut().filter(|coming| coming.id == id) else {
        return Ok(None);
    };
    let announced = carry::Sum {
        files: load.files,
        bytes: load.bytes,
        digest: load.digest,
    };
    if !coming.arrived.is_whole(&announced).map_err(uncarried)? {
        return Err(uncarried(carry::Refused::Other));
    }
    (hub.central().right().ok_or_else(without)?)
        .is_whole(id)
        .map_err(barred)?;
    Ok(Some(load.files))
}

/// Begins the one that came by the move `id`, whose old server `from` gave its right up for just `digest`.
pub(crate) fn begin(hub: &Hub, from: &str, id: &str, digest: &str) -> Result<(), Refusal> {
    let mut coming = hub.central().moving.coming();
    if (hub.central().right())
        .is_some_and(|right| right.began().is_some_and(|began| began.id == id && began.from == from))
    {
        return Ok(());
    }
    let (projects, is_whole) = {
        let right = hub.central().right().ok_or_else(without)?;
        let arriving = right.arriving().filter(|arriving| arriving.id == id);
        let arriving = arriving.ok_or_else(|| barred(Barred::NoMove))?;
        (arriving.projects.clone(), arriving.stage == Arrival::Whole)
    };
    let (folder, _) = announced(hub, from, id).ok_or_else(|| barred(Barred::NoMove))?;
    if !is_whole {
        return Err(barred(Barred::NoMove));
    }
    let vault = kept::vault(hub, &folder)?;
    let settings = carry::settings(&vault).map_err(failed)?;
    let settings = settings.ok_or_else(|| uncarried(carry::Refused::Other))?;
    let listed: Vec<_> = (super::projects_of(hub).into_iter())
        .map(|project| (project.id, project.folder))
        .collect();
    // Before the right, so that it never works by settings that are not its own.
    (hub.central().book()?)
        .move_in(&settings, &projects, &listed)
        .map_err(failed)?;
    let begun = hub.central().right().ok_or_else(without)?.begin(from, id, digest);
    begun.map_err(barred)?;
    *coming = None;
    drop(coming);
    if let Err(error) = carry::settled(&vault) {
        ide_core::diag::report("tidying up after a move", error);
    }
    works(hub);
    Ok(())
}

/// Lets the one that is here now work.
fn works(hub: &Hub) {
    *hub.central().talking.kept() = None;
    *hub.central().talking.trouble.lock_repairing("what is wrong", |_| {}) = None;
    changed(hub);
    tidy(hub);
}

/// Drops what came by the move `id`, whose old server still has its right.
pub(crate) fn drop_arrival(hub: &Hub, id: &str) -> Result<(), Refusal> {
    let mut coming = hub.central().moving.coming();
    *coming = None;
    (hub.central().right().ok_or_else(without)?)
        .drop_arrival(id, true)
        .map_err(barred)?;
    drop(coming);
    tidy(hub);
    Ok(())
}

/// Begins a new, empty one here.
pub(crate) fn begin_anew(hub: &Hub) -> Result<(), Refusal> {
    if hub.connectors().secrets.get().is_none() {
        return Err(without());
    }
    {
        let right = hub.central().right().ok_or_else(without)?;
        if right.is_here() {
            return Err(barred(Barred::Here));
        }
    }
    (hub.central().book()?)
        .begin_anew(crate::tabs::new_id())
        .map_err(failed)?;
    (hub.central().right().ok_or_else(without)?)
        .begin_anew(&crate::tabs::new_id())
        .map_err(barred)?;
    works(hub);
    Ok(())
}

/// The server `server` is not connected any more.
pub(crate) fn part(hub: &Hub, server: &str) -> Result<(), Refusal> {
    let Some(parted) = hub.central().right().map(|mut right| right.part(server)) else {
        return Ok(());
    };
    changed(hub);
    tidy(hub);
    parted.map_err(barred)
}

/// Notes that the new server began by the move `id`.
pub(crate) fn told(hub: &Hub, id: &str) {
    if let Some(Err(why)) = hub.central().right().map(|mut right| right.told(id)) {
        ide_core::diag::report("noting that a move ended", barred(why).reason);
    }
}

/// Deletes the old copies.
pub(crate) fn drop_old(hub: &Hub) -> Result<(), Refusal> {
    (hub.central().right().ok_or_else(without)?)
        .prune(true, now())
        .map_err(barred)?;
    tidy(hub);
    Ok(())
}

/// Deletes the sealed files nothing here needs any more, with their keys: old copies after their time, and what is left
/// of a move that came to nothing.
pub(crate) fn tidy(hub: &Hub) {
    let (Some(base), Some(secrets)) = (hub.central().base.get(), hub.connectors().secrets.get()) else {
        return;
    };
    let mut coming = hub.central().moving.coming();
    let Some(mut right) = hub.central().right() else { return };
    if let Err(why) = right.prune(false, now()) {
        return ide_core::diag::report("dropping old copies of the central workspace", barred(why).reason);
    }
    let needed = right.folders();
    if (coming.as_ref()).is_some_and(|coming| right.arriving().is_none_or(|arriving| arriving.id != coming.id)) {
        *coming = None;
    }
    let is_ours = |name: &str| {
        let rest = name.strip_prefix(FIRST_FOLDER);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
    };
    let entries = match ide_core::atomic_write::entries(base) {
        Ok(entries) => entries,
        Err(error) => return ide_core::diag::report("looking for old copies of the central workspace", error),
    };
    for folder in entries
        .into_iter()
        .filter(|entry| entry.is_dir() && !entry.is_symlink())
    {
        let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !is_ours(&name) || needed.contains(&name) {
            continue;
        }
        // The key first: without it nobody reads what may be left.
        if let Err(error) = secrets.delete(&kept::account(&folder)) {
            ide_core::diag::report("deleting the key of an old copy", error);
            continue;
        }
        if let Err(error) = std::fs::remove_dir_all(&folder) {
            ide_core::diag::report("deleting an old copy of the central workspace", error);
        }
    }
}
