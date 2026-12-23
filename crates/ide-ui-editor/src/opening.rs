//! Opening a file in an editor tab, and setting up the view: its font, its wrapping and what it follows.

use std::path::Path;
use std::rc::Rc;

use ide_core::signpost;
use ide_document::Document;
use ide_document::recovery::{Recovered, RecoveryId};
use ide_ui_common::alert::warn;
use objc2::rc::{Retained, Weak};
use objc2::{AllocAnyThread, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSColor, NSFontAttributeName, NSForegroundColorAttributeName, NSScrollView,
    NSUserInterfaceLayoutDirection, NSView,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRange, NSSize, NSString};
use splat_i18n::{t, tf};

use super::{
    EditorTextView, State, changes, container, display_name, highlight, indent, insets, overlay, reading, style,
    tab_title, update_dirty, vim, whitespace,
};
use crate::util::{FlagGuard, constant, ns};
use ide_ui_common::workspace_host::{Files, TabId, Tabs, Workspace, WorkspaceId};

/// The room between an editor's text and its edges.
pub(super) const INSET: NSSize = NSSize::new(6.0, 8.0);

/// Opens `path` in an editor tab of `workspace`, or brings its open tab to the front; with `preview` in the
/// workspace's preview tab. Shows an alert when it cannot be read.
pub(crate) fn open_tab(cx: &State, workspace: &Workspace, path: &Path, font_size: f64, preview: bool) {
    let key = path.to_string_lossy();
    if workspace.tab_with_key(&key).is_some() {
        if !preview {
            keep_preview_of(cx, workspace.id(), &key);
        }
        workspace.select_tab(&key);
        return;
    }
    reading::open(cx, workspace, path, font_size, preview);
}

pub(super) fn opened(
    workspace: &Workspace,
    path: &Path,
    document: std::io::Result<Document>,
    font_size: f64,
    preview: bool,
) {
    let _interval = signpost::begin(signpost::name!("open"));
    let mtm = workspace.mtm();
    let document = match document {
        Ok(document) => document,
        Err(error) => {
            warn(
                mtm,
                &tf("„{}“ lässt sich nicht öffnen.", &[&display_name(path)]),
                &error.to_string(),
            );
            return;
        }
    };
    let key = path.to_string_lossy().into_owned();
    let view = add_tab(
        workspace,
        document,
        (Some(key), &tab_title(path)),
        font_size,
        preview,
        RecoveryId::new(),
    );
    crate::host::events_host().opened(workspace.id(), view.serial(), path);
}

/// Opens the text a crash left unsaved in a new editor tab of `workspace`, marked unsaved; its copy stays until the
/// text is saved or given up. A look at its file follows with `check_recovered`.
pub(crate) fn open_recovered(workspace: &Workspace, recovered: Recovered, font_size: f64) -> Retained<EditorTextView> {
    let id = recovered.pending.id.clone();
    let path = recovered.pending.path.clone();
    let (key, title) = match &path {
        Some(path) => (Some(path.to_string_lossy().into_owned()), tab_title(path)),
        None => (None, t("Ohne Titel").to_string()),
    };
    let view = add_tab(
        workspace,
        recovered.into_document(),
        (key, &title),
        font_size,
        false,
        id,
    );
    update_dirty(&view);
    view
}

/// Opens `path` in `workspace`, or selects its tab, and marks `columns`, in UTF-16 code units, of line `line`,
/// counted from 1; `focus` selects them in the editor and gives it the keyboard focus.
pub(crate) fn reveal(workspace: &Workspace, path: &Path, line: u64, columns: std::ops::Range<usize>, focus: bool) {
    workspace.open_file(path);
    reading::with_opened(workspace, path, move |view| {
        let line = usize::try_from(line.saturating_sub(1)).unwrap_or(usize::MAX);
        view.select_columns(line, columns, focus);
    });
}

/// Opens `path` in an editor tab of `workspace`, or brings its tab forward, with the cursor on line `line` at column
/// `column`, both counted from 1 in characters as compilers print them; a column past the end means the line's end.
pub(crate) fn reveal_position(workspace: &Workspace, path: &Path, line: usize, column: usize) {
    workspace.open_file(path);
    reading::with_opened(workspace, path, move |view| {
        place_cursor(view, line, column);
    });
}

pub(super) fn place_cursor(view: &EditorTextView, line: usize, column: usize) {
    let at = {
        let document = view.document();
        let text = document.text();
        let line = line.clamp(1, text.line_count().max(1)) - 1;
        let byte = text
            .offset(line, column.saturating_sub(1), ide_document::Unit::Utf32)
            .ok()
            .or_else(|| text.line_content(line).map(|content| content.end));
        byte.and_then(|byte| text.byte_to_utf16(byte).ok())
    };
    if let Some(at) = at {
        view.setSelectedRange(objc2_foundation::NSRange::new(at, 0));
        view.scrollRangeToVisible(objc2_foundation::NSRange::new(at, 0));
    }
    if let Some(window) = view.window() {
        window.makeFirstResponder(Some(view));
    }
}

pub(crate) fn new_untitled(workspace: &Workspace, font_size: f64) {
    add_tab(
        workspace,
        Document::untitled(""),
        (None, t("Ohne Titel")),
        font_size,
        false,
        RecoveryId::new(),
    );
}

/// Adds an editor tab with `key` and `title`, which takes the focus unless it is a preview the user is only looking at.
pub(super) fn add_tab(
    workspace: &Workspace,
    document: Document,
    (key, title): (Option<String>, &str),
    font_size: f64,
    preview: bool,
    recovery: RecoveryId,
) -> Retained<EditorTextView> {
    let (view, container) = build_editor(workspace, document, font_size, recovery);
    let id = if preview {
        crate::host::previews_host().add_preview_tab(workspace.id(), key, title, container)
    } else {
        workspace.add_tab(crate::host::style().tab, key, title, container)
    };
    if let Some(id) = id {
        finish_editor(&view, id);
    }
    if !preview && let Some(window) = view.window() {
        window.makeFirstResponder(Some(&view));
    }
    view
}

/// The preview tab of `workspace` that a new preview replaces: one the user did not edit and that is still open.
pub(crate) fn take_preview(cx: &State, workspace: &Workspace) -> Option<TabId> {
    let (tab, key) = cx.previews.borrow_mut().remove(&workspace.id())?;
    let edited = super::tab_editor(cx, workspace, tab).is_some_and(|view| view.document().is_dirty());
    (workspace.tab_with_key(&key) == Some(tab) && !edited).then_some(tab)
}

/// The preview tab of `workspace` with key `key` becomes a tab of its own.
fn keep_preview_of(cx: &State, workspace: WorkspaceId, key: &str) {
    let mut previews = cx.previews.borrow_mut();
    if previews.get(&workspace).is_some_and(|(_, shown)| shown == key) {
        previews.remove(&workspace);
    }
}

/// `tab` of `workspace` becomes a tab of its own if it was the preview, as after an edit.
pub(crate) fn keep_if_preview(cx: &State, workspace: WorkspaceId, tab: TabId) {
    let mut previews = cx.previews.borrow_mut();
    if previews.get(&workspace).is_some_and(|(shown, _)| *shown == tab) {
        previews.remove(&workspace);
    }
}

/// Fills the existing tab without changing its identity or its position in the pane.
pub(crate) fn attach_restored(
    workspace: &Workspace,
    id: TabId,
    host: &NSView,
    document: Document,
    font_size: f64,
    recovery: RecoveryId,
) -> Retained<EditorTextView> {
    let (view, container) = build_editor(workspace, document, font_size, recovery);
    host.addSubview(&container);
    crate::util::pin_edges(&container, host);
    finish_editor(&view, id);
    view
}

pub(super) fn build_editor(
    workspace: &Workspace,
    document: Document,
    font_size: f64,
    recovery: RecoveryId,
) -> (Retained<EditorTextView>, Retained<NSView>) {
    let mtm = workspace.mtm();
    let view = new_view(workspace, document, font_size, recovery);
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), ide_ui_common::style::START_FRAME);
    scroll.setHasVerticalScroller(true);
    scroll.setHasHorizontalScroller(true);
    scroll.setAutohidesScrollers(true);
    if crate::host::style().fixed_insets {
        scroll.setAutomaticallyAdjustsContentInsets(false);
    }
    scroll.setUserInterfaceLayoutDirection(NSUserInterfaceLayoutDirection::LeftToRight);
    scroll.setDocumentView(Some(&view));
    scroll.setHasHorizontalScroller(!wraps(&view));
    follow_width(&scroll, &view);
    let (container, gutter) = container::editor_container(mtm, &scroll, &view);
    let editor: &EditorTextView = &view;
    crate::lsp::attach(editor);
    whitespace::attach(&view, &scroll);
    vim::attach(&view);
    overlay::attach(&view);
    insets::attach(&view);
    crate::host::tools().attached(&view);
    *view.ivars().around.gutter.borrow_mut() = Some(objc2::rc::Weak::from(&*gutter));
    (view, container)
}

/// An editor of `document` in `workspace` at `font_size` points, not yet in a scroll view.
pub(super) fn new_view(
    workspace: &Workspace,
    document: Document,
    font_size: f64,
    recovery: RecoveryId,
) -> Retained<EditorTextView> {
    let view = EditorTextView::create(workspace.mtm(), crate::state(), document, workspace.id(), recovery);
    configure(&view, font_size);
    view
}

pub(super) fn finish_editor(view: &EditorTextView, id: TabId) {
    view.ivars().tab.set(Some(id));
    register(view);
}

/// Adds `view` to the open editors and has it coloured, parsed, compared with its commit and told to its server.
pub(super) fn register(view: &EditorTextView) {
    let serial = view.serial();
    let state = view.cx();
    let id = state.editors().next_id();
    state.editors().insert(id, Weak::from(view));
    {
        let _interval = signpost::begin(signpost::name!("open recolor"));
        highlight::recolor_all(view);
    }
    crate::structure::schedule(view);
    crate::markdown::refresh_bar(view);
    if view.document().read_only().is_some() {
        super::conflict::refresh(view);
    }
    if view.document().is_large() {
        // Reading and showing it freed copies of its text as large as itself, which the allocator would keep; TextKit
        // frees some of its own only once the first frame is drawn.
        ide_core::memory::give_back_now();
        crate::util::after_frame(ide_core::memory::give_back_now);
        ide_core::memory::give_back_soon();
    }
    // The server hears of the file, with the text as it is then, once the tab's first picture is on screen.
    let cx = Rc::downgrade(state);
    crate::util::after_frame(move || {
        if let Some(view) = cx.upgrade().and_then(|cx| crate::find_editor_in(&cx, serial)) {
            let _interval = signpost::begin(signpost::name!("open lsp"));
            let view: &EditorTextView = &view;
            crate::lsp::opened(view);
        }
    });
    changes::reload(view, true);
}

pub(super) fn configure(view: &EditorTextView, font_size: f64) {
    view.ivars().font_size.set(font_size);
    view.setUserInterfaceLayoutDirection(NSUserInterfaceLayoutDirection::LeftToRight);
    view.setRichText(false);
    view.setImportsGraphics(false);
    view.setAllowsUndo(true);
    view.setAutomaticQuoteSubstitutionEnabled(false);
    view.setAutomaticDashSubstitutionEnabled(false);
    view.setAutomaticTextReplacementEnabled(false);
    view.setAutomaticSpellingCorrectionEnabled(false);
    view.setContinuousSpellCheckingEnabled(false);
    view.setSmartInsertDeleteEnabled(false);
    view.setAutomaticLinkDetectionEnabled(false);
    view.setGrammarCheckingEnabled(false);
    view.setAutomaticDataDetectionEnabled(false);
    view.setAutomaticTextCompletionEnabled(false);
    view.setInlinePredictionType(objc2_app_kit::NSTextInputTraitType::No);
    view.setMathExpressionCompletionType(objc2_app_kit::NSTextInputTraitType::No);
    // With any checking type left on, NSTextCheckingController reads and annotates the text around every edit.
    view.setEnabledTextCheckingTypes(0);
    view.setUsesFindBar(true);
    view.setIncrementalSearchingEnabled(true);
    view.setVerticallyResizable(true);
    view.setHorizontallyResizable(true);
    view.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
    view.setTextContainerInset(INSET);
    view.setBackgroundColor(&NSColor::textBackgroundColor());
    show_font(view, font_size);
    let (text, read_only, name) = {
        let document = view.document();
        let name = document.path().map(display_name).unwrap_or_default();
        (document.text().to_string(), document.read_only().is_some(), name)
    };
    {
        let _interval = signpost::begin(signpost::name!("open setString"));
        let _applying = FlagGuard::raise(&view.ivars().applying);
        // What AppKit autoreleases of the text goes here and not at the end of the turn, so the bytes `owned_ns` took
        // are freed before the first frame.
        objc2::rc::autoreleasepool(|_| {
            let string = owned_ns(text).unwrap_or_else(|| ns(&view.document().text().to_string()));
            view.setString(&string);
        });
        // `setString` leaves the cursor at the end of the text.
        view.setSelectedRange(NSRange::new(0, 0));
    }
    indent::configure(view);
    // Markdown is prose, whose paragraphs are single long lines; VS Code wraps it by default as well.
    if crate::host::settings().wrap
        || view
            .document()
            .language()
            .is_some_and(ide_document::syntax::Language::is_markdown)
    {
        set_wrap(view, true);
    }
    view.setEditable(!read_only);
    view.setAccessibilityLabel(Some(&ns(&tf("Editor: {}", &[&name]))));
    view.follow_storage();
}

/// `text` as an `NSString` that takes over its bytes instead of copying them; `None` if Foundation refused them.
fn owned_ns(text: String) -> Option<Retained<NSString>> {
    if text.is_empty() {
        return Some(ns(""));
    }
    let bytes = std::ptr::NonNull::new(text.as_ptr().cast_mut().cast::<std::ffi::c_void>())?;
    let length = text.len();
    let owner = std::cell::Cell::new(Some(text));
    let release = block2::RcBlock::new(move |_: std::ptr::NonNull<std::ffi::c_void>, _: usize| {
        crate::util::guarded((), || drop(owner.take()));
    });
    // SAFETY: `bytes` points to `length` bytes of UTF-8 that `owner` keeps alive and unchanged until the string calls
    // `release`, which drops them.
    unsafe {
        NSString::initWithBytesNoCopy_length_encoding_deallocator(
            NSString::alloc(),
            bytes,
            length,
            objc2_foundation::NSUTF8StringEncoding,
            Some(&release),
        )
    }
}

/// Sets the code font of `font_size` on `view`, for its text and for what is typed.
pub(super) fn show_font(view: &EditorTextView, font_size: f64) {
    let font = style::code_font(font_size);
    view.setFont(Some(&font));
    let attributes = NSDictionary::<NSString, objc2::runtime::AnyObject>::from_retained_objects(
        &[
            constant!(NSFontAttributeName),
            constant!(NSForegroundColorAttributeName),
        ],
        &[font.into(), NSColor::textColor().into()],
    );
    // SAFETY: The dictionary holds a font and a colour under their keys, as typing attributes expect.
    unsafe { view.setTypingAttributes(&attributes) };
}

/// Shows the open `view` at `font_size` points, as a change in the settings asks: its text, the styles of its syntax
/// and Markdown, and the line numbers beside it.
pub(crate) fn set_font_size(view: &EditorTextView, font_size: f64) {
    if view.ivars().font_size.replace(font_size).to_bits() == font_size.to_bits() {
        return;
    }
    show_font(view, font_size);
    highlight::recolor_all(view);
    if let Some(gutter) = view.ivars().around.gutter.borrow().as_ref().and_then(Weak::load) {
        gutter.fit();
    }
    container::redraw_gutter(view);
}

/// Wraps the long lines of `view`, or lets them run on to the right again.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub fn toggle_wrap(view: &EditorTextView) {
    // SAFETY: A text view keeps its text container alive as long as it lives.
    let Some(container) = (unsafe { view.textContainer() }) else {
        return;
    };
    set_wrap(view, !container.widthTracksTextView());
}

/// Wraps long lines at the view's edge, or lets them run on to the right.
pub(super) fn set_wrap(view: &EditorTextView, wrap: bool) {
    // SAFETY: A text view keeps its text container alive as long as it lives.
    let Some(container) = (unsafe { view.textContainer() }) else {
        return;
    };
    container.setWidthTracksTextView(wrap);
    if !wrap {
        container.setContainerSize(NSSize::new(1.0e7, f64::MAX));
    }
    view.setHorizontallyResizable(!wrap);
    if let Some(scroll) = view.enclosingScrollView() {
        scroll.setHasHorizontalScroller(!wrap);
    }
    fit_width(view);
}

/// Keeps a wrapping view as wide as its scroll view shows, whenever that changes size.
pub(super) fn follow_width(scroll: &NSScrollView, view: &EditorTextView) {
    let clip = scroll.contentView();
    clip.setPostsFrameChangedNotifications(true);
    let name = constant!(objc2_app_kit::NSViewFrameDidChangeNotification);
    let editor = Weak::from(view);
    let watch = crate::util::observe(view.mtm(), name, Some(&clip), move |_| {
        if let Some(editor) = editor.load() {
            fit_width_soon(&editor);
        }
    });
    view.ivars().watches.borrow_mut().push(watch);
    fit_width(view);
}

/// Lets a wrapping view take its scroll view's width in its next layout pass, before TextKit lays out the lines on
/// screen there, so that it wraps once per frame however often a drag changed the size before (SN-S3).
fn fit_width_soon(view: &EditorTextView) {
    if !wraps(view) || view.ivars().due.width.replace(true) {
        return;
    }
    view.setNeedsLayout(true);
    // A view outside a window gets no layout pass.
    view.later(objc2::sel!(ideFitWidthDue), 0.0);
}

/// `fit_width` if `fit_width_soon` asked for it since.
pub(super) fn fit_width_due(view: &EditorTextView) {
    if view.ivars().due.width.replace(false) {
        fit_width(view);
    }
}

/// The window's live resize ended: the view takes its final width at once, and what was left for the end of the drag,
/// such as laying out the whole text for a jump (`place::lay_out_whole`), follows when asked for.
pub(super) fn resize_ended(view: &EditorTextView) {
    view.ivars().due.width.set(false);
    fit_width(view);
}

/// Gives a wrapping view the width its scroll view shows, at its left edge, so lines wrap where the view ends; a text
/// view only follows its own frame, which nothing else narrows.
pub(super) fn fit_width(view: &EditorTextView) {
    if !wraps(view) {
        return;
    }
    let Some(scroll) = view.enclosingScrollView() else {
        return;
    };
    let width = scroll.contentSize().width;
    let frame = view.frame();
    if (frame.size.width - width).abs() > 0.5 {
        view.setFrameSize(NSSize::new(width, frame.size.height));
    }
    let clip = scroll.contentView();
    let origin = clip.bounds().origin;
    if origin.x != 0.0 {
        clip.scrollToPoint(NSPoint::new(0.0, origin.y));
        scroll.reflectScrolledClipView(&clip);
    }
}

/// Whether long lines wrap at the view's edge.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub fn wraps(view: &EditorTextView) -> bool {
    // SAFETY: A text view keeps its text container alive as long as it lives.
    unsafe { view.textContainer() }.is_some_and(|c| c.widthTracksTextView())
}
