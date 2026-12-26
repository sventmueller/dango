//! Documents as they read (E1, Phase 9): Markdown as native text with the formulas, diagrams and pictures of splat's
//! render path (docs/splat-render.md), which scrolls with its editor; pictures decoded by splat's sandboxed service or
//! Quick Look, PDF files through PDFKit, sound, films, fonts and office documents through Quick Look, each in a tab of
//! its own.
//!
//! A preview knows its editor by its serial and reaches it through [`Host`]. It shows where the app puts it, in a tab
//! of its own, which outlives the editor, or beside the text in the editor's tab, which it closes with.

mod host;
mod image;
mod links;
mod markdown;
mod names;
mod page;
mod pdf;
mod preview;
mod quick_look;
mod sync;

use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use ide_ui_common::back::Back;
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::util::main_after;
use ide_ui_common::workspace_host::{TabId, Tabs, Workspace, WorkspaceId};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use splat_i18n::{t, tf};

pub use host::{Host, Pictures, Style, install};
pub use names::{is_html, is_markdown};
pub use preview::State;

use host::host;
use names::display_name;
use preview::{Preview, Way};

/// How often the picture files of the open previews are compared with what they show, as in splat.
const LOOK_AT_IMAGES: Duration = Duration::from_secs(2);

/// Tells the render path where its page lies and where failures go, before any window opens.
pub fn start(mtm: MainThreadMarker) {
    splat_render::start(splat_render::Host::of_main_bundle(|what, detail| {
        ide_core::diag::report(what, detail);
    }));
    splat_render::images::watch_memory(mtm);
}

/// Whether `path` opens in a tab that shows it rather than in an editor.
pub fn is_document(path: &Path) -> bool {
    image::is_image(path) || pdf::is_pdf(path) || quick_look::is_quick_look(path)
}

/// Opens `path` in a tab of `workspace` that shows it, or in the preview tab, or selects the tab that shows it; `false`
/// for a file an editor should take, as when Quick Look is missing.
pub fn open_document(workspace: WorkspaceId, path: &Path, preview: bool) -> bool {
    if !is_document(path) {
        return false;
    }
    let host = host();
    let key = host.document_key(path);
    if host.select_document(workspace, &key, preview) {
        return true;
    }
    let mtm = Workspace::new(workspace).mtm();
    let name = display_name(path);
    let view = if pdf::is_pdf(path) {
        let Some(view) = pdf::view(mtm, path, &name) else {
            ide_ui_common::alert::warn(
                mtm,
                &tf("„{}“ lässt sich nicht öffnen.", &[&name]),
                t("Die Datei ist kein lesbares PDF."),
            );
            return true;
        };
        view
    } else {
        let Some(view) = picture_or_quick_look(mtm, path, &name) else {
            return false;
        };
        view
    };
    host.add_document(workspace, key, &name, view, preview);
    true
}

/// Opens the drawing of the SVG file `path` in a tab of its own, apart from an editor of its source, or selects it.
pub fn open_drawing(workspace: WorkspaceId, path: &Path) {
    let host = host();
    let key = host.drawing_key(path);
    if host.select_document(workspace, &key, false) {
        return;
    }
    let name = display_name(path);
    let mtm = Workspace::new(workspace).mtm();
    let view = match host.style().pictures {
        Pictures::Decoder => Some(image::view(mtm, path, &name)),
        Pictures::QuickLook => quick_look::view(mtm, path, &name),
    };
    if let Some(view) = view {
        host.add_document(workspace, key, &tf("Vorschau: {}", &[&name]), view, false);
    }
}

/// What shows `path`, which is no PDF: a picture decoded by the service where the app wants that, else Quick Look.
fn picture_or_quick_look(mtm: MainThreadMarker, path: &Path, name: &str) -> Option<Retained<NSView>> {
    if host().style().pictures == Pictures::Decoder && image::is_image(path) {
        return Some(image::view(mtm, path, name));
    }
    quick_look::view(mtm, path, name)
}

/// Opens the preview of the Markdown document of `editor` beside it, or closes the one it has, with the keyboard focus
/// in the editor of a preview that opened.
pub fn toggle_beside(state: &Rc<State>, workspace: WorkspaceId, editor: EditorSerial) {
    if close_beside(state, workspace, editor, false) {
        return;
    }
    open_beside(state, workspace, editor, false);
    if let Some(view) = host().text_view(editor)
        && let Some(window) = view.window()
    {
        window.makeFirstResponder(Some(&view));
    }
}

/// Opens the preview of the Markdown document of `editor` beside it unless one is open; `automatic` for one that
/// opened with the document and closes with its editor.
pub fn open_beside(previews: &Rc<State>, workspace: WorkspaceId, editor: EditorSerial, automatic: bool) {
    let host = host();
    let Some(path) = host.path(editor).filter(|path| is_markdown(path)) else {
        return;
    };
    if shown_for(previews, workspace, editor).is_some() {
        return;
    }
    let mtm = Workspace::new(workspace).mtm();
    let key = previews.next_key.replace(previews.next_key.get() + 1);
    let way = Way {
        previews: previews.home.back(previews, mtm),
        key,
    };
    let preview = Preview::new(mtm, workspace, editor, &path, way, automatic);
    let title = tf("Vorschau: {}", &[&display_name(&path)]);
    let page: Retained<NSView> = Retained::into_super(preview.views.page.clone());
    preview.set_tab(host.show_beside(workspace, editor, &title, page));
    previews.open.borrow_mut().push(preview.clone());
    sync::attach(&preview, editor);
    preview.lay_out();
    look_at_images_later(previews, preview.way.previews.clone());
}

/// Closes the Markdown preview that follows `editor` of `workspace`, or with `automatic` only one that opened by
/// itself; whether one closed.
pub fn close_beside(previews: &State, workspace: WorkspaceId, editor: EditorSerial, automatic: bool) -> bool {
    let Some(preview) = shown_for(previews, workspace, editor).filter(|preview| !automatic || preview.automatic())
    else {
        return false;
    };
    match preview.tab() {
        Some(tab) => Workspace::new(workspace).close_tab(tab),
        None => {
            close(previews, |p| p.key == preview.key);
            host().hide_beside(editor);
        }
    }
    true
}

pub fn is_beside(state: &State, workspace: WorkspaceId, editor: EditorSerial) -> bool {
    shown_for(state, workspace, editor).is_some()
}

/// Whether a Markdown preview follows `editor`, in whichever workspace.
pub fn is_followed(state: &State, editor: EditorSerial) -> bool {
    state.open.borrow().iter().any(|p| p.editor() == editor)
}

/// The editor the Markdown preview in the document `tab` of `workspace` follows.
pub fn editor_of(state: &State, workspace: WorkspaceId, tab: TabId) -> Option<EditorSerial> {
    let open = state.open.borrow();
    let preview = open
        .iter()
        .find(|p| p.tab() == Some(tab) && p.workspace() == workspace)?;
    Some(preview.editor())
}

fn shown_for(state: &State, workspace: WorkspaceId, editor: EditorSerial) -> Option<Rc<Preview>> {
    let open = state.open.borrow().clone();
    open.into_iter()
        .find(|p| p.workspace() == workspace && p.follows(editor))
}

/// The text of `editor` changed: the previews that follow it lay it out again.
pub fn edited(state: &State, editor: EditorSerial) {
    for preview in all(state) {
        if preview.follows(editor) {
            preview.follow(editor);
            sync::attach(&preview, editor);
            preview.text_changed();
        }
    }
}

/// The tab `tab` of `workspace` is about to close, with the preview it holds.
pub fn tab_closing(state: &State, workspace: WorkspaceId, tab: TabId) {
    close(state, |p| p.tab() == Some(tab) && p.workspace() == workspace);
}

/// The editor `editor` is about to close, and with it a preview in its own tab.
pub fn editor_closing(state: &State, editor: EditorSerial) {
    if close(state, |p| p.tab().is_none() && p.editor() == editor) {
        host().hide_beside(editor);
    }
}

fn close(state: &State, matches: impl Fn(&Preview) -> bool) -> bool {
    let closed: Vec<Rc<Preview>> = {
        let mut open = state.open.borrow_mut();
        let (closed, kept) = open.drain(..).partition(|p| matches(p));
        *open = kept;
        closed
    };
    for preview in &closed {
        preview.close();
    }
    !closed.is_empty()
}

/// Shows the open previews as large as editors at `font_size` points.
pub fn font_size_changed(state: &State, font_size: f64) {
    let open = state.open.borrow().clone();
    for preview in open.iter().filter(|preview| !preview.is_closed()) {
        preview.set_font_size(font_size);
    }
}

/// The open previews; those whose workspace closed, or with their own tab missing whose editor did, leave on the way.
fn all(state: &State) -> Vec<Rc<Preview>> {
    let open = state.open.borrow().clone();
    if open.iter().any(|p| p.is_closed()) {
        close(state, Preview::is_closed);
    }
    let open = state.open.borrow();
    open.clone()
}

/// Compares the picture files of the open previews with what they show, and looks again where their links lead, every
/// two seconds while any is open.
fn look_at_images_later(previews: &State, back: Back<State>) {
    if previews.looking.replace(true) {
        return;
    }
    main_after(LOOK_AT_IMAGES, move || {
        back.with(|previews| {
            previews.looking.set(false);
            let open = all(previews);
            if open.is_empty() {
                return;
            }
            splat_render::images::look_at_images(open.iter().map(|p| (p.viewer(), p.images())));
            for preview in &open {
                preview.look_at_links_again();
            }
            look_at_images_later(previews, back.clone());
        });
    });
}

#[cfg(feature = "selftest")]
pub mod probe;
#[cfg(feature = "selftest")]
mod selftest_probe;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_picture_the_service_decodes_also_shows_in_quick_look() {
        for picture in ["a.png", "b.jpeg", "c.webp", "d.TIFF", "e.avif"] {
            assert!(image::is_image(Path::new(picture)), "{picture}");
            assert!(quick_look::is_quick_look(Path::new(picture)), "{picture}");
        }
        assert!(!image::is_image(Path::new("f.icns")));
    }

    #[test]
    fn documents_open_in_a_viewer_but_source_files_in_an_editor() {
        for shown in ["a.pdf", "b.PNG", "c.docx", "d.mp4", "e.webp"] {
            assert!(is_document(Path::new(shown)), "{shown}");
        }
        // Quick Look would take `.ts` as video and `.key` as Keynote; an SVG is source first.
        for edited in ["main.ts", "server.key", "a.md", "Makefile", "logo.svg"] {
            assert!(!is_document(Path::new(edited)), "{edited}");
        }
    }
}
