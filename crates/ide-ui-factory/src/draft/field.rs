//! The description of a draft with the files it brings along (E219): the AI tab's composer without its agent, where a
//! file of the project stays a reference and anything from outside, a pasted picture or a pasted text becomes a copy
//! in the draft's folder.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_thread::Attachment;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSBox, NSView};
use objc2_foundation::NSSize;
use splat_i18n::t;

use super::DraftTab;
use crate::KeptFile;
use crate::host::{DescriptionField, FieldOwner, host};
use crate::model::draft::DraftFile;
use ide_ui_common::build;
use ide_ui_common::paint;

/// Tells the tab about every change of text or files.
struct Owner {
    tab: objc2::rc::Weak<DraftTab>,
    /// The tab puts the draft into the field, which is no change of the user's.
    quiet: Cell<bool>,
}

impl FieldOwner for Owner {
    fn changed(&self) {
        if self.quiet.get() {
            return;
        }
        if let Some(tab) = self.tab.load() {
            tab.changed();
        }
    }
}

/// What tells an attachment apart, so a copy is made once.
fn key(attachment: &Attachment) -> Option<String> {
    let hashed = |bytes: &[u8]| {
        let mut hasher = DefaultHasher::new();
        bytes.hash(&mut hasher);
        hasher.finish()
    };
    match attachment {
        Attachment::File { path, .. } | Attachment::Selection { path, .. } => Some(path.to_string_lossy().into_owned()),
        Attachment::Image { data, .. } => Some(format!("image:{:x}", hashed(data))),
        Attachment::External { text, .. } => Some(format!("text:{:x}", hashed(text.as_bytes()))),
        Attachment::Unknown(_) => None,
    }
}

pub(super) struct Description {
    field: Rc<dyn DescriptionField>,
    /// The text field's frame, which shows where the description goes.
    frame: Retained<NSBox>,
    /// Keeps the owner the field holds weakly.
    owner: Rc<Owner>,
    /// The draft's file of each attachment seen, by its key.
    kept: RefCell<BTreeMap<String, DraftFile>>,
    /// The attachments the app copies into the draft's folder now, by their key.
    copying: RefCell<BTreeSet<String>>,
    /// The attachments the app could not copy, which are not tried again until the user took them out.
    failed: RefCell<BTreeSet<String>>,
    /// The files are being read for the draft, which takes in a copy that came at once itself.
    reading: Cell<bool>,
}

impl Description {
    pub(super) fn new(mtm: MainThreadMarker, tab: &DraftTab) -> Description {
        let owner = Rc::new(Owner {
            tab: objc2::rc::Weak::from(tab),
            quiet: Cell::new(false),
        });
        let weak: std::rc::Weak<dyn FieldOwner> = Rc::downgrade(&(owner.clone() as Rc<dyn FieldOwner>));
        let field = host().description_field(
            mtm,
            tab.window_of().id(),
            tab.root(),
            t("Was soll entstehen? Dateien und Bilder kannst du hineinziehen oder einfügen."),
            weak,
        );
        field.set_label(t("Beschreibung"));
        let frame = build::bare_box(mtm);
        frame.setFillColor(&paint::editor());
        frame.setBorderColor(&paint::border());
        frame.setBorderWidth(1.0);
        ide_ui_common::ui_size::keep(&*frame, ide_ui_common::ui_size::Aspect::Layout, |frame| {
            frame.setCornerRadius(ide_ui_common::ui_size::scaled(6.0));
            frame.setContentViewMargins(NSSize::new(
                ide_ui_common::ui_size::scaled(8.0),
                ide_ui_common::ui_size::scaled(8.0),
            ));
        });
        // NSBox sizes its content view by autoresizing, so the field is pinned inside it rather than made the content.
        if let Some(content) = frame.contentView() {
            content.addSubview(field.view());
            ide_ui_common::util::auto_layout(&[field.view()]);
            ide_ui_common::util::pin_edges(field.view(), &content);
        }
        Description {
            field,
            frame,
            owner,
            kept: RefCell::new(BTreeMap::new()),
            copying: RefCell::default(),
            failed: RefCell::default(),
            reading: Cell::new(false),
        }
    }

    pub(super) fn view(&self) -> &NSView {
        &self.frame
    }

    /// Lets the user pick files and pictures to bring along.
    pub(super) fn attach(&self) {
        self.field.attach();
    }

    pub(super) fn text(&self) -> String {
        self.field.text()
    }

    /// Shows `text` with `files` of the draft in the folder `root`.
    pub(super) fn set(&self, root: &Path, text: &str, files: &[DraftFile]) {
        let mut kept = self.kept.borrow_mut();
        let attachments = files
            .iter()
            .map(|file| {
                let path = file.on_disk(root);
                kept.insert(path.to_string_lossy().into_owned(), file.clone());
                Attachment::File { path, lines: None }
            })
            .collect();
        drop(kept);
        self.owner.quiet.set(true);
        self.field.set_text(text);
        self.field.set_attachments(attachments);
        self.owner.quiet.set(false);
    }

    /// Whether files are still read into the field or copied into the draft's folder, which a start waits for.
    pub(super) fn arriving(&self) -> bool {
        self.field.arriving() || self.copying()
    }

    /// Whether the app still copies files into the draft's folder.
    pub(super) fn copying(&self) -> bool {
        !self.copying.borrow().is_empty()
    }

    /// The names of the attachments the app could not copy, so the draft goes without them.
    pub(super) fn missing(&self) -> Vec<String> {
        let failed = self.failed.borrow();
        (self.field.attachments().iter())
            .filter(|attachment| key(attachment).is_some_and(|key| failed.contains(&key)))
            .map(name)
            .collect()
    }

    /// The copy of the attachment `key` came, or none could be made; whether the draft is to read its files again.
    pub(super) fn copied(&self, key: &str, path: Option<PathBuf>) -> bool {
        self.copying.borrow_mut().remove(key);
        match path {
            Some(path) => {
                self.kept.borrow_mut().insert(key.to_string(), DraftFile::Copy { path });
            }
            None => {
                self.failed.borrow_mut().insert(key.to_string());
            }
        }
        !self.reading.get()
    }

    #[cfg(feature = "selftest")]
    pub(super) fn set_text(&self, text: &str) {
        self.field.set_text(text);
    }

    #[cfg(feature = "selftest")]
    pub(super) fn take_pasteboard(&self, pasteboard: &objc2_app_kit::NSPasteboard) -> bool {
        self.field.take_pasteboard(pasteboard)
    }

    #[cfg(feature = "selftest")]
    pub(super) fn forget_files(&self) {
        self.field.set_attachments(Vec::new());
    }

    /// The draft's files for the field's attachments; what comes from outside the project is copied into the draft's
    /// folder the first time it shows up, and joins once the copy came.
    pub(super) fn files(&self, tab: &DraftTab) -> Vec<DraftFile> {
        let root = tab.root();
        let mut files = Vec::new();
        self.reading.set(true);
        let attachments = self.field.attachments();
        let there: BTreeSet<String> = attachments.iter().filter_map(key).collect();
        self.failed.borrow_mut().retain(|key| there.contains(key));
        for attachment in attachments {
            let Some(key) = key(&attachment) else { continue };
            if let Some(file) = self.kept.borrow().get(&key) {
                files.push(file.clone());
                continue;
            }
            match placed(&attachment, root) {
                Ok(file) => {
                    self.kept.borrow_mut().insert(key, file.clone());
                    files.push(file);
                }
                Err(Some(copy)) => {
                    self.copy(tab, key.clone(), copy);
                    files.extend(self.kept.borrow().get(&key).cloned());
                }
                Err(None) => {}
            }
        }
        self.reading.set(false);
        files.dedup();
        files
    }

    /// Has the app copy `file`, the attachment `key`, into the draft's folder, once.
    fn copy(&self, tab: &DraftTab, key: String, file: KeptFile) {
        if self.failed.borrow().contains(&key) || !self.copying.borrow_mut().insert(key.clone()) {
            return;
        }
        let back = objc2::rc::Weak::from(tab);
        let then = Box::new(move |path: Option<PathBuf>| {
            if let Some(tab) = back.load() {
                tab.copied(&key, path);
            }
        });
        host().factory(tab.root()).keep_file(tab.id(), file, then);
    }
}

/// The draft's file for `attachment` where it lies in the project at `root`; else what the app is to copy into the
/// draft's folder, none for what cannot come along.
fn placed(attachment: &Attachment, root: &Path) -> Result<DraftFile, Option<KeptFile>> {
    match attachment {
        Attachment::File { path, .. } | Attachment::Selection { path, .. } => {
            let mut copy = None;
            DraftFile::of(path, root, || {
                copy = Some(KeptFile::File(path.clone()));
                None
            })
            .ok_or(copy)
        }
        Attachment::Image { name, media_type, data } => {
            let name = name.clone().unwrap_or_else(|| picture_name(media_type));
            Err(Some(KeptFile::Picture {
                name,
                data: data.to_vec(),
            }))
        }
        Attachment::External { label, text, .. } => Err(Some(KeptFile::Picture {
            name: text_name(label),
            data: text.clone().into_bytes(),
        })),
        Attachment::Unknown(_) => Err(None),
    }
}

/// What the user knows `attachment` by.
fn name(attachment: &Attachment) -> String {
    match attachment {
        Attachment::File { path, .. } | Attachment::Selection { path, .. } => path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        ),
        Attachment::Image { name, media_type, .. } => name.clone().unwrap_or_else(|| picture_name(media_type)),
        Attachment::External { label, .. } => label.clone(),
        Attachment::Unknown(_) => String::new(),
    }
}

fn picture_name(media_type: &str) -> String {
    let extension = media_type.rsplit('/').next().filter(|x| !x.is_empty()).unwrap_or("png");
    format!("pasted.{extension}")
}

fn text_name(label: &str) -> String {
    format!(
        "{}.txt",
        PathBuf::from(label)
            .file_stem()
            .map_or_else(|| "text".to_string(), |s| s.to_string_lossy().into_owned())
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn image(name: Option<&str>, media_type: &str, data: &[u8]) -> Attachment {
        Attachment::Image {
            name: name.map(str::to_string),
            media_type: media_type.to_string(),
            data: Arc::from(data),
        }
    }

    fn external(label: &str, text: &str) -> Attachment {
        Attachment::External {
            label: label.to_string(),
            source: "the output of the terminal \"zsh\"".to_string(),
            text: text.to_string(),
        }
    }

    #[test]
    fn a_file_and_a_selection_of_it_are_one_attachment() {
        let file = Attachment::File {
            path: PathBuf::from("/p/src/main.rs"),
            lines: None,
        };
        let selection = Attachment::Selection {
            path: PathBuf::from("/p/src/main.rs"),
            lines: (3, 9),
            text: "fn main() {}".to_string(),
        };
        assert_eq!(key(&file), Some("/p/src/main.rs".to_string()));
        assert_eq!(key(&file), key(&selection));
    }

    #[test]
    fn a_picture_is_told_apart_by_its_bytes_alone() {
        let first = key(&image(Some("a.png"), "image/png", b"one"));
        assert_eq!(first, key(&image(None, "image/jpeg", b"one")));
        assert_ne!(first, key(&image(Some("a.png"), "image/png", b"two")));
        assert!(first.is_some_and(|k| k.starts_with("image:")));
    }

    #[test]
    fn a_pasted_text_is_told_apart_by_its_text_not_its_label() {
        assert_eq!(key(&external("zsh", "ok")), key(&external("Terminal", "ok")));
        assert_ne!(key(&external("zsh", "ok")), key(&external("zsh", "failed")));
    }

    #[test]
    fn a_picture_and_a_text_of_the_same_bytes_stay_apart() {
        assert_ne!(key(&image(None, "image/png", b"same")), key(&external("x", "same")));
    }

    #[test]
    fn a_pasted_picture_is_named_by_its_media_type() {
        assert_eq!(picture_name("image/png"), "pasted.png");
        assert_eq!(picture_name("image/jpeg"), "pasted.jpeg");
        assert_eq!(picture_name("tiff"), "pasted.tiff");
    }

    #[test]
    fn a_picture_without_a_subtype_becomes_a_png() {
        assert_eq!(picture_name("image/"), "pasted.png");
        assert_eq!(picture_name(""), "pasted.png");
    }

    #[test]
    fn an_attachment_that_did_not_come_along_is_named_as_the_user_knows_it() {
        let file = Attachment::File {
            path: PathBuf::from("/tmp/spec.pdf"),
            lines: None,
        };
        assert_eq!(name(&file), "spec.pdf");
        assert_eq!(name(&image(Some("shot.png"), "image/png", b"x")), "shot.png");
        assert_eq!(name(&image(None, "image/png", b"x")), "pasted.png");
        assert_eq!(name(&external("Terminal", "ok")), "Terminal");
    }

    #[test]
    fn a_pasted_text_is_named_by_its_label_without_extension() {
        assert_eq!(text_name("Terminal zsh"), "Terminal zsh.txt");
        assert_eq!(text_name("page.html"), "page.txt");
        assert_eq!(text_name("logs/build.log"), "build.txt");
    }

    #[test]
    fn a_label_without_a_name_falls_back_to_text() {
        assert_eq!(text_name(""), "text.txt");
        assert_eq!(text_name(".."), "text.txt");
        assert_eq!(text_name("/"), "text.txt");
    }
}
