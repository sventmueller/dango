//! What a Mac's or server's answer to a command means and how long to wait for one, without the ways it takes.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_cloud::CloudError;
use ide_companion::deliver::Failure;
use ide_companion::{Action, Answered, Demo, Detail, Kind, Receipt, Source, Want, from_json};
use splat_i18n::{t, tf};

use crate::direct::route::Failed;

/// How long the looks for the receipt wait, one after another; the last repeats.
const POLLS: [Duration; 3] = [
    Duration::from_millis(250),
    Duration::from_millis(500),
    Duration::from_secs(1),
];
/// How long the Mac has to answer before the screen says it does not.
const PATIENCE: Duration = Duration::from_secs(30);
/// How long a Mac on which the app does not answer has, since it may just have started.
const GIVE_UP: Duration = Duration::from_secs(4);

/// The detail a command was answered with, if any, or why it was not carried out.
pub(crate) type Answer = Result<Option<Detail>, Failure>;

/// The pause after look number `looks` for a receipt, counted from 0.
pub(crate) fn pause(looks: usize) -> Duration {
    POLLS[looks.min(POLLS.len() - 1)]
}

/// What a read of a command's records in iCloud brought.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Found {
    Nothing,
    Answered(Box<Answered>),
    /// The Mac answered, but in a way this app does not know, as a newer Mac may.
    Unreadable,
}

impl Found {
    /// What the `receipt` as written and the `detail` with it say.
    pub(crate) fn of(receipt: Option<&str>, detail: Option<Detail>) -> Found {
        match receipt.map(from_json::<Receipt>) {
            None => Found::Nothing,
            Some(Some(receipt)) => Found::Answered(Box::new(Answered {
                outcome: receipt.outcome,
                detail,
                asset: None,
                unclear: receipt.unclear,
            })),
            Some(None) => {
                discard(detail);
                Found::Unreadable
            }
        }
    }
}

/// The answer to a command `found` gives after waiting for `waited`, `None` to look again; `reachable` says whether
/// the app answers on that Mac, `None` while nobody knows.
pub(crate) fn settle(
    found: Result<Found, CloudError>,
    waited: Duration,
    reachable: impl FnOnce() -> Option<bool>,
) -> Option<Answer> {
    match found {
        Ok(Found::Answered(answered)) => Some(answer(*answered)),
        // The Mac may have carried it out, so a prompt goes again only under its id.
        Ok(Found::Unreadable) => Some(Err(Failure::Unclear(unreadable()))),
        // The Mac may well have answered: iCloud failed to hand its answer to this iPhone.
        Err(why) if waited >= PATIENCE => Some(Err(Failure::Lost(tf(
            "iCloud gibt die Antwort des Macs nicht heraus: {}",
            &[&why.to_string()],
        )))),
        Ok(Found::Nothing) if waited >= PATIENCE || (waited >= GIVE_UP && reachable() == Some(false)) => Some(Err(
            Failure::Lost(t("Der Mac antwortet nicht. Ist er wach und Dango geöffnet?").to_owned()),
        )),
        Err(_) | Ok(Found::Nothing) => None,
    }
}

fn answer(answered: Answered) -> Answer {
    match Failure::of(answered.outcome, answered.unclear) {
        None => Ok(answered.detail),
        Some(failure) => {
            discard(answered.detail);
            Err(failure)
        }
    }
}

/// The answer a server gave directly; `None` when a preview lacks its file here, which only iCloud, where it leads to
/// the server (`icloud`), can still bring.
pub(crate) fn direct(answered: Answered, icloud: bool) -> Option<Answer> {
    let lacks_file = matches!(
        &answered.detail,
        Some(Detail::Preview(preview)) if preview.reason.is_none() && preview.local.is_none()
    );
    (!(lacks_file && icloud)).then(|| answer(answered))
}

/// What a command that failed directly ends with, `None` when iCloud takes it over.
pub(crate) fn given_up(failed: Failed) -> Option<Failure> {
    match failed {
        Failed::TooOld => Some(Failure::Refused(t("Der Server ist zu alt dafür.").to_owned())),
        Failed::Refused(words) => Some(Failure::Refused(words)),
        Failed::Silent(words) => Some(Failure::Lost(words.to_owned())),
        Failed::ICloud => None,
    }
}

/// `answered` with a preview's file, which the direct way brings inline, written to `file` like iCloud's asset; a file
/// that cannot be kept leaves the preview without one.
pub(crate) fn with_file(mut answered: Answered, file: &Path) -> Answered {
    use base64::Engine;
    let Some(asset) = answered.asset.take() else {
        return answered;
    };
    let Some(Detail::Preview(preview)) = &mut answered.detail else {
        return answered;
    };
    let kept = base64::engine::general_purpose::STANDARD
        .decode(asset)
        .map_err(io::Error::other)
        .and_then(|bytes| std::fs::write(file, bytes));
    match kept {
        Ok(()) => preview.local = Some(file.to_owned()),
        Err(why) => crate::diag::failed("keeping a preview", &why),
    }
    answered
}

/// The detail read in iCloud with its `asset`: a preview's is the file itself, every other detail's its JSON, too large
/// to go inline, which `read` takes from the file.
pub(crate) fn with_asset(
    detail: Option<Detail>,
    asset: Option<PathBuf>,
    read: impl FnOnce(&Path) -> io::Result<Vec<u8>>,
) -> Option<Detail> {
    match (detail, asset) {
        (Some(Detail::Preview(mut preview)), asset) => {
            preview.local = asset;
            Some(Detail::Preview(preview))
        }
        (detail, None) => detail,
        (_, Some(path)) => match read(&path) {
            Ok(bytes) => from_json(&String::from_utf8_lossy(&bytes)),
            Err(why) => {
                crate::diag::failed("reading an answer", &why);
                let _ = std::fs::remove_file(&path);
                None
            }
        },
    }
}

/// The file `detail` brought along, which only a preview does.
pub(crate) fn file(detail: Option<&Detail>) -> Option<&Path> {
    match detail? {
        Detail::Preview(preview) => preview.local.as_deref(),
        _ => None,
    }
}

/// Removes the file a detail nobody takes brought along.
pub(crate) fn discard(detail: Option<Detail>) {
    if let Some(file) = file(detail.as_ref()) {
        let _ = std::fs::remove_file(file);
    }
}

/// The detail of an answer that was to carry one, or why there is none.
pub(crate) fn readable(answer: Answer) -> Result<Detail, Failure> {
    answer?.ok_or_else(|| Failure::Unclear(unreadable()))
}

fn unreadable() -> String {
    t("Die Antwort des Macs ließ sich nicht lesen.").to_owned()
}

/// The demo's answer to `action`: a new terminal is the first of its workspace's.
pub(crate) fn demo_answer(action: &Action) -> Option<Detail> {
    let Action::NewTerminal { workspace, .. } = action else {
        return None;
    };
    let session = Demo
        .sessions(workspace)
        .into_iter()
        .find(|session| session.kind == Kind::Terminal)?;
    match Demo.detail(&Want::Terminal {
        session: session.id.clone(),
    })? {
        Detail::Text(mut tail) => {
            tail.session = Some(session.id);
            Some(Detail::Text(tail))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
