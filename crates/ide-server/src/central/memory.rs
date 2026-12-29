//! The memory of the central agent as the user reads and changes it (docs/phase-43.md, E629).

use ide_central::memory::{Memory, Unkept};
use ide_central::wire::{self, Event, Export, ExportedFile, Versions};
use ide_wire::{Refusal, refusal};
use splat_i18n::{t, tf};

use super::kept::{self, Kept};
use crate::automation_book::now;
use crate::hub::Hub;

/// `why` in the user's words.
pub(super) fn unkept(why: &Unkept) -> String {
    match why {
        Unkept::Gone => t("Diese Notiz gibt es nicht mehr.").to_owned(),
        Unkept::Empty => t("Eine Notiz braucht einen Text.").to_owned(),
        Unkept::TooLong(most) => tf("Der Text ist zu lang. Es passen {} Zeichen.", &[&most.to_string()]),
        Unkept::Full(most) => tf(
            "Es gibt schon {} Notizen. Lösche zuerst eine, die du nicht mehr brauchst.",
            &[&most.to_string()],
        ),
        Unkept::File(error) => error.to_string(),
    }
}

fn refused(why: &Unkept) -> Refusal {
    let code = match why {
        Unkept::Gone => refusal::GONE,
        _ => refusal::FAILED,
    };
    Refusal::coded(code, unkept(why))
}

pub(super) fn read(hub: &Hub, search: &str) -> Result<wire::Memory, Refusal> {
    kept::with(hub, |kept| Ok(kept.memory.read(search)))
}

/// Does `change` for the user and answers with all of it.
pub(super) fn change(
    hub: &Hub,
    change: impl FnOnce(&mut Memory, u64) -> Result<(), Unkept>,
) -> Result<wire::Memory, Refusal> {
    kept::with(hub, |kept| Ok(change(&mut kept.memory, now())))?.map_err(|why| refused(&why))?;
    super::tell(hub, &Event::MemoryChanged {});
    read(hub, "")
}

pub(super) fn earlier(hub: &Hub, note: Option<&str>) -> Result<Versions, Refusal> {
    kept::with(hub, |kept| Ok(kept.memory.earlier(note, now())))?.map_err(|why| refused(&why))
}

/// The next files of the export: what it remembers first, then each part of the conversation.
pub(super) fn export(hub: &Hub, next: Option<u64>) -> Result<Export, Refusal> {
    kept::with(hub, |kept| {
        let Some(number) = next else {
            return Ok(Export {
                files: remembered(kept),
                next: Some(0),
            });
        };
        let (file, next) = kept.history.export(number)?;
        Ok(Export {
            files: file.into_iter().collect(),
            next,
        })
    })
}

fn remembered(kept: &Kept) -> Vec<ExportedFile> {
    let memory = kept.memory.read("");
    let notes = |proposed: bool| {
        let of = memory.notes.iter().filter(move |note| note.proposed == proposed);
        of.map(|note| note.text.clone()).collect::<Vec<_>>().join("\n\n---\n\n")
    };
    let files = [
        (t("Anweisungen"), memory.instructions.clone()),
        (t("Notizen"), notes(false)),
        (t("Vorgeschlagene Notizen"), notes(true)),
    ];
    let files = files.into_iter().filter(|(_, text)| !text.is_empty());
    files
        .map(|(name, text)| ExportedFile {
            name: format!("{name}.md"),
            text: text + "\n",
        })
        .collect()
}
