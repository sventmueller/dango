//! How a compose field takes attachments: pictures, files and text from a web page by pasting and dragging, files
//! from an open panel, and pictures read or converted off the main thread.

use std::path::{Path, PathBuf};

use dispatch2::MainThreadBound;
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

impl ComposeField {
    /// Takes pictures, files and text from a web page from a paste or a drop as attachments; whether there were any.
    pub fn take_pasteboard(&self, pasteboard: &NSPasteboard) -> bool {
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
        let pictures = paths.iter().any(|p| picture_type(p).is_some());
        let mut taken = self.take_files(paths);
        if taken.is_empty() && !pictures {
            taken.extend(outside::web_paste(pasteboard));
        }
        if taken.is_empty() && !pictures {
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
            return pictures;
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
        let picked = self.take_files(paths);
        self.push(picked);
        self.attachments_changed();
    }

    /// Attaches the files at `paths` at once, pictures read here rather than on the disk lane, as a self-test wants.
    pub fn attach_files(&self, paths: Vec<PathBuf>) {
        let (cwd, as_files) = (&self.setup.cwd, self.setup.outside_as_files);
        self.push(paths.iter().map(|path| kept(file_attachment(path), cwd, as_files)));
        self.attachments_changed();
    }

    /// The files at `paths` as attachments, but for the pictures, which are read on the disk lane and come later.
    fn take_files(&self, paths: Vec<PathBuf>) -> Vec<Attachment> {
        let (pictures, files): (Vec<PathBuf>, Vec<PathBuf>) =
            paths.into_iter().partition(|path| picture_type(path).is_some());
        let (cwd, as_files) = (self.setup.cwd.clone(), self.setup.outside_as_files);
        let attach = |path: PathBuf| kept(Attachment::File { path, lines: None }, &cwd, as_files);
        let files = files.into_iter().map(attach).collect();
        if !pictures.is_empty() {
            let read = move || {
                let attach = |path: &PathBuf| kept(file_attachment(path), &cwd, as_files);
                Some(pictures.iter().map(attach).collect())
            };
            self.take_later(&ide_core::lane::DISK, read);
        }
        files
    }

    /// Attaches the pictures `read` makes on `lane` once they are there.
    fn take_later(
        &self,
        lane: &'static ide_core::lane::Lane,
        read: impl FnOnce() -> Option<Vec<Attachment>> + Send + 'static,
    ) {
        let me = MainThreadBound::new(self.me(), self.mtm);
        self.attached.borrow_mut().arriving();
        self.attachments_changed();
        let queued = lane.ask(read, move |read| {
            main_soon(move || {
                let Some(mtm) = objc2::MainThreadMarker::new() else {
                    return;
                };
                if let Some(field) = me.get(mtm).upgrade() {
                    field.arrived(read.flatten());
                }
            });
        });
        if queued.is_err() {
            self.arrived(None);
        }
    }

    fn arrived(&self, pictures: Option<Vec<Attachment>>) {
        if pictures.is_none() {
            ide_core::diag::report("attaching a picture", "it could not be read");
            objc2_app_kit::NSBeep();
        }
        let send = self.attached.borrow_mut().arrived(pictures);
        self.attachments_changed();
        if send && let Some(hooks) = self.hooks() {
            hooks.submit();
        }
    }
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

/// The pasteboard's types that hold a picture.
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
    if let Some(media_type) = picture_type(path)
        && let Ok(data) = std::fs::read(path)
    {
        return Attachment::Image {
            name: path.file_name().map(|n| n.to_string_lossy().into_owned()),
            media_type: media_type.into(),
            data: data.into(),
        };
    }
    Attachment::File {
        path: path.to_path_buf(),
        lines: None,
    }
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
