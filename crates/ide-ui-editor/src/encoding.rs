//! Opening a file in an encoding the user names (E346): the bar of a file that could not be read as text offers the
//! encodings, the file is read again on the read lane in the chosen one, and the choice is kept for the file; "In UTF-8
//! umwandeln" writes it in UTF-8 from the next save on. Dango never guesses an encoding.

use std::path::PathBuf;

use dispatch2::MainThreadBound;
use ide_core::lane::READS;
use ide_document::{Charset, FileContent, ReadOnly};
use ide_ui_common::alert::warn;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
use splat_i18n::{t, tf};

use super::{EditorTextView, display_name, update_dirty};
use crate::util::{main_soon, ns, set_target};

/// The buttons of the bar about why the document of `view` takes no typing: the choice of an encoding where its file
/// could not be read as text.
pub(crate) fn bar_buttons(view: &EditorTextView) -> Vec<(&'static str, Sel)> {
    let lossy = matches!(
        view.document().read_only(),
        Some(ReadOnly::Binary | ReadOnly::Undecodable)
    );
    if lossy && view.document().path().is_some() {
        vec![(t("Mit Kodierung öffnen …"), sel!(ideChooseEncoding:))]
    } else {
        Vec::new()
    }
}

/// Shows the encodings to read the file of `view` in, below the pointer.
pub(crate) fn choose(view: &EditorTextView) {
    let mtm = view.mtm();
    let menu = NSMenu::new(mtm);
    for (tag, charset) in (0..).zip(Charset::ALL) {
        // SAFETY: A new item with a title, an action the editor answers and no key equivalent.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &ns(charset.label()),
                Some(sel!(ideOpenWithEncoding:)),
                &ns(""),
            )
        };
        item.setTag(tag);
        set_target(&item, view);
        menu.addItem(&item);
    }
    let Some(event) = NSApplication::sharedApplication(mtm).currentEvent() else {
        return;
    };
    let shown_in: &objc2_app_kit::NSView = view;
    let at = shown_in.convertPoint_fromView(event.locationInWindow(), None);
    menu.popUpMenuPositioningItem_atLocation_inView(None, at, Some(shown_in));
}

/// The encoding the menu item `sender` stands for.
pub(crate) fn chosen(sender: Option<&AnyObject>) -> Option<Charset> {
    let item = sender?.downcast_ref::<NSMenuItem>()?;
    Charset::ALL.get(usize::try_from(item.tag()).ok()?).copied()
}

/// Reads the file of `view` again in `charset`, on the read lane; the editor takes it once it is read.
pub(crate) fn open_with(view: &EditorTextView, charset: Charset) {
    let Some(path) = view.document().path().map(PathBuf::from) else {
        return;
    };
    let asked = Asked {
        number: view.ivars().file.encoding_asked.get() + 1,
        revision: view.document().revision(),
    };
    view.ivars().file.encoding_asked.set(asked.number);
    let target = MainThreadBound::new(Weak::from(view), view.mtm());
    let read = path.clone();
    let queued = READS.ask(
        move || FileContent::read_as(&read, Some(charset)),
        move |content| {
            main_soon(move || {
                if let Some(view) = MainThreadMarker::new().and_then(|mtm| target.get(mtm).load())
                    && asked.is_latest(&view)
                {
                    reread(&view, path, charset, content);
                }
            });
        },
    );
    if queued.is_err() {
        warn(
            view.mtm(),
            t("Die Datei lässt sich gerade nicht lesen."),
            t("Zu viele Dateizugriffe warten gerade. Versuche es gleich noch einmal."),
        );
    }
}

/// Which reading in a chosen encoding an answer belongs to, and the text it was asked for.
#[derive(Clone, Copy)]
struct Asked {
    number: u64,
    revision: ide_document::Revision,
}

impl Asked {
    /// Whether no reading was asked for since and the text did not change, so that the answer replaces nothing typed.
    fn is_latest(self, view: &EditorTextView) -> bool {
        self.number == view.ivars().file.encoding_asked.get() && self.revision == view.document().revision()
    }
}

/// Takes `content`, the file at `path` read in `charset`, into the editor `view`, if it still shows that file.
fn reread(view: &EditorTextView, path: PathBuf, charset: Charset, content: Option<std::io::Result<FileContent>>) {
    if view.document().path() != Some(path.as_path()) {
        return;
    }
    let name = display_name(&path);
    let content = match content {
        Some(Ok(content)) if content.charset() == Some(charset) => content,
        Some(Ok(_)) => {
            let message = tf("„{}“ lässt sich nicht als {} lesen.", &[&name, charset.label()]);
            warn(
                view.mtm(),
                &message,
                t("Die Datei enthält Bytes, die es in dieser Kodierung nicht gibt."),
            );
            return;
        }
        Some(Err(error)) => {
            warn(
                view.mtm(),
                &tf("„{}“ lässt sich nicht öffnen.", &[&name]),
                &error.to_string(),
            );
            return;
        }
        None => return,
    };
    let taken = view.document_mut().reread_as(content);
    match taken {
        Ok(changes) => {
            view.apply_model_changes(&changes);
            view.setEditable(view.document().read_only().is_none());
            crate::host::disk_host().set_charset(&path, Some(charset));
            update_dirty(view);
            super::highlight::recolor_all(view);
            crate::conflict::refresh(view);
        }
        Err(error) => ide_core::diag::report("reading a file in another encoding", format!("{error:?}")),
    }
}

/// Writes the file of `view` in UTF-8 from the next save on, which the editor waits for as unsaved; the encoding stays
/// kept for the file until that save.
pub(crate) fn convert_to_utf8(view: &EditorTextView) {
    let converted = view.document_mut().convert_to_utf8();
    if !converted {
        return;
    }
    view.ivars().file.converted.set(true);
    update_dirty(view);
}

/// A save of `view` was written: the encoding kept for its file is forgotten once the file holds the text converted to
/// UTF-8.
pub(crate) fn saved(view: &EditorTextView) {
    if !view.ivars().file.converted.get() || view.document().charset().is_some() {
        return;
    }
    view.ivars().file.converted.set(false);
    if let Some(path) = view.document().path() {
        crate::host::disk_host().set_charset(path, None);
    }
}

/// "In UTF-8 umwandeln" for the context menu of `view`, whose file has an encoding the user chose.
pub(crate) fn context_items(view: &EditorTextView) -> Vec<Retained<NSMenuItem>> {
    let Some(charset) = view.document().charset() else {
        return Vec::new();
    };
    let mtm = view.mtm();
    // SAFETY: A new item with a title, an action the editor answers and no key equivalent.
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &ns(&tf("In UTF-8 umwandeln (bisher {})", &[charset.label()])),
            Some(sel!(ideConvertToUtf8:)),
            &ns(""),
        )
    };
    vec![item]
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
