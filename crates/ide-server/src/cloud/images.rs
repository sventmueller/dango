//! The images of a prompt from the iPhone as attachments for a server session: over iCloud the files of its command
//! record's asset fields, on the direct way the bytes the command carries itself.

use std::sync::Arc;

use base64::Engine;
use ide_cloud::{Fields, Value};
use ide_companion::{Action, Image};
use ide_thread::Attachment;
use splat_i18n::t;

use super::carry::Handled;

/// Files by the field of the image they belong to.
pub(crate) type Files = Vec<(String, Vec<u8>)>;

/// The asset fields of the command record that hold the images of `action`.
pub(crate) fn fields(action: &Action) -> Vec<String> {
    action.images().iter().map(|image| image.field.clone()).collect()
}

/// The files of the record's `found` fields by field, whose asset copies it deletes; `None` when one of them could not
/// be read now, so the prompt waits for the next round rather than counting an image as lost (F21).
pub(crate) fn from_record(found: Fields) -> Option<Files> {
    let mut files = Files::new();
    for (key, value) in found {
        let Value::Asset(path) = value else {
            continue;
        };
        match ide_cloud::take_asset(&path) {
            Ok(data) => files.push((key, data)),
            Err(error) => {
                eprintln!("ide-server: iCloud: an image of a prompt was not read: {error}");
                return None;
            }
        }
    }
    Some(files)
}

/// Whether `files` holds a file for every image `action` announces (E418).
pub(crate) fn complete(action: &Action, files: &Files) -> bool {
    (action.images().iter()).all(|image| files.iter().any(|(field, _)| *field == image.field))
}

/// The refusal of a prompt one of whose images did not come, which the iPhone keeps as a draft (E418).
pub(crate) fn lost() -> Handled {
    Handled::Refused(t("Ein Bild des Prompts kam nicht an.").to_owned())
}

/// The files of the images `action` carries itself, by field.
pub(crate) fn inline(action: &Action) -> Files {
    (action.images().iter())
        .filter_map(|image| {
            let data = base64::engine::general_purpose::STANDARD
                .decode(image.data.as_deref()?)
                .ok()?;
            Some((image.field.clone(), data))
        })
        .collect()
}

/// `action` with the bytes of its images from `files` carried in the command, as a Mac client takes them.
pub(crate) fn carry(action: &mut Action, files: &Files) {
    for image in action.images_mut() {
        if let Some((_, data)) = files.iter().find(|(field, _)| *field == image.field) {
            image.data = Some(base64::engine::general_purpose::STANDARD.encode(data));
        }
    }
}

/// The images of `action` as attachments, their bytes taken from `files` by field.
pub(crate) fn attachments(action: &Action, files: Files) -> Vec<Attachment> {
    of_files(action.images(), files)
}

/// `images` as attachments, their bytes taken from `files` by field; one of another media type or without bytes is
/// left out.
fn of_files(images: &[Image], mut files: Files) -> Vec<Attachment> {
    (images.iter())
        .filter(|image| image.media_type.starts_with("image/"))
        .filter_map(|image| {
            let at = files.iter().position(|(field, _)| *field == image.field)?;
            let (_, data) = files.swap_remove(at);
            Some(Attachment::Image {
                name: image.name.clone(),
                media_type: image.media_type.clone(),
                data: Arc::from(data),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(field: &str, media_type: &str, data: Option<&[u8]>) -> Image {
        Image {
            name: None,
            media_type: media_type.into(),
            field: field.into(),
            data: data.map(|bytes| base64::engine::general_purpose::STANDARD.encode(bytes)),
        }
    }

    fn prompt(images: Vec<Image>) -> Action {
        Action::Prompt {
            session: "p-a1".into(),
            text: "look".into(),
            images,
        }
    }

    fn bytes(attachment: &Attachment) -> &[u8] {
        match attachment {
            Attachment::Image { data, .. } => data,
            _ => &[],
        }
    }

    #[test]
    fn a_prompt_s_images_come_from_its_record_or_from_the_command_itself() {
        let scratch = ide_core::testing::Scratch::new("server-prompt-images");
        let asset = scratch.path().join("asset");
        std::fs::write(&asset, b"jpeg").unwrap();
        let action = prompt(vec![
            image("image0", "image/jpeg", None),
            image("image1", "text/html", None),
            image("image2", "image/jpeg", None),
        ]);
        assert_eq!(fields(&action), ["image0", "image1", "image2"]);
        let found = vec![
            ("image0".to_owned(), Value::Asset(asset.clone())),
            ("image1".to_owned(), Value::Text("not a file".into())),
        ];
        let files = from_record(found).expect("every asset reads");
        assert!(!asset.exists(), "the asset's copy is gone");
        let unread = vec![("image2".to_owned(), Value::Asset(scratch.path().join("not-yet")))];
        assert_eq!(
            from_record(unread),
            None,
            "an asset that does not read now waits for the next round (F21)"
        );
        let read = attachments(&action, files.clone());
        assert_eq!(read.len(), 1, "the HTML and the missing file are left out");
        assert_eq!(bytes(&read[0]), b"jpeg");

        let mut forwarded = action.clone();
        carry(&mut forwarded, &files);
        assert_eq!(inline(&forwarded), files, "a Mac client reads them from the command");

        let carried = prompt(vec![
            image("image0", "image/jpeg", Some(b"inline")),
            image("image1", "image/jpeg", None),
        ]);
        let read = attachments(&carried, inline(&carried));
        assert_eq!(read.len(), 1);
        assert_eq!(bytes(&read[0]), b"inline");
        assert!(inline(&Action::Stop { session: "p-a1".into() }).is_empty());
        let opened = Action::NewThread {
            workspace: "p-w1".into(),
            agent: "claude".into(),
            prompt: Some(String::new()),
            images: vec![image("image0", "image/jpeg", Some(b"first"))],
        };
        let read = attachments(&opened, inline(&opened));
        assert_eq!(
            read.iter().map(bytes).collect::<Vec<_>>(),
            [b"first"],
            "a new thread's too"
        );
    }

    #[test]
    fn a_prompt_is_complete_only_with_a_file_for_every_image_it_announces() {
        let action = prompt(vec![
            image("image0", "image/jpeg", Some(b"a")),
            image("image1", "image/jpeg", None),
        ]);
        assert!(!complete(&action, &inline(&action)), "the second image has no bytes");
        let both = vec![
            ("image0".to_owned(), b"a".to_vec()),
            ("image1".to_owned(), b"b".to_vec()),
        ];
        assert!(complete(&action, &both));
        assert!(complete(&prompt(Vec::new()), &Vec::new()));
        assert!(complete(&Action::Stop { session: "p-a1".into() }, &Vec::new()));
    }
}
