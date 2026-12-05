//! The description of a draft with the files it brings along (E219): the AI tab's composer without its agent, where a
//! file of the project stays a reference and anything from outside, a pasted picture or a pasted text becomes a copy
//! in the draft's folder.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_thread::Attachment;
use ide_ui_agent::{ComposeField, ComposerOwner, ComposerSetup};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSBox, NSBoxType, NSColor, NSTitlePosition, NSView};
use objc2_foundation::NSSize;
use splat_i18n::t;

use super::DraftTab;
use crate::KeptFile;
use crate::host::host;
use crate::model::draft::DraftFile;

/// Tells the tab about every change of text or files.
struct Owner {
    tab: objc2::rc::Weak<DraftTab>,
    /// The tab puts the draft into the field, which is no change of the user's.
    quiet: Cell<bool>,
}

impl ComposerOwner for Owner {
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
        #[expect(unreachable_patterns, reason = "the enum may grow")]
        _ => None,
    }
}

pub(super) struct Description {
    field: Rc<ComposeField>,
    /// The text field's frame, which shows where the description goes.
    frame: Retained<NSBox>,
    /// Keeps the owner the field holds weakly.
    owner: Rc<Owner>,
    /// The draft's file of each attachment seen, by its key.
    kept: RefCell<BTreeMap<String, DraftFile>>,
}

impl Description {
    pub(super) fn new(mtm: MainThreadMarker, tab: &DraftTab) -> Description {
        let owner = Rc::new(Owner {
            tab: objc2::rc::Weak::from(tab),
            quiet: Cell::new(false),
        });
        let weak: std::rc::Weak<dyn ComposerOwner> = Rc::downgrade(&(owner.clone() as Rc<dyn ComposerOwner>));
        let setup = ComposerSetup {
            cwd: tab.root().to_path_buf(),
            workspace: Some(tab.window_of().id()),
            return_sends: false,
            placeholder: t("Was soll entstehen? Dateien und Bilder kannst du hineinziehen oder einfügen.").into(),
            outside_as_files: true,
            markdown: true,
        };
        let field = ComposeField::new(mtm, setup, weak);
        field.set_label(t("Beschreibung"));
        let frame = NSBox::new(mtm);
        frame.setBoxType(NSBoxType::Custom);
        frame.setTitlePosition(NSTitlePosition::NoTitle);
        frame.setFillColor(&NSColor::textBackgroundColor());
        frame.setBorderColor(&NSColor::separatorColor());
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

    /// The draft's files for the field's attachments, copying what comes from outside the project into the draft's
    /// folder the first time it shows up.
    pub(super) fn files(&self, tab: &DraftTab) -> Vec<DraftFile> {
        let root = tab.root();
        let mut files = Vec::new();
        for attachment in self.field.attachments() {
            let Some(key) = key(&attachment) else { continue };
            if let Some(file) = self.kept.borrow().get(&key) {
                files.push(file.clone());
                continue;
            }
            let Some(file) = kept(&attachment, root, tab.id()) else {
                continue;
            };
            self.kept.borrow_mut().insert(key, file.clone());
            files.push(file);
        }
        files.dedup();
        files
    }
}

/// The draft's file for `attachment`, a copy kept by the app where it does not lie in the project at `root`.
fn kept(attachment: &Attachment, root: &Path, draft: &str) -> Option<DraftFile> {
    let keep = |file: KeptFile| host().keep_file(root, draft, file);
    match attachment {
        Attachment::File { path, .. } | Attachment::Selection { path, .. } => {
            DraftFile::of(path, root, || keep(KeptFile::File(path.clone())))
        }
        Attachment::Image { name, media_type, data } => {
            let name = name.clone().unwrap_or_else(|| picture_name(media_type));
            keep(KeptFile::Picture(name, data.to_vec())).map(|path| DraftFile::Copy { path })
        }
        Attachment::External { label, text, .. } => {
            let name = format!(
                "{}.txt",
                PathBuf::from(label)
                    .file_stem()
                    .map_or_else(|| "text".to_string(), |s| s.to_string_lossy().into_owned(),)
            );
            keep(KeptFile::Picture(name, text.clone().into_bytes())).map(|path| DraftFile::Copy { path })
        }
        #[expect(unreachable_patterns, reason = "the enum may grow")]
        _ => None,
    }
}

/// A file name for a pasted picture of `media_type`.
fn picture_name(media_type: &str) -> String {
    let extension = media_type.rsplit('/').next().filter(|x| !x.is_empty()).unwrap_or("png");
    format!("pasted.{extension}")
}
