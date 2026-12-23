//! A hunk of a review opened as an editable excerpt (E368): an editor of the file without a tab, scrolled to the
//! hunk's lines and only as tall as they are, whose edits stay within them while the lines move with what is typed.
//! Undo, the language server and saving are the editor's own. Each editor owns its document, so an excerpt is a second
//! copy of an open file's text; one copy at a time holds unsaved changes, and the others refuse edits until it is
//! saved, when they look at the file at once. A file open in a tab with unsaved changes gets no excerpt.
//!
//! The copies cannot share one document: AppKit's undo keeps places in the text of the view it recorded, which an edit
//! made in another view moves without its knowing, and a language server hears of a file from one editor, so an edit
//! two of them follow would reach it twice.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use dispatch2::MainThreadBound;
use ide_core::lane::{Answer, READS};
use ide_document::recovery::RecoveryId;
use ide_document::{Change, Document};
use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::workspace_host::{Workspace, WorkspaceId};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSEvent, NSScrollView, NSView};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRange};
use splat_i18n::{t, tf};

use super::{EditorTextView, display_name, lsp, memory, multi, opening, saving};
use crate::followers::{Follower, Turn};
use crate::util::guarded;

/// The lines, counted from 0, that the edits of an excerpt stay within: `first` up to before `end`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Bounds {
    first: usize,
    end: usize,
}

impl Bounds {
    /// The lines `lines`, counted from 1 as a diff numbers them, at least one.
    fn of(lines: std::ops::Range<usize>) -> Bounds {
        let first = lines.start.saturating_sub(1);
        Bounds {
            first,
            end: (lines.end.saturating_sub(1)).max(first + 1),
        }
    }

    /// Whether an edit from line `start` to line `end`, both counted from 0, stays within.
    fn holds(self, start: usize, end: usize) -> bool {
        start >= self.first && end < self.end
    }

    /// Whether each of `edits`, made one after the other as the lines they replace (`start`, `old_end`) and the last
    /// line of what takes their place (`new_end`), stays within the bounds the ones before it leave.
    fn hold_all(self, edits: impl IntoIterator<Item = (usize, usize, usize)>) -> bool {
        let mut bounds = self;
        for (start, old_end, new_end) in edits {
            if !bounds.holds(start, old_end) {
                return false;
            }
            bounds = bounds.after(start, old_end, new_end);
        }
        true
    }

    /// The bounds after an edit that replaced the lines `start..=old_end` with `start..=new_end`: moved by an edit
    /// above, grown or shrunk by one within, the same for one below.
    fn after(self, start: usize, old_end: usize, new_end: usize) -> Bounds {
        let delta = |at: usize| (at + new_end).saturating_sub(old_end);
        if old_end < self.first {
            Bounds {
                first: delta(self.first),
                end: delta(self.end),
            }
        } else if start < self.end {
            Bounds {
                first: self.first,
                end: delta(self.end).max(self.first + 1),
            }
        } else {
            self
        }
    }
}

/// What an editor holds of being an excerpt: its lines.
#[derive(Default)]
pub(crate) struct Held {
    bounds: Cell<Option<Bounds>>,
}

pub(crate) struct ScrollIvars {
    /// Whether the review let go of the excerpt, so a read that ends later makes no editor for it.
    dropped: Cell<bool>,
    /// Whom a save of the excerpt tells.
    saved: RefCell<Option<Rc<dyn Fn()>>>,
}

define_class!(
    // SAFETY: NSScrollView has no subclassing requirements and `ExcerptScroll` does not implement Drop.
    /// The excerpt's scroll view, which hands the wheel to the review around it so the excerpt stays on its lines.
    #[unsafe(super(NSScrollView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEEditorExcerptScroll"]
    #[ivars = ScrollIvars]
    struct ExcerptScroll;

    unsafe impl NSObjectProtocol for ExcerptScroll {}

    impl ExcerptScroll {
        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            guarded((), || {
                // SAFETY: The responder chain AppKit keeps; the next responder lives while this view is in it.
                if let Some(next) = unsafe { self.nextResponder() } {
                    next.scrollWheel(event);
                }
            });
        }
    }
);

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
    let path = held_path(&workspace, &crate::document_path(path));
    if crate::workspace_editors(&workspace)
        .iter()
        .any(|v| v.document().path() == Some(path.as_path()) && v.document().is_dirty())
    {
        return None;
    }
    let bounds = Bounds::of(lines);
    let mtm = workspace.mtm();
    let scroll = ExcerptScroll::alloc(mtm).set_ivars(ScrollIvars {
        dropped: Cell::new(false),
        saved: RefCell::new(None),
    });
    // SAFETY: NSScrollView's designated initializer, called once on the newly allocated object.
    let scroll: Retained<ExcerptScroll> =
        unsafe { msg_send![super(scroll), initWithFrame: ide_ui_common::style::START_FRAME] };
    scroll.setHasVerticalScroller(false);
    scroll.setAutohidesScrollers(true);
    let read = path.clone();
    let charset = crate::host::disk_host().charset(&path);
    match READS.ask_within(crate::reading::BUDGET, move || {
        crate::reading::read_file(&read, charset)
    }) {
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
    let mut held: Vec<PathBuf> = crate::workspace_editors(workspace)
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
    scroll.setHasHorizontalScroller(!opening::wraps(&view));
    scroll.setDocumentView(Some(&view));
    opening::follow_width(scroll, &view);
    let editor: &EditorTextView = &view;
    crate::lsp::attach(editor);
    crate::vim::attach(&view);
    crate::overlay::attach(&view);
    crate::insets::attach(&view);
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

/// Scrolls the excerpt `view` so its first line is at the top.
fn show_first_line(view: &EditorTextView) {
    let Some(bounds) = view.ivars().excerpt.bounds.get() else {
        return;
    };
    let Some(rect) = crate::line_rect(view, bounds.first) else {
        return;
    };
    if let Some(clip) = view.enclosingScrollView().map(|scroll| scroll.contentView()) {
        let top = (rect.origin.y - view.textContainerInset().height).max(0.0);
        clip.scrollToPoint(NSPoint::new(0.0, top));
        if let Some(scroll) = view.enclosingScrollView() {
            scroll.reflectScrolledClipView(&clip);
        }
    }
    if let Some(start) = view.line_start(bounds.first) {
        view.setSelectedRange(NSRange::new(start, 0));
    }
}

/// Whether `view` may change the text in `range`, in UTF-16 code units: anywhere, unless it is an excerpt, whose edits
/// stay within its lines, or another copy of its file holds unsaved changes. A change of the model the view follows
/// is already made and always may.
pub(crate) fn allows(view: &EditorTextView, range: NSRange) -> bool {
    if view.ivars().applying.get() {
        return true;
    }
    if !sole_copy(view) {
        return false;
    }
    let Some(bounds) = view.ivars().excerpt.bounds.get() else {
        return true;
    };
    let document = view.document();
    let text = document.text();
    let line = |utf16: usize| text.utf16_to_byte(utf16).ok().map(|byte| text.line_of(byte));
    match (line(range.location), line(range.location + range.length)) {
        (Some(start), Some(end)) => bounds.holds(start, end),
        _ => false,
    }
}

/// Whether `view` may make `edits` one after the other, each as the lines it replaces and the last line of what takes
/// their place, as Vim's replacements do, which go to the model before the view.
pub(crate) fn allows_lines(view: &EditorTextView, edits: impl IntoIterator<Item = (usize, usize, usize)>) -> bool {
    if !sole_copy(view) {
        return false;
    }
    view.ivars()
        .excerpt
        .bounds
        .get()
        .is_none_or(|bounds| bounds.hold_all(edits))
}

/// Whether no other editor of the file of `view` holds unsaved changes, where one of the two is an excerpt.
fn sole_copy(view: &EditorTextView) -> bool {
    !copies(view).iter().any(|other| other.document().is_dirty())
}

/// The other editors that hold a copy of the text of `view`, where one of the two is an excerpt.
fn copies(view: &EditorTextView) -> Vec<Retained<EditorTextView>> {
    let Some(path) = view.document().path().map(Path::to_path_buf) else {
        return Vec::new();
    };
    let mine = is_excerpt(view);
    let mut others = view.cx().editors().live();
    others.retain(|other| {
        !std::ptr::eq(&**other, view) && (mine || is_excerpt(other)) && other.document().path() == Some(path.as_path())
    });
    others
}

/// The lines an excerpt is bound to move with the text.
pub(crate) const BOUNDS: Follower = Follower::each(ide_core::signpost::name!("edit: excerpt"), Turn::Track, shift);

/// The lines of the excerpt `view` follow `change`.
pub(crate) fn shift(view: &EditorTextView, change: &Change) {
    let held = &view.ivars().excerpt.bounds;
    if let Some(bounds) = held.get() {
        held.set(Some(bounds.after(
            change.start.line,
            change.old_end.line,
            change.new_end.line,
        )));
    }
}

/// Has `then` run each time the excerpt `view` is saved, as an order's review starts a new state (E368).
pub fn on_excerpt_saved(view: &NSView, then: Box<dyn Fn()>) {
    if let Some(scroll) = view.downcast_ref::<ExcerptScroll>() {
        scroll.ivars().saved.replace(Some(Rc::from(then)));
    }
}

/// The editor `view` was saved: the other copies of its text take it from the file, and an excerpt tells its review. The
/// folder's watcher would not tell them, as it reports only folders the file tree has read.
pub(crate) fn saved(view: &EditorTextView) {
    for copy in copies(view) {
        crate::on_disk::look(view.cx(), &copy, crate::on_disk::Look::Changed);
    }
    let scroll = view.enclosingScrollView();
    let then = (scroll.as_deref())
        .and_then(|scroll| scroll.downcast_ref::<ExcerptScroll>())
        .and_then(|scroll| scroll.ivars().saved.borrow().clone());
    if let Some(then) = then {
        then();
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
        crate::closing::give_up(editor.cx(), &editor);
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
        let unsaved = document.is_dirty() && !editor.ivars().file.given_up.get();
        unsaved
            .then(|| Some((document.path()?.to_path_buf(), document.text().to_string().into_bytes())))
            .flatten()
    };
    let workspace = editor.workspace();
    if kept.is_some() {
        crate::closing::give_up(editor.cx(), &editor);
    }
    closed(&editor);
    if let (Some(kept), Some(workspace)) = (kept, workspace) {
        crate::take_back_buffers(&workspace, vec![kept]);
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

/// Whether `view` is an excerpt, which no tab holds.
pub(crate) fn is_excerpt(view: &EditorTextView) -> bool {
    view.ivars().excerpt.bounds.get().is_some()
}

#[cfg(test)]
mod tests {
    use super::Bounds;

    #[test]
    fn a_hunk_of_no_lines_still_has_one() {
        assert_eq!(Bounds::of(5..5), Bounds { first: 4, end: 5 });
        assert_eq!(Bounds::of(3..6), Bounds { first: 2, end: 5 });
        assert_eq!(Bounds::of(0..0), Bounds { first: 0, end: 1 });
    }

    #[test]
    fn edits_stay_within_the_lines() {
        let bounds = Bounds { first: 2, end: 5 };
        assert!(bounds.holds(2, 4));
        assert!(!bounds.holds(1, 2), "the line above is outside");
        assert!(!bounds.holds(4, 5), "joining the line below is outside");
    }

    #[test]
    fn the_lines_move_with_edits_above_and_grow_and_shrink_with_edits_within() {
        let bounds = Bounds { first: 10, end: 13 };
        assert_eq!(
            bounds.after(0, 0, 2),
            Bounds { first: 12, end: 15 },
            "two lines typed above"
        );
        assert_eq!(
            bounds.after(1, 3, 1),
            Bounds { first: 8, end: 11 },
            "two lines deleted above"
        );
        assert_eq!(
            bounds.after(11, 11, 13),
            Bounds { first: 10, end: 15 },
            "a paste within"
        );
        assert_eq!(
            bounds.after(10, 12, 10),
            Bounds { first: 10, end: 11 },
            "all but one joined"
        );
        assert_eq!(
            bounds.after(10, 12, 10).after(10, 10, 10),
            Bounds { first: 10, end: 11 }
        );
        assert_eq!(bounds.after(20, 20, 30), bounds, "below changes nothing");
    }

    #[test]
    fn edits_made_one_after_another_are_checked_against_the_lines_the_earlier_ones_leave() {
        let bounds = Bounds { first: 2, end: 5 };
        assert!(
            bounds.hold_all([(2, 2, 4), (6, 6, 6)]),
            "two lines typed within make room below"
        );
        assert!(!bounds.hold_all([(3, 3, 3), (5, 5, 5)]), "the line below stays outside");
        assert!(
            !bounds.hold_all([(2, 4, 2), (3, 3, 3)]),
            "a join within shrinks the lines first"
        );
        assert!(
            !bounds.hold_all([(2, 2, 2), (0, 0, 0)]),
            "a later edit above is refused too"
        );
        assert!(bounds.hold_all([]));
    }
}
