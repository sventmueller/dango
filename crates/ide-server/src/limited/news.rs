//! The source an automation waits for (docs/phase-42.md, E614): the server asks it by itself and keeps what is new
//! before any agent starts, and an entry leaves only once a run has dealt with it.

use ide_automations::{Batch, Entry, Inbox, Source, StepPrint};
use ide_connectors::desk::NotUsed;
use ide_connectors::news::{News, Since};
use ide_core::LockRepairing;
use splat_i18n::tf;

use super::run::{Failed, Task};
use crate::automation_book::Shared;
use crate::hub::Hub;

/// The entries a run got, with the list they are on.
pub(super) struct Given {
    inbox: Shared,
    pub(super) batch: Batch,
}

fn unkept(error: &std::io::Error) -> Failed {
    tf(
        "Die Liste der neuen Einträge lässt sich nicht sichern: {}",
        &[&error.to_string()],
    )
    .into()
}

fn inbox(hub: &Hub, id: &str) -> Result<Shared, Failed> {
    hub.automations().inbox(id).map_err(|error| unkept(&error))
}

/// What the inbox of an automation knows `source` by.
fn place(source: &Source) -> Result<String, Failed> {
    let arguments = serde_json::to_string(&source.arguments).map_err(|error| error.to_string())?;
    Ok(format!("{} {} {arguments}", source.connection, source.action))
}

/// Has what the source `task` waits for lists now count as known, unless it knows of it already.
pub(crate) fn begin(hub: &Hub, id: &str, task: &Task) -> Result<(), Failed> {
    let Some((_, source)) = task.watched() else {
        return Ok(());
    };
    let knows = {
        let (inbox, place) = (inbox(hub, id)?, place(source)?);
        let inbox = inbox.lock_repairing("the entries of an automation", |_| {});
        inbox.is_at(&place) && inbox.since().is_some()
    };
    if knows { Ok(()) } else { look(hub, id, task).map(drop) }
}

/// Asks the source `task` waits for and keeps what is new there; whether a run has something to do.
pub(crate) fn look(hub: &Hub, id: &str, task: &Task) -> Result<bool, Failed> {
    let Some((at, source)) = task.watched() else {
        return Ok(true);
    };
    let inbox = inbox(hub, id)?;
    let place = place(source)?;
    let since = {
        let mut inbox = inbox.lock_repairing("the entries of an automation", |_| {});
        inbox.at(&place).map_err(|error| unkept(&error))?;
        let room = inbox.room();
        inbox.since().map(|(era, mark)| Since {
            era: era.to_owned(),
            mark,
            room,
        })
    };
    let news = if since.as_ref().is_some_and(|since| since.room == 0) {
        Ok(None)
    } else {
        task.services(hub)?.news(at, since.as_ref()).map(Some)
    };
    let mut inbox = inbox.lock_repairing("the entries of an automation", |_| {});
    if !inbox.is_at(&place) {
        // The user chose another source while this one was asked.
        return Ok(false);
    }
    let entry = |entry: ide_connectors::news::Entry| Entry {
        id: entry.id,
        text: entry.text,
    };
    let kept = match news {
        Ok(None) => Ok(()),
        Ok(Some(News::All(entries))) => inbox.take_in("", entries.into_iter().map(entry).collect()),
        Ok(Some(News::After { era, mark, entries })) => {
            let since = since.as_ref().map(|since| (since.era.as_str(), since.mark));
            inbox.take_after(since, (&era, mark), entries.into_iter().map(entry).collect())
        }
        // What is here already does not have to wait for a service that is not.
        Err(NotUsed::NotReached(_)) if inbox.has_work() => Ok(()),
        Err(why) => return Err(why.into()),
    };
    kept.map_err(|error| unkept(&error))?;
    Ok(inbox.has_work())
}

impl Given {
    /// The entries for a run of the automation `id` that begins now. Where nothing is new, those that no run could
    /// deal with come once more, as only the user starts a run then.
    pub(super) fn take(hub: &Hub, id: &str, task: &Task) -> Result<Option<Given>, Failed> {
        let inbox = inbox(hub, id)?;
        let place = task.watched().map(|(_, source)| place(source)).transpose()?;
        let batch = {
            let mut inbox = inbox.lock_repairing("the entries of an automation", |_| {});
            if !place.is_some_and(|place| inbox.is_at(&place)) {
                return Ok(None);
            }
            if !inbox.has_work() && inbox.stuck() > 0 {
                inbox.again().map_err(|error| unkept(&error))?;
            }
            inbox.hand_out(&task.work.prints()).map_err(|error| unkept(&error))?
        };
        Ok(batch.map(|batch| Given { inbox, batch }))
    }

    /// Notes that `step` is about to be carried out; only where that is on the disk may it be.
    pub(super) fn stepping(&self, step: &StepPrint) -> bool {
        self.change("noting a step", |inbox, batch| inbox.stepping(batch, step))
    }

    /// Notes that `step` surely was not carried out, so that the next run does it.
    pub(super) fn not_stepped(&self, step: &StepPrint) {
        self.change("taking back a step", |inbox, batch| inbox.not_stepped(batch, step));
    }

    pub(super) fn done(&self) {
        self.change("taking entries off the list", Inbox::done);
    }

    fn change(&self, what: &'static str, change: impl FnOnce(&mut Inbox, &Batch) -> std::io::Result<()>) -> bool {
        let mut inbox = self.inbox.lock_repairing("the entries of an automation", |_| {});
        let changed = change(&mut inbox, &self.batch);
        if let Err(error) = &changed {
            ide_core::diag::report(what, error);
        }
        changed.is_ok()
    }
}
