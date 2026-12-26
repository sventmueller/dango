//! Pasting into a Markdown document as splat does: what Word or a web page put on the pasteboard as HTML or RTF
//! becomes Markdown, pictures it carries along land as files beside the document, on the server for a document of a
//! remote workspace's copy (E211); plain text stays as it is.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_document::{New, Store};

use objc2_app_kit::{NSPasteboard, NSPasteboardTypeHTML, NSPasteboardTypeRTF, NSPasteboardTypeString};
use splat_i18n::t;
use splat_import::{Converted, ImageSource, Pasted, Placement, paste_as_markdown};
use splat_markdown::commands::{self, Edit, link_destination};

use super::{apply, doc_dir, text_and_selection};
use crate::util::constant;
use crate::view::EditorTextView;

/// Pastes the rich text on `pasteboard` into `view` as Markdown; whether there was rich text to paste.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub fn rich(view: &EditorTextView, pasteboard: &NSPasteboard) -> bool {
    let read = |kind| pasteboard.dataForType(kind).map(|data| data.to_vec());
    let html = read(constant!(NSPasteboardTypeHTML)).map(|data| String::from_utf8_lossy(&data).into_owned());
    let rtf = read(constant!(NSPasteboardTypeRTF));
    if html.is_none() && rtf.is_none() {
        return false;
    }
    let plain = pasteboard
        .stringForType(constant!(NSPasteboardTypeString))
        .map(|s| s.to_string());
    let pasted = Pasted {
        html: html.as_deref(),
        rtf: rtf.as_deref(),
        plain: plain.as_deref(),
    };
    let folder = doc_dir(view);
    let store = folder.as_deref().and_then(|dir| crate::host::disk_host().store(dir));
    let mut named = BTreeSet::new();
    let mut refused = None;
    let converted = paste_as_markdown(&pasted, &mut |image| match image {
        ImageSource::Address(address) => Some((*address).to_string()),
        ImageSource::Data { mime, bytes } => folder.as_deref().and_then(|dir| match &store {
            Some(store) => send_picture(store, dir, mime, bytes, &mut named),
            None => write_picture(dir, mime, bytes).unwrap_or_else(|error| {
                refused.get_or_insert(error);
                None
            }),
        }),
    });
    if let Some(error) = refused {
        say_refused(error);
    }
    let Some(Converted { markdown, placement }) = converted else {
        return false;
    };
    let (text, sel) = text_and_selection(view);
    let edit = if placement == Placement::OwnLines {
        commands::insert_block(&text, sel, &markdown, markdown.len())
    } else {
        let end = sel.start + markdown.len();
        Edit {
            range: sel,
            replacement: markdown,
            selection: end..end,
        }
    };
    apply(view, &edit, t("Als Markdown einsetzen"));
    true
}

/// Pastes the plain text of the pasteboard, whatever else it holds.
pub(crate) fn plain(view: &EditorTextView) {
    // SAFETY: NSTextView's own action, sent with no sender, as a menu without a target would send it.
    unsafe { view.pasteAsPlainText(None) };
}

/// The extension of a picture of `mime` that Markdown shows.
fn extension(mime: &str) -> Option<&'static str> {
    match mime {
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpeg"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        _ => None,
    }
}

/// Sends a picture a paste carries along to the server, beside the document of a remote workspace's copy, under a name
/// neither the copy nor this paste has given yet; the address it has from there. The server refuses a name taken
/// there meanwhile, which the user hears of.
fn send_picture(
    store: &Arc<dyn Store>,
    dir: &Path,
    mime: &str,
    bytes: &[u8],
    named: &mut BTreeSet<PathBuf>,
) -> Option<String> {
    let extension = extension(mime)?;
    let path = (1..10_000)
        .map(|n| dir.join(splat_editor_state::files::numbered_name(t("Bild"), extension, n)))
        .find(|path| !named.contains(path) && !store.holds(path))?;
    named.insert(path.clone());
    let name = path.file_name()?.to_string_lossy().into_owned();
    let (theirs, bytes, wanted) = (store.clone(), bytes.to_vec(), path.clone());
    let queued = store.lane().ask(
        move || theirs.create(&wanted, New::File(&bytes)),
        move |made| {
            if let Some(Err(error)) = made {
                say_refused(error);
            }
        },
    );
    if queued.is_err() {
        ide_core::diag::report("sending a pasted picture to the server", path.display());
    }
    Some(link_destination(&name))
}

/// Tells the user, once the paste is through, that a picture it carried along could not be written.
fn say_refused(error: io::Error) {
    crate::util::main_on_run_loop(move || {
        if let Some(mtm) = objc2::MainThreadMarker::new() {
            use ide_core::explain::Explain;
            ide_ui_common::alert::warn(mtm, t("Sichern fehlgeschlagen"), &error.explain());
        }
    });
}

/// Writes a picture a paste carries along beside the document; the address it has from there, `None` for a picture
/// Markdown does not show.
fn write_picture(dir: &Path, mime: &str, bytes: &[u8]) -> io::Result<Option<String>> {
    let Some(extension) = extension(mime) else {
        return Ok(None);
    };
    let written = splat_editor_state::files::write_new_file(dir, t("Bild"), extension, bytes)?;
    Ok(written
        .file_name()
        .map(|name| link_destination(&name.to_string_lossy())))
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::io;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};

    use ide_core::LockIgnoringPoison;
    use ide_core::lane::Lane;
    use ide_document::{Checksum, New, Store, StoreError};

    use super::{extension, link_destination, send_picture, write_picture};

    #[test]
    fn only_pictures_markdown_shows_get_an_extension() {
        assert_eq!(extension("image/png"), Some("png"));
        assert_eq!(extension("image/jpeg"), Some("jpeg"));
        assert_eq!(extension("image/tiff"), None);
        assert_eq!(extension("IMAGE/PNG"), None);
        assert_eq!(extension("text/plain"), None);
    }

    /// A server that keeps the files it was sent in memory.
    struct Server {
        lane: Lane,
        files: Mutex<BTreeMap<PathBuf, Vec<u8>>>,
    }

    impl Store for Server {
        fn lane(&self) -> &Lane {
            &self.lane
        }

        fn write(&self, _: &Path, _: &[u8], _: Option<Checksum>) -> Result<(), StoreError> {
            panic!("a paste only makes files")
        }

        fn create(&self, path: &Path, new: New<'_>) -> io::Result<()> {
            let New::File(bytes) = new else {
                panic!("a paste makes no folder")
            };
            self.files
                .lock_ignoring_poison()
                .insert(path.to_path_buf(), bytes.to_vec());
            Ok(())
        }

        fn rename(&self, _: &Path, _: &Path) -> io::Result<()> {
            panic!("a paste renames nothing")
        }

        fn delete(&self, _: &Path) -> io::Result<()> {
            panic!("a paste deletes nothing")
        }

        fn holds(&self, path: &Path) -> bool {
            self.files.lock_ignoring_poison().contains_key(path)
        }
    }

    #[test]
    fn a_picture_pasted_into_a_remote_copy_goes_to_the_server_under_a_name_not_taken() {
        let server = Arc::new(Server {
            lane: Lane::new("test-paste-server", 1, 8),
            files: Mutex::new(BTreeMap::new()),
        });
        let store: Arc<dyn Store> = server.clone();
        let dir = Path::new("/copy/docs");
        server
            .files
            .lock_ignoring_poison()
            .insert(dir.join("Bild.png"), b"old".to_vec());
        let mut named = BTreeSet::new();
        let first = send_picture(&store, dir, "image/png", b"one", &mut named);
        let second = send_picture(&store, dir, "image/png", b"two", &mut named);
        assert_eq!(first, Some(link_destination("Bild 2.png")));
        assert_eq!(
            second,
            Some(link_destination("Bild 3.png")),
            "a name of the same paste is taken too"
        );
        assert_eq!(send_picture(&store, dir, "image/tiff", b"x", &mut named), None);
        ide_core::testing::eventually(std::time::Duration::from_secs(5), "the three pictures arrived", || {
            server.files.lock_ignoring_poison().len() >= 3
        });
        let files = server.files.lock_ignoring_poison();
        assert_eq!(files.get(&dir.join("Bild 2.png")).map(Vec::as_slice), Some(&b"one"[..]));
        assert_eq!(files.get(&dir.join("Bild 3.png")).map(Vec::as_slice), Some(&b"two"[..]));
    }

    #[test]
    fn a_pasted_picture_lands_beside_the_document_under_a_name_not_taken() {
        let dir = ide_core::testing::scratch("paste-pictures");
        assert_eq!(
            write_picture(&dir, "image/png", b"one").unwrap(),
            Some(link_destination("Bild.png"))
        );
        assert_eq!(
            write_picture(&dir, "image/png", b"two").unwrap(),
            Some(link_destination("Bild 2.png"))
        );
        assert_eq!(std::fs::read(dir.join("Bild.png")).unwrap(), b"one");
        assert_eq!(std::fs::read(dir.join("Bild 2.png")).unwrap(), b"two");
        for (mime, name) in [
            ("image/jpeg", "Bild.jpeg"),
            ("image/gif", "Bild.gif"),
            ("image/webp", "Bild.webp"),
        ] {
            assert_eq!(write_picture(&dir, mime, b"x").unwrap(), Some(link_destination(name)));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_of_a_kind_markdown_cannot_show_is_left_out() {
        let dir = ide_core::testing::scratch("paste-tiff");
        assert_eq!(write_picture(&dir, "image/tiff", b"x").unwrap(), None);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    }

    #[test]
    fn a_picture_that_cannot_be_written_is_an_error_and_one_of_another_kind_is_not() {
        let missing = std::env::temp_dir().join(format!("ide-paste-missing-{}", std::process::id()));
        let refused = write_picture(&missing, "image/png", b"x").map_err(|error| error.kind());
        assert_eq!(refused, Err(io::ErrorKind::NotFound));
        let unknown = write_picture(&missing, "image/tiff", b"x").map_err(|error| error.kind());
        assert_eq!(unknown, Ok(None), "a kind Markdown does not show is left out");
    }
}
