//! The images of a prompt from the iPhone as attachments: over iCloud the files of its command record's asset fields,
//! from the app's server the bytes the command carries itself. A prompt runs only with every image it announces
//! (E418).

use std::io;
use std::rc::Rc;
use std::sync::Arc;

use ide_cloud::Value;
use ide_companion::{Action, Command, Image};
use ide_core::explain::Explained;
use ide_core::main_thread::main_soon;
use ide_thread::Attachment;
use splat_i18n::t;

use super::{delete, execute};
use crate::answer::Answer;
use crate::held::millis_now;
use crate::state::State;
use crate::taken::keep_ran;

/// What reading a prompt's images came to.
#[derive(Debug, PartialEq)]
pub(super) enum Read {
    /// Every image, as attachments in the order the prompt names them.
    All(Vec<Attachment>),
    /// Reading failed in a way the next look at the commands may not.
    Again,
    /// An image is missing or no image for good.
    Lost,
}

/// Why a prompt one of whose images is missing for good was refused; the iPhone keeps it as a draft.
pub(super) fn lost() -> Explained {
    Explained(t("Ein Bild des Prompts kam nicht an.").to_owned())
}

/// Reads the images of prompt `command` from its record, then carries it out and deletes the record; a failed read
/// leaves the command for the next look, one with an image missing for good is refused.
pub(super) fn with_images(cx: &Rc<State>, record: String, command: Command) {
    let Some(link) = cx.link() else {
        return;
    };
    let images = command.action.images().to_vec();
    let fields: Vec<String> = images.iter().map(|image| image.field.clone()).collect();
    let keys: Vec<&str> = fields.iter().map(String::as_str).collect();
    let back = cx.back();
    let prefix = link.prefix.clone();
    let name = record.clone();
    link.cloud.fetch(&name, &keys, move |found| {
        let read = match found {
            Ok(Some(fields)) => attach(&images, files_of(fields)),
            Ok(None) => Read::Lost,
            Err(why) => {
                ide_core::diag::report("reading the images of the iPhone's prompt", why);
                Read::Again
            }
        };
        main_soon(move || {
            back.with(|cx| took(cx, &prefix, &record, &command, read));
        });
    });
}

/// Carries out prompt `command` of record `record` with the images as `read`, or leaves it for the next look.
fn took(cx: &Rc<State>, prefix: &str, record: &str, command: &Command, read: Read) {
    match read {
        Read::All(attachments) => {
            cx.commands.backoff.borrow_mut().forget(&command.id);
            execute(cx, prefix, &command.action, attachments, Answer::new(cx, &command.id));
            delete(cx, record);
        }
        Read::Again => {
            cx.commands.backoff.borrow_mut().failed(&command.id, millis_now());
            let changed = cx.commands.ran.borrow_mut().drop_it(&command.id);
            keep_ran(cx, changed);
        }
        Read::Lost => {
            cx.commands.backoff.borrow_mut().forget(&command.id);
            Answer::new(cx, &command.id).done(Err(lost()));
            delete(cx, record);
        }
    }
}

/// The files of a record's asset fields by field, whose copies CloudKit made are taken and removed.
fn files_of(fields: ide_cloud::Fields) -> Vec<(String, io::Result<Vec<u8>>)> {
    (fields.into_iter())
        .filter_map(|(key, value)| match value {
            Value::Asset(path) => Some((key, ide_cloud::take_asset(&path))),
            _ => None,
        })
        .collect()
}

/// The `images` as attachments, their bytes taken from `files` by field.
fn attach(images: &[Image], mut files: Vec<(String, io::Result<Vec<u8>>)>) -> Read {
    let mut attached = Vec::with_capacity(images.len());
    for image in images {
        let Some(at) = files.iter().position(|(field, _)| *field == image.field) else {
            return Read::Lost;
        };
        if !image.media_type.starts_with("image/") {
            return Read::Lost;
        }
        let Ok(data) = files.swap_remove(at).1 else {
            return Read::Again;
        };
        attached.push(Attachment::Image {
            name: image.name.clone(),
            media_type: image.media_type.clone(),
            data: Arc::from(data),
        });
    }
    Read::All(attached)
}

/// The images a prompt the server handed on carries itself, as attachments; refused when one is missing.
pub(crate) fn carried(action: &Action) -> Result<Vec<Attachment>, Explained> {
    use base64::Engine;
    let images = action.images();
    let files = (images.iter())
        .filter_map(|image| {
            let data = base64::engine::general_purpose::STANDARD
                .decode(image.data.as_deref()?)
                .ok()?;
            Some((image.field.clone(), Ok(data)))
        })
        .collect();
    match attach(images, files) {
        Read::All(attachments) => Ok(attachments),
        Read::Again | Read::Lost => Err(lost()),
    }
}

#[cfg(test)]
mod tests;
