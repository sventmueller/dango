//! What the central agent said, remembers, wrote and may read, and what it does by itself, sealed beside the server's own state with a key among the
//! server's secrets (docs/phase-43.md, E629, E649). It is opened when it is first needed, as the secrets come later
//! than the central workspace.

use std::io;
use std::path::Path;
use std::sync::Arc;

use ide_central::drafts::Drafts;
use ide_central::history::History;
use ide_central::memory::Memory;
use ide_central::plans::Plans;
use ide_central::seal::{self, Vault};
use ide_central::sources::Sources;
use ide_central::wire::{Event, Said};
use ide_core::LockRepairing;
use ide_wire::{Refusal, refusal};
use splat_i18n::t;

use crate::automation_book::now;
use crate::hub::Hub;

pub(super) use crate::central_book::talking::{Halt, Kept, Run};

/// The account among the server's secrets of the key of what lies in `folder`.
pub(super) fn account(folder: &Path) -> String {
    format!("{}.key", folder.file_name().unwrap_or_default().to_string_lossy())
}

/// Does `work` with what is kept and tells the clients where the conversation changed.
pub(super) fn with<T>(hub: &Hub, work: impl FnOnce(&mut Kept) -> io::Result<T>) -> Result<T, Refusal> {
    let mut held = hub.central().talking.kept();
    if held.is_none() {
        *held = Some(open(hub).inspect_err(|why| report(hub, why))?);
    }
    let Some(kept) = held.as_mut() else {
        return Err(Refusal::from("the central conversation is not open"));
    };
    let before = kept.history.revision();
    let done = work(kept);
    let after = kept.history.revision();
    drop(held);
    if after != before {
        super::tell(hub, &Event::TalkChanged { revision: after });
    }
    done.map_err(|error| Refusal::coded(refusal::FAILED, error.to_string()))
}

/// The same for `run`, whose work no longer counts once it was stopped.
pub(super) fn during<T>(hub: &Hub, run: &Run, work: impl FnOnce(&mut Kept) -> io::Result<T>) -> Result<T, Halt> {
    let done = with(hub, |kept| {
        // Asked while the conversation is held, so nothing comes after what stopped it.
        let counts = hub.central().talking.is_latest(run);
        counts.then(|| work(kept)).transpose()
    })?;
    done.ok_or(Halt::Stopped)
}

/// The same where there is a conversation already; none where nobody ever said or set anything.
pub(super) fn where_any<T>(hub: &Hub, work: impl FnOnce(&mut Kept) -> io::Result<T>) -> Option<T> {
    let talking = &hub.central().talking;
    let is_open = talking.kept().is_some();
    let is_there = || {
        let folder = hub.central().sealed()?;
        match seal::names(&folder) {
            Ok(names) => (!names.is_empty() && hub.connectors().secrets.get().is_some()).then_some(()),
            Err(why) => {
                report(hub, &Refusal::from(why.to_string()));
                None
            }
        }
    };
    if !is_open {
        is_there()?;
    }
    match with(hub, work) {
        Ok(done) => Some(done),
        Err(why) => {
            report(hub, &why);
            None
        }
    }
}

fn report(hub: &Hub, why: &Refusal) {
    let mut trouble = hub.central().talking.trouble.lock_repairing("what is wrong", |_| {});
    if trouble.as_ref() != Some(&why.reason) {
        ide_core::diag::report("opening the central conversation", &why.reason);
        *trouble = Some(why.reason.clone());
    }
}

fn open(hub: &Hub) -> Result<Kept, Refusal> {
    let failed = |error: io::Error| Refusal::coded(refusal::FAILED, error.to_string());
    let folder = hub.central().sealed().ok_or_else(gone)?;
    let vault = Arc::new(vault(hub, &folder)?);
    // Later than any the server gave before, so that a client that stayed learns everything anew.
    let revision = ide_core::clock::now_ms();
    let mut history = History::open(Arc::clone(&vault), now(), revision).map_err(failed)?;
    if history.is_unanswered() {
        let text = t("Der Server wurde beendet, bevor die Antwort fertig war. Frag noch einmal, wenn du sie brauchst.");
        let notice = Said::Notice { text: text.to_owned() };
        history.add(notice, now()).map_err(failed)?;
    }
    let kept = Kept {
        vault: Arc::clone(&vault),
        history,
        memory: Memory::open(Arc::clone(&vault)).map_err(failed)?,
        sources: Sources::open(Arc::clone(&vault)).map_err(failed)?,
        drafts: Drafts::open(Arc::clone(&vault)).map_err(failed)?,
        plans: Plans::open(Arc::clone(&vault), now(), |id, name| {
            super::plans::tell_stopped(hub, id, name)
        })
        .map_err(failed)?,
        pruned: 0,
        rests: 0,
    };
    // After what opening it settles, which is part of what goes.
    if hub.central().right().is_some_and(|right| right.leaving().is_some()) {
        vault.freeze();
    }
    Ok(kept)
}

/// The refusal of a server that has none any more.
pub(super) fn gone() -> Refusal {
    Refusal::coded(refusal::GONE, t("Die Zentrale arbeitet auf einem anderen Server."))
}

/// What lies in `folder`, opened with its key.
pub(super) fn vault(hub: &Hub, folder: &Path) -> Result<Vault, Refusal> {
    let key = key(hub, folder)?;
    Vault::open(folder.to_owned(), &key).map_err(|error| Refusal::coded(refusal::FAILED, error.to_string()))
}

/// The key of what lies in `folder`, a new one only where nothing does: with another one all of it would be lost.
fn key(hub: &Hub, folder: &Path) -> Result<String, Refusal> {
    let secrets = hub.connectors().secrets.get();
    let secrets = secrets.ok_or_else(|| Refusal::coded(refusal::BUSY, "the server's secrets are not open yet"))?;
    let account = account(folder);
    let _turn = secrets.turn(&account);
    let failed = |why: String| Refusal::coded(refusal::FAILED, why);
    if let Some(key) = secrets.get(&account).map_err(|error| failed(error.to_string()))? {
        return Ok(key);
    }
    let kept = seal::names(folder).map_err(|error| failed(error.to_string()))?;
    if !kept.is_empty() {
        let why =
            t("Der Schlüssel zum Gespräch der Zentrale fehlt im Schlüsselbund. Ohne ihn lässt es sich nicht lesen.");
        return Err(failed(why.to_owned()));
    }
    let key = seal::new_key().map_err(|error| failed(error.to_string()))?;
    (secrets.set(&account, &key)).map_err(|error| failed(error.to_string()))?;
    Ok(key)
}
