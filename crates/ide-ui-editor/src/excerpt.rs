//! A hunk of a review opened as an editable excerpt (E368): an editor of the file without a tab, scrolled to the
//! hunk's lines and only as tall as they are, whose edits stay within them while the lines move with what is typed.
//! Undo, the language server and saving are the editor's own. Each editor owns its document, so an excerpt is a second
//! copy of an open file's text; one copy at a time holds unsaved changes, and the others refuse edits until it is
//! saved, when they look at the file at once. A file open in a tab with unsaved changes gets no excerpt.
//!
//! The copies cannot share one document: AppKit's undo keeps places in the text of the view it recorded, which an edit
//! made in another view moves without its knowing, and a language server hears of a file from one editor, so an edit
//! two of them follow would reach it twice.

use std::path::{Path, PathBuf};

use dispatch2::MainThreadBound;
use ide_core::lane::{Answer, READS};
use ide_document::Document;
use ide_document::recovery::RecoveryId;
use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::workspace_host::{Workspace, WorkspaceId};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSScrollView, NSView};
use objc2_foundation::{NSPoint, NSRange};
use splat_i18n::{t, tf};

use crate::excerpt_scroll::ExcerptScroll;
use crate::held::excerpt::Bounds;
use crate::util::display_name;
use crate::view::EditorTextView;
use crate::{lsp, memory, multi, opening, saving};

/// An excerpt of a file in a review: the view to show and how tall it stands.
pub struct Excerpt {
    pub view: Retained<NSView>,
    pub height: f64,
}

/// Lines `lines` of `path`, counted from 1, as an editable excerpt for a review in `workspace`; `None` when the file
/// cannot be read or is open with unsaved changes, which the user finishes in its tab. The file is read on the read
/// lane; a read that takes longer than a frame fills the excerpt when it ends.
pub fn excerpt(
    workspace: &(impl ide_ui_common::workspace_host::AsWorkspace + ?Sized),
    path: &Path,
    lines: std::ops::Range<usize>,
    font_size: f64,
) -> Option<Excerpt> {
    let workspace = workspace.as_workspace();
    let path = held_path(&workspace, &crate::editors::document_path(path));
    if crate::editors::workspace_editors(&workspace)
        .iter()
        .any(|v| v.document().path() == Some(path.as_path()) && v.document().is_dirty())
    {
        return None;
    }
    let bounds = Bounds::of(lines);
    let mtm = workspace.mtm();
    let scroll = ExcerptScroll::new(mtm);
    scroll.setHasVerticalScroller(false);
    scroll.setAutohidesScrollers(true);
    let read = path.clone();
    let charset = crate::host::disk_host().charset(&path);
    match READS.ask_within(crate::util::BUDGET, move || crate::reading::read_file(&read, charset)) {
        Ok(Answer::Now(Some(Ok(document)))) => fill(&workspace, &scroll, document, bounds, font_size),
        Ok(Answer::Now(Some(Err(error)))) => {
            ide_core::diag::report("reading a file for an excerpt", error);
            return None;
        }
        Ok(Answer::Later(pending)) => {
            let late = MainThreadBound::new(objc2::rc::Weak::from(&*scroll), mtm);
            let window = workspace.id();
            pending.then(move |document| {
                crate::util::main_soon(move || arrived(window, late, document, bounds, font_size));
            });
        }
        Ok(Answer::Now(None)) | Err(_) => return None,
    }
    Some(Excerpt {
        view: Retained::into_super(Retained::into_super(scroll)),
        height: height_of(font_size, bounds),
    })
}

/// The path an editor of `workspace` already holds the file at `path` by, which may differ from it by a link, as a
/// review's canonical root does; `path` when none holds it.
fn held_path(workspace: &Workspace, path: &Path) -> PathBuf {
    let mut held: Vec<PathBuf> = crate::editors::workspace_editors(workspace)
        .iter()
        .filter_map(|v| v.document().path().map(Path::to_path_buf))
        .collect();
    match ide_ui_common::disk::same_place(path, &held) {
        Some(at) => held.swap_remove(at),
        None => path.to_path_buf(),
    }
}

/// The read of an excerpt's file ended after the excerpt was shown: it gets its editor, if the review still has it.
fn arrived(
    window: WorkspaceId,
    late: MainThreadBound<objc2::rc::Weak<ExcerptScroll>>,
    document: Option<std::io::Result<Document>>,
    bounds: Bounds,
    font_size: f64,
) {
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let Some(scroll) = late.into_inner(mtm).load() else {
        return;
    };
    let Some(workspace) = Workspace::open(window) else {
        return;
    };
    match document {
        _ if scroll.ivars().dropped.get() => {}
        Some(Ok(document)) => fill(&workspace, &scroll, document, bounds, font_size),
        Some(Err(error)) => ide_core::diag::report("reading a file for an excerpt", error),
        None => ide_core::diag::report("reading a file for an excerpt", "the read panicked"),
    }
}

/// Puts an editor of `document` into the excerpt's `scroll`, on the lines of `bounds`.
fn fill(workspace: &Workspace, scroll: &ExcerptScroll, document: Document, bounds: Bounds, font_size: f64) {
    let view = opening::new_view(workspace, document, font_size, RecoveryId::new());
    view.ivars().excerpt.bounds.set(Some(bounds));
    scroll.setHasHorizontalScroller(!crate::wrapping::wraps(&view));
    scroll.setDocumentView(Some(&view));
    crate::wrapping::follow_width(scroll, &view);
    let editor: &EditorTextView = &view;
    crate::lsp::attach(editor);
    crate::vim::attach(&view);
    crate::overlay::attach(&view);
    opening::attach_insets(&view);
    crate::host::tools().attached(&view);
    opening::register(&view);
    let shown = objc2::rc::Weak::from(&*view);
    crate::util::after_frame(move || {
        if let Some(view) = shown.load() {
            show_first_line(&view);
        }
    });
}

/// How tall an excerpt at `font_size` points stands to show the lines of `bounds`.
fn height_of(font_size: f64, bounds: Bounds) -> f64 {
    let font = crate::style::code_font(font_size);
    let line = (font.ascender() - font.descender() + font.leading()).ceil();
    let lines = (bounds.end - bounds.first) as f64;
    lines * line + 2.0 * opening::INSET.height
}

/// Has `view`, if it is an excerpt, say how tall its lines are at its new text size, and brings it back onto them once
/// they are laid out.
pub(crate) fn text_size_changed(view: &EditorTextView) {
    let Some(bounds) = view.ivars().excerpt.bounds.get() else {
        return;
    };
    let around = view.enclosingScrollView();
    if let Some(scroll) = around.as_deref().and_then(|s| s.downcast_ref::<ExcerptScroll>()) {
        scroll.ivars().height.set(Some(height_of(view.font_size(), bounds)));
    }
    let shown = objc2::rc::Weak::from(view);
    crate::util::after_frame(move || {
        if let Some(view) = shown.load() {
            scroll_to_first_line(&view);
        }
    });
}

/// Scrolls the excerpt `view` so its first line is at the top, with the cursor in it.
fn show_first_line(view: &EditorTextView) {
    scroll_to_first_line(view);
    let first = view.ivars().excerpt.bounds.get().map(|bounds| bounds.first);
    if let Some(start) = first.and_then(|first| view.line_start(first)) {
        view.setSelectedRange(NSRange::new(start, 0));
    }
}

/// Scrolls the excerpt `view` so its first line is at the top.
fn scroll_to_first_line(view: &EditorTextView) {
    let Some(bounds) = view.ivars().excerpt.bounds.get() else {
        return;
    };
    let Some(rect) = crate::place::line_rect(view, bounds.first) else {
        return;
    };
    if let Some(clip) = view.enclosingScrollView().map(|scroll| scroll.contentView()) {
        let top = (rect.origin.y - view.textContainerInset().height).max(0.0);
        clip.scrollToPoint(NSPoint::new(0.0, top));
        if let Some(scroll) = view.enclosingScrollView() {
            scroll.reflectScrolledClipView(&clip);
        }
    }
}

/// The editor of the excerpt `view`, which [`excerpt`] made, once its file was read.
fn editor_of(view: &NSView) -> Option<Retained<EditorTextView>> {
    let scroll = view.downcast_ref::<NSScrollView>()?;
    scroll.documentView()?.downcast::<EditorTextView>().ok()
}

/// Asks about the unsaved changes of the excerpt `view` before it closes; `then` hears whether it may: at once, or
/// once the save the user chose ended with the file holding the text. The excerpt stays until [`excerpt_closed`].
pub fn excerpt_closing(view: &NSView, then: Box<dyn FnOnce(bool)>) {
    let Some(editor) = editor_of(view) else {
        return then(true);
    };
    if !editor.document().is_dirty() {
        return then(true);
    }
    let name = editor.document().path().map(display_name).unwrap_or_default();
    let response = Alert::new(editor.mtm(), &tf("Änderungen an „{}“ sichern?", &[&name]))
        .informative(t("Ohne Sichern gehen deine Änderungen verloren."))
        .button(t("Sichern"), Role::Plain)
        .button(t("Nicht sichern"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .run_modal();
    if response == NSAlertFirstButtonReturn {
        saving::save_then(
            &editor,
            false,
            Box::new(move |view, outcome| then(outcome.written() && !view.document().is_dirty())),
        );
    } else if response == NSAlertSecondButtonReturn {
        crate::unsaved::give_up(editor.cx(), &editor);
        then(true);
    } else {
        then(false);
    }
}

/// The review let go of the excerpt `view`: its editor leaves the editors, and unsaved changes the user did not give
/// up go to the file's tab, which opens if needed, so they are never lost.
pub fn excerpt_closed(view: &NSView) {
    let Some(scroll) = view.downcast_ref::<ExcerptScroll>() else {
        return;
    };
    if scroll.ivars().dropped.replace(true) {
        return;
    }
    let Some(editor) = editor_of(view) else {
        return;
    };
    let kept = {
        let document = editor.document();
        let unsaved = document.is_dirty() && !crate::unsaved::is_given_up(&editor);
        unsaved
            .then(|| Some((document.path()?.to_path_buf(), document.text().to_string().into_bytes())))
            .flatten()
    };
    let workspace = editor.workspace();
    if kept.is_some() {
        crate::unsaved::give_up(editor.cx(), &editor);
    }
    closed(&editor);
    if let (Some(kept), Some(workspace)) = (kept, workspace) {
        crate::reading::take_back_buffers(&workspace, vec![kept]);
    }
}

/// The excerpt editor `view` goes: its server and the app hear it closed, and it leaves the editors.
fn closed(view: &EditorTextView) {
    multi::end_typing(view);
    saving::closed(view);
    lsp::closed(view);
    memory::closed(view);
    crate::host::events_host().closing(view.serial());
    view.cx()
        .editors()
        .retain(|w| w.load().is_some_and(|v| !std::ptr::eq(&*v, view)));
}
