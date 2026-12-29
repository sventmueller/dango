//! How a compose field takes attachments: pictures, files and text from a web page by pasting and dragging, files
//! from an open panel, all read, classified or converted off the main thread.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use dispatch2::MainThreadBound;
use ide_core::small_file::{self, Links};
use ide_thread::Attachment;
use objc2::ClassType;
use objc2_app_kit::{
    NSModalResponseOK, NSOpenPanel, NSPasteboard, NSPasteboardType, NSPasteboardTypePNG, NSPasteboardTypeTIFF,
};
use objc2_foundation::{NSArray, NSDictionary, NSURL};

use super::ComposeField;
use crate::outside;
use ide_ui_common::constant;
use ide_ui_common::util::{main_soon, ns};
use splat_i18n::t;

impl ComposeField {
    /// Takes pictures, files and text from a web page from a paste or a drop as attachments; whether there were any.
    pub fn take_pasteboard(&self, pasteboard: &NSPasteboard) -> bool {
        if self.hooks().is_some_and(|hooks| !hooks.takes_attachments()) {
            return false;
        }
        let classes = NSArray::from_slice(&[NSURL::class()]);
        // SAFETY: Reading NSURL objects with no options returns NSURLs, as the class list asks.
        let urls = unsafe { pasteboard.readObjectsForClasses_options(&classes, Some(&NSDictionary::new())) };
        let paths: Vec<PathBuf> = urls
            .iter()
            .flat_map(|a| a.iter())
            .filter_map(|object| {
                let url = object.downcast_ref::<NSURL>().filter(|u| u.isFileURL())?;
                Some(PathBuf::from(url.path()?.to_string()))
            })
            .collect();
        if !paths.is_empty() {
            self.take_files(paths);
            return true;
        }
        let mut taken: Vec<Attachment> = outside::web_paste(pasteboard).into_iter().collect();
        if taken.is_empty() {
            for kind in image_types() {
                if let Some(data) = pasteboard.dataForType(kind) {
                    let data = data.to_vec();
                    if !is_png(&data) {
                        // Converting can take seconds.
                        let convert = move || as_png(&data).map(|png| vec![pasted_picture(png)]);
                        self.take_later(&ide_core::lane::WORK, convert);
                        return true;
                    }
                    taken.push(pasted_picture(data));
                    break;
                }
            }
        }
        if taken.is_empty() {
            return false;
        }
        self.push(taken);
        self.attachments_changed();
        true
    }

    /// The `+` button: files and pictures from an open panel.
    pub fn attach(&self) {
        let panel = NSOpenPanel::openPanel(self.mtm);
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(false);
        panel.setAllowsMultipleSelection(true);
        panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&ns(&self.setup.cwd.to_string_lossy()))));
        if panel.runModal() != NSModalResponseOK {
            return;
        }
        let paths = panel
            .URLs()
            .iter()
            .filter_map(|u| u.path())
            .map(|p| PathBuf::from(p.to_string()))
            .collect();
        self.take_files(paths);
    }

    /// Attaches the files at `paths` at once, read here rather than on the disk lane, as a self-test wants.
    pub fn attach_files(&self, paths: Vec<PathBuf>) {
        self.push(files(&paths, &self.setup.cwd, self.setup.outside_as_files));
        self.attachments_changed();
    }

    /// Attaches `attachment` once [`outside::classify`] has looked on the disk whether it lies outside the project.
    pub fn attach_classified(&self, attachment: Attachment) {
        let cwd = self.setup.cwd.clone();
        self.take_later(&ide_core::lane::READS, move || {
            Some(vec![outside::classify(attachment, &cwd)])
        });
    }

    /// Attaches the files at `paths` in their order once the read lane has read them, as a stalled volume may take
    /// minutes.
    fn take_files(&self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let (cwd, as_files) = (self.setup.cwd.clone(), self.setup.outside_as_files);
        self.take_later(&ide_core::lane::READS, move || Some(files(&paths, &cwd, as_files)));
    }

    /// Attaches what `read` makes on `lane` once it is there, in the place the attachments have now.
    fn take_later(
        &self,
        lane: &'static ide_core::lane::Lane,
        read: impl FnOnce() -> Option<Vec<Attachment>> + Send + 'static,
    ) {
        let me = MainThreadBound::new(self.me(), self.mtm);
        let id = self.attached.borrow_mut().arriving();
        self.attachments_changed();
        let queued = lane.ask(read, move |read| {
            main_soon(move || {
                let Some(mtm) = objc2::MainThreadMarker::new() else {
                    return;
                };
                if let Some(field) = me.get(mtm).upgrade() {
                    field.arrived(id, read.flatten());
                }
            });
        });
        if queued.is_err() {
            self.arrived(id, None);
        }
    }

    fn arrived(&self, id: u64, attachments: Option<Vec<Attachment>>) {
        if attachments.is_none() {
            ide_core::diag::report("attaching a file or picture", "it could not be read");
            ide_ui_common::alert::notice(
                self.mtm,
                "unread-attachment",
                t("Der Anhang ließ sich nicht hinzufügen."),
                t("Die Datei oder das Bild ließ sich nicht lesen."),
            );
        }
        let send = self.attached.borrow_mut().arrived(id, attachments);
        self.attachments_changed();
        if send && let Some(hooks) = self.hooks() {
            hooks.submit();
        }
    }
}

/// The files at `paths` as the field keeps them, in their order; it reads the disk.
fn files(paths: &[PathBuf], cwd: &Path, as_files: bool) -> Vec<Attachment> {
    paths
        .iter()
        .map(|path| kept(file_attachment(path), cwd, as_files))
        .collect()
}

/// `attachment` as the field keeps it: a file outside the project at `cwd` goes along as outside text, unless the
/// field keeps such files `as_files`.
fn kept(attachment: Attachment, cwd: &Path, as_files: bool) -> Attachment {
    if as_files {
        attachment
    } else {
        outside::classify(attachment, cwd)
    }
}

fn image_types() -> [&'static NSPasteboardType; 2] {
    [constant!(NSPasteboardTypePNG), constant!(NSPasteboardTypeTIFF)]
}

/// The media type of the picture at `path`, by its extension; `None` for any other file.
fn picture_type(path: &Path) -> Option<&'static str> {
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

/// A file as an attachment: pictures as images, read from disk, anything else as a mention of its path.
fn file_attachment(path: &Path) -> Attachment {
    if let Some(media_type) = picture_type(path) {
        match picture(path) {
            Ok(data) => {
                return Attachment::Image {
                    name: path.file_name().map(|n| n.to_string_lossy().into_owned()),
                    media_type: media_type.into(),
                    data,
                };
            }
            Err(error) => ide_core::diag::report("attaching a picture by its path instead of its bytes", error),
        }
    }
    Attachment::File {
        path: path.to_path_buf(),
        lines: None,
    }
}

/// The bytes of the regular file `path`, refused rather than cut when its size changes while it is read.
fn picture(path: &Path) -> io::Result<Arc<[u8]>> {
    let (mut file, length) = small_file::open(path, Links::Follow)?;
    let length = usize::try_from(length).map_err(|_| io::Error::from(io::ErrorKind::FileTooLarge))?;
    // Collecting an iterator of known length allocates the shared slice once, where `Arc::from(Vec)` would copy it.
    let mut data: Arc<[u8]> = std::iter::repeat_n(0, length).collect();
    let buffer = Arc::get_mut(&mut data).ok_or(io::ErrorKind::Other)?;
    file.read_exact(buffer)?;
    if file.read(&mut [0])? != 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(data)
}

fn is_png(data: &[u8]) -> bool {
    data.starts_with(b"\x89PNG")
}

fn pasted_picture(png: Vec<u8>) -> Attachment {
    Attachment::Image {
        name: None,
        media_type: "image/png".into(),
        data: png.into(),
    }
}

/// Pasted picture data as PNG, converted by the sandboxed decoding service.
fn as_png(data: &[u8]) -> Option<Vec<u8>> {
    if is_png(data) {
        return Some(data.to_vec());
    }
    splat_decoder::png_of_pasted_tiff(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasted_png_stays_as_it_is_and_other_pictures_are_not_decoded_in_the_app() {
        let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        assert_eq!(as_png(&png), Some(png.to_vec()), "PNG data stays as it is");
        let gif = [
            0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x01, 0x00, 0x01, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff,
            0xff, 0x21, 0xf9, 0x04, 0x01, 0x00, 0x00, 0x00, 0x00, 0x2c, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00,
            0x00, 0x02, 0x02, 0x44, 0x01, 0x00, 0x3b,
        ];
        assert_eq!(
            as_png(&gif),
            None,
            "a test binary has no bundle and so no decoding service, and the app converts nothing itself"
        );
        assert_eq!(as_png(b"not a picture"), None);
    }

    #[test]
    fn pictures_attach_as_images_and_other_files_as_paths() {
        let dir = ide_core::testing::scratch("attach");
        let picture = dir.join("shot.png");
        std::fs::write(&picture, [0x89, b'P', b'N', b'G']).unwrap();
        assert!(matches!(file_attachment(&picture), Attachment::Image { .. }));
        assert!(matches!(file_attachment(&dir.join("main.rs")), Attachment::File { .. }));
    }

    #[test]
    fn dropped_files_and_pictures_keep_their_order_and_outside_text_its_mark() {
        let base = ide_core::testing::scratch("attach-order");
        let project = base.join("project");
        std::fs::create_dir_all(&project).unwrap();
        let (inside, shot, notes, photo) = (
            project.join("main.rs"),
            project.join("shot.png"),
            base.join("notes.md"),
            base.join("photo.jpg"),
        );
        std::fs::write(&inside, "fn main() {}\n").unwrap();
        std::fs::write(&shot, [0x89, b'P', b'N', b'G']).unwrap();
        std::fs::write(&notes, "outside\n").unwrap();
        std::fs::write(&photo, [0xff, 0xd8, 0xff]).unwrap();
        let taken = files(&[shot, inside.clone(), notes, photo], &project, false);
        assert!(matches!(&taken[0], Attachment::Image { data, .. } if data[..] == [0x89, b'P', b'N', b'G']));
        assert_eq!(
            taken[1],
            Attachment::File {
                path: inside,
                lines: None
            }
        );
        assert!(matches!(&taken[2], Attachment::External { text, .. } if text == "outside\n"));
        assert!(matches!(&taken[3], Attachment::Image { media_type, .. } if media_type == "image/jpeg"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_picture_that_is_a_named_pipe_is_refused_without_waiting_for_a_writer() {
        let dir = ide_core::testing::scratch("attach-fifo");
        let path = dir.join("slow.png");
        ide_core::testing::named_pipe(&path);
        let (sender, receiver) = std::sync::mpsc::channel();
        let read = path.clone();
        std::thread::spawn(move || sender.send(file_attachment(&read)));
        let taken = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the read waited for a writer");
        assert_eq!(
            taken,
            Attachment::File { path, lines: None },
            "the agent reads it itself"
        );
    }

    #[test]
    fn a_file_outside_the_project_stays_a_file_where_the_field_keeps_files() {
        let base = ide_core::testing::scratch("attach-outside");
        let project = base.join("project");
        std::fs::create_dir_all(&project).unwrap();
        let notes = base.join("notes.md");
        std::fs::write(&notes, "spec\n").unwrap();
        let file = Attachment::File {
            path: notes.clone(),
            lines: None,
        };
        assert_eq!(kept(file.clone(), &project, true), file);
        assert!(matches!(kept(file, &project, false), Attachment::External { .. }));
        let _ = std::fs::remove_dir_all(&base);
    }
}
