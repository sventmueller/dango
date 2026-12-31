//! What is attached in the message field as it goes to the server, which may be another machine and gets the content.

use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ide_central::drafts::{enclosed, name_of};
use ide_central::wire::{SAID_BYTES, SAID_FILES, SaidFile};
use ide_core::explain::Explained;
use ide_thread::Attachment;
use splat_i18n::t;

fn too_much() -> Explained {
    let why = t("Die Anhänge sind zu groß. Zusammen dürfen es 18 MB in höchstens 20 Dateien sein.");
    Explained(why.to_owned())
}

/// `attachments` with their contents, which reads the disk.
pub(super) fn encoded(attachments: Vec<Attachment>) -> Result<Vec<SaidFile>, Explained> {
    ide_core::main_guard::blocking("reading the files of a message");
    if attachments.len() > SAID_FILES {
        return Err(too_much());
    }
    let mut room = SAID_BYTES;
    let mut files = Vec::new();
    for attachment in attachments {
        let (name, content) = content(attachment, room)?;
        room = room.checked_sub(content.len() as u64).ok_or_else(too_much)?;
        files.push(SaidFile {
            name,
            content: STANDARD.encode(content),
        });
    }
    Ok(files)
}

/// The name and content of `attachment`, a file on the disk with no more than `room` bytes.
fn content(attachment: Attachment, room: u64) -> Result<(String, Vec<u8>), Explained> {
    Ok(match attachment {
        Attachment::Image { name, media_type, data } => {
            let ending = media_type.rsplit('/').next().unwrap_or_default();
            let name = name.unwrap_or_else(|| format!("{}.{ending}", t("Bild")));
            (name, data.to_vec())
        }
        Attachment::File { path, .. } => enclosed(&path, room)?,
        Attachment::Selection { path, text, .. } => (name_of(&path)?, text.into_bytes()),
        Attachment::External { label, source, text } => {
            let name = label.replace(['/', ':'], "-");
            (
                name_of(Path::new(&format!("{name}.txt")))?,
                format!("[{source}]\n\n{text}").into_bytes(),
            )
        }
        Attachment::Unknown(_) => {
            let why = t("Dieser Eintrag braucht eine neuere Version der App.");
            return Err(Explained(why.to_owned()));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(name: Option<&str>, bytes: usize) -> Attachment {
        Attachment::Image {
            name: name.map(str::to_owned),
            media_type: "image/png".into(),
            data: vec![0; bytes].into(),
        }
    }

    #[test]
    fn everything_the_field_takes_goes_as_a_file_with_its_content() {
        let folder = ide_core::testing::scratch("central-say");
        let path = folder.join("a.pdf");
        std::fs::write(&path, b"Hallo").expect("written");
        let page = Attachment::External {
            label: "Text von a/b".into(),
            source: "a page".into(),
            text: "Hi".into(),
        };
        let files = encoded(vec![
            picture(None, 3),
            picture(Some("shot.png"), 0),
            Attachment::File { path, lines: None },
            page,
        ])
        .expect("the files");
        let named: Vec<_> = files.iter().map(|file| file.name.clone()).collect();
        let pasted = format!("{}.png", t("Bild"));
        assert_eq!(named, [pasted.as_str(), "shot.png", "a.pdf", "Text von a-b.txt"]);
        assert_eq!(
            (files[0].content.as_str(), files[2].content.as_str()),
            ("AAAA", "SGFsbG8=")
        );
        assert_eq!(files[3].content, STANDARD.encode("[a page]\n\nHi"));
    }

    #[test]
    fn more_than_the_server_takes_does_not_leave_the_mac() {
        let most = usize::try_from(SAID_BYTES).expect("a length");
        assert!(encoded(vec![picture(None, most)]).is_ok());
        assert!(encoded(vec![picture(None, most), picture(None, 1)]).is_err());
        assert!(encoded(vec![picture(None, 0); SAID_FILES + 1]).is_err());
        let gone = Attachment::File {
            path: "/nowhere/a.txt".into(),
            lines: None,
        };
        assert!(encoded(vec![gone]).is_err());
    }
}
