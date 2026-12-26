//! Opening a file in an editor tab, and setting up the view: its font, its wrapping and what it follows.

use std::path::{Path, PathBuf};

use ide_core::lane::{Answer, READS, Refused};
use ide_core::signpost;
use ide_document::Document;
use ide_document::recovery::{Recovered, RecoveryId};
use ide_ui_common::alert::warn;
use ide_ui_common::ground;
use ide_ui_common::paint;
use objc2::rc::{Retained, Weak};
use objc2::{AllocAnyThread, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSFontAttributeName, NSForegroundColorAttributeName, NSScrollView, NSUserInterfaceLayoutDirection,
    NSView,
};
use objc2_foundation::{NSDictionary, NSRange, NSSize, NSString};
use splat_i18n::{t, tf};

use crate::editors::{editor_for, tab_title};
use crate::file::update_dirty;
use crate::util::{FlagGuard, constant, display_name, ns};
use crate::view::{EditorTextView, State, Way, editors_in};
use crate::{changes, container, highlight, indent, overlay, reading, style, vim, whitespace};
use ide_ui_common::workspace_host::{Files, TabId, Tabs, Workspace, WorkspaceId};

/// How often a read the lane refused for being full asks again.
const RETRIES: u32 = 100;

/// The room between an editor's text and its edges.
pub(super) const INSET: NSSize = NSSize::new(6.0, 8.0);

/// Opens `path` in an editor tab of `workspace`, or brings its open tab to the front; with `preview` in the
/// workspace's preview tab. Shows an alert when it cannot be read.
pub(crate) fn open_tab(cx: &State, workspace: &Workspace, path: &Path, font_size: f64, preview: bool) {
    let key = path.to_string_lossy();
    if let Some(tab) = workspace.tab_with_key(&key) {
        if !preview {
            workspace.keep_tab(tab);
        }
        workspace.select_tab(&key);
        return;
    }
    read(cx, workspace, path, font_size, preview);
}

/// Reads `path` on the read lane and opens its tab: now if the read is quick, else once it is done. A second open
/// while the read runs starts no second one, so the file still gets one document.
fn read(cx: &State, workspace: &Workspace, path: &Path, font_size: f64, preview: bool) {
    let (window, way) = (workspace.id(), cx.way());
    let reads = &cx.editor().reads;
    if reads.join(window, path, preview) {
        return;
    }
    let source = path.to_path_buf();
    let charset = crate::host::disk_host().charset(path);
    match READS.ask_within(crate::util::BUDGET, move || reading::read_file(&source, charset)) {
        Ok(Answer::Now(document)) => opened(cx, workspace, path, reading::finished(document), font_size, preview),
        Ok(Answer::Later(pending)) => {
            reads.start(window, path.to_path_buf(), preview);
            let path = path.to_path_buf();
            pending.then(move |document| arrived(&way, window, path, document, font_size));
        }
        Err(Refused::Full | Refused::Stopped) => {
            reads.start(window, path.to_path_buf(), preview);
            read_later(way, window, path.to_path_buf(), font_size, 0);
        }
    }
}

fn arrived(way: &Way, window: WorkspaceId, path: PathBuf, document: Option<std::io::Result<Document>>, font_size: f64) {
    way.soon(move |cx| open_late(cx, window, &path, reading::finished(document), font_size));
}

/// Asks the read lane again for the read of `path` that it refused for being full, never reading on the main thread;
/// after `RETRIES` the open ends as an interrupted read.
fn read_later(way: Way, window: WorkspaceId, path: PathBuf, font_size: f64, tries: u32) {
    crate::util::main_after(crate::util::RETRY, move || {
        let read = path.clone();
        let (late, back) = (path.clone(), way.clone());
        let charset = crate::host::disk_host().charset(&path);
        let queued = READS.ask(
            move || reading::read_file(&read, charset),
            move |document| arrived(&back, window, late, document, font_size),
        );
        match queued {
            Ok(()) => {}
            Err(_) if tries < RETRIES => read_later(way, window, path, font_size, tries + 1),
            Err(_) => {
                way.with(|cx| open_late(cx, window, &path, reading::finished(None), font_size));
            }
        }
    });
}

fn open_late(cx: &State, window: WorkspaceId, path: &Path, document: std::io::Result<Document>, font_size: f64) {
    let Some((workspace, waiting, kept)) = cx.editor().reads.finish_in(window, path, Workspace::open) else {
        return;
    };
    if !workspace.select_tab(&path.to_string_lossy()) {
        opened(cx, &workspace, path, document, font_size, !kept);
    }
    if let Some(view) = editor_for(cx, &workspace, path) {
        for then in waiting {
            then(&view);
        }
    }
}

fn opened(
    cx: &State,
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
        cx,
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
pub(crate) fn open_recovered(
    cx: &State,
    workspace: &Workspace,
    recovered: Recovered,
    font_size: f64,
) -> Retained<EditorTextView> {
    let id = recovered.pending.id.clone();
    let path = recovered.pending.path.clone();
    let (key, title) = match &path {
        Some(path) => (Some(path.to_string_lossy().into_owned()), tab_title(path)),
        None => (None, t("Ohne Titel").to_string()),
    };
    let view = add_tab(
        cx,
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
pub(crate) fn reveal(
    cx: &State,
    workspace: &Workspace,
    path: &Path,
    line: u64,
    columns: std::ops::Range<usize>,
    focus: bool,
) {
    workspace.open_file(path);
    reading::with_opened(cx, workspace, path, move |view| {
        let line = usize::try_from(line.saturating_sub(1)).unwrap_or(usize::MAX);
        view.select_columns(line, columns, focus);
    });
}

/// Opens `path` in an editor tab of `workspace`, or brings its tab forward, with the cursor on line `line` at column
/// `column`, both counted from 1 in characters as compilers print them; a column past the end means the line's end.
pub(crate) fn reveal_position(cx: &State, workspace: &Workspace, path: &Path, line: usize, column: usize) {
    workspace.open_file(path);
    reading::with_opened(cx, workspace, path, move |view| {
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

pub(crate) fn new_untitled(cx: &State, workspace: &Workspace, font_size: f64) {
    add_tab(
        cx,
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
    cx: &State,
    workspace: &Workspace,
    document: Document,
    (key, title): (Option<String>, &str),
    font_size: f64,
    preview: bool,
    recovery: RecoveryId,
) -> Retained<EditorTextView> {
    let (view, container) = build_editor(cx, workspace, document, font_size, recovery);
    let id = if preview {
        keep_edited(cx, workspace);
        workspace.add_preview_tab(crate::host::style().tab, key, title, container)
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

/// Keeps the tabs of edited documents, whose tabs show the edit only at the end of its turn, before a preview could
/// take the place of one.
fn keep_edited(cx: &State, workspace: &Workspace) {
    for view in editors_in(cx, workspace) {
        if let Some(tab) = view.ivars().tab.get().filter(|_| view.document().is_dirty()) {
            workspace.keep_tab(tab);
        }
    }
}

/// Fills the existing tab without changing its identity or its position in the pane.
pub(crate) fn attach_restored(
    cx: &State,
    workspace: &Workspace,
    id: TabId,
    host: &NSView,
    document: Document,
    font_size: f64,
    recovery: RecoveryId,
) -> Retained<EditorTextView> {
    let (view, container) = build_editor(cx, workspace, document, font_size, recovery);
    host.addSubview(&container);
    crate::util::pin_edges(&container, host);
    finish_editor(&view, id);
    view
}

pub(super) fn build_editor(
    cx: &State,
    workspace: &Workspace,
    document: Document,
    font_size: f64,
    recovery: RecoveryId,
) -> (Retained<EditorTextView>, Retained<NSView>) {
    let mtm = workspace.mtm();
    let view = new_view(cx, workspace, document, font_size, recovery);
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), ide_ui_common::style::START_FRAME);
    // The text view fills it, and a second ground would add up with a translucent one.
    scroll.setDrawsBackground(false);
    scroll.setHasVerticalScroller(true);
    scroll.setHasHorizontalScroller(true);
    scroll.setAutohidesScrollers(true);
    if crate::host::style().fixed_insets {
        scroll.setAutomaticallyAdjustsContentInsets(false);
    }
    scroll.setUserInterfaceLayoutDirection(NSUserInterfaceLayoutDirection::LeftToRight);
    scroll.setDocumentView(Some(&view));
    scroll.setHasHorizontalScroller(!crate::wrapping::wraps(&view));
    crate::wrapping::follow_width(&scroll, &view);
    let (container, gutter) = container::editor_container(mtm, &scroll, &view);
    #[cfg(feature = "lsp")]
    crate::lsp::attach(&*view);
    whitespace::attach(&view, &scroll);
    vim::attach(&view);
    overlay::attach(&view);
    #[cfg(feature = "lsp")]
    attach_insets(&view);
    crate::host::tools().attached(&view);
    view.ivars().around.gutter.put(&gutter);
    (view, container)
}

/// An editor of `document` in `workspace` at `font_size` points, not yet in a scroll view.
pub(super) fn new_view(
    cx: &State,
    workspace: &Workspace,
    document: Document,
    font_size: f64,
    recovery: RecoveryId,
) -> Retained<EditorTextView> {
    let view = crate::wired::create(workspace.mtm(), cx.clone(), document, workspace.id(), recovery);
    configure(&view, font_size);
    view
}

pub(super) fn finish_editor(view: &EditorTextView, id: TabId) {
    view.ivars().tab.set(Some(id));
    crate::auto_save::watch(view);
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
    for extra in view.parts().extras() {
        extra.language_changed(view);
    }
    crate::markdown::refresh_bar(view);
    if view.document().read_only().is_some() {
        crate::conflict::refresh(view);
    }
    if view.document().is_large() {
        // Reading and showing it freed copies of its text as large as itself, which the allocator would keep; TextKit
        // frees some of its own only once the first frame is drawn.
        ide_core::memory::give_back_now();
        crate::util::after_frame(ide_core::memory::give_back_now);
        ide_core::memory::give_back_soon();
    }
    // The server hears of the file, with the text as it is then, once the tab's first picture is on screen.
    let way = state.way();
    crate::util::after_frame(move || {
        if let Some(view) = way.with(|cx| crate::view::find_editor(cx, serial)).flatten() {
            let _interval = signpost::begin(signpost::name!("open lsp"));
            for extra in view.parts().extras() {
                extra.opened(&view);
            }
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
    view.setBackgroundColor(&ground::document());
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
    crate::wrapping::opened(view);
    view.setEditable(!read_only);
    view.setAccessibilityLabel(Some(&ns(&tf("Editor: {}", &[&name]))));
    view.follow_storage();
    crate::long_lines::opened(view);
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
        &[font.into(), paint::editor_text().into()],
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
    for extra in view.parts().extras() {
        extra.font_changed(view);
    }
    crate::ruler::fit(view, false);
    crate::columns::redraw_gutter(view);
}

/// Has `view` show text that is not in its file.
#[cfg(feature = "lsp")]
pub(super) fn attach_insets(view: &EditorTextView) {
    crate::insets::attach(view);
    crate::inset_fragment::attach(view);
}
