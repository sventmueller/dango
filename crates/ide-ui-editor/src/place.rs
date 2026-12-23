//! Where a line of the editor lies: positions TextKit 2 gives only for text it has laid out, so the paragraphs asked
//! about are laid out first.

use objc2::DefinedClass;
use objc2::rc::Retained;
use objc2_app_kit::{NSTextLayoutFragment, NSTextLayoutManager};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use crate::highlight;
use crate::view::EditorTextView;

impl EditorTextView {
    /// The UTF-16 offset of the start of `line`.
    pub fn line_start(&self, line: usize) -> Option<usize> {
        let document = self.document();
        let text = document.text();
        text.offset(line, 0, ide_document::Unit::Utf16)
            .ok()
            .and_then(|byte| text.byte_to_utf16(byte).ok())
    }
}

/// The byte offset where the first line on screen starts.
pub fn top_byte(view: &EditorTextView) -> Option<usize> {
    let line = highlight::line_at(view, NSPoint::new(0.0, view.visibleRect().origin.y))?;
    view.document().text().offset(line, 0, ide_document::Unit::Utf16).ok()
}

/// The top of the line holding byte `byte`, in the view's coordinates.
pub fn byte_y(view: &EditorTextView, byte: usize) -> Option<f64> {
    lay_out_whole(view, &*view.textLayoutManager()?, &*view.textContentStorage()?);
    byte_y_near(view, byte)
}

/// `byte_y` for a line beside those on screen, which TextKit 2 places as it placed them without laying out all text.
pub fn byte_y_near(view: &EditorTextView, byte: usize) -> Option<f64> {
    let at = view.document().text().byte_to_utf16(byte).ok()?;
    let layout = view.textLayoutManager()?;
    let content = view.textContentStorage()?;
    let start = objc2_app_kit::NSTextElementProvider::documentRange(&*content).location();
    let location = content.locationFromLocation_withOffset(&start, isize::try_from(at).unwrap_or(isize::MAX))?;
    ensure_paragraph(&layout, &location);
    let fragment = layout.textLayoutFragmentForLocation(&location)?;
    Some(fragment.layoutFragmentFrame().origin.y + view.textContainerOrigin().y)
}

/// Lays out the whole text of `view`, once per revision and size of the view. TextKit 2 places a fragment by estimated
/// heights until all text is laid out, and a jump would land beside it.
fn lay_out_whole(
    view: &EditorTextView,
    layout: &objc2_app_kit::NSTextLayoutManager,
    content: &objc2_app_kit::NSTextContentStorage,
) {
    let revision = view.document().revision();
    let size = view.frame().size;
    match view.ivars().laid_out.get() {
        Some((seen, laid)) if seen == revision && laid == size => return,
        // While a size is dragged every frame has another one, and the estimates do until the drag ends (SN-S3).
        Some((seen, _)) if seen == revision && ide_ui_common::util::live::dragging(view) => return,
        _ => {}
    }
    layout.ensureLayoutForRange(&objc2_app_kit::NSTextElementProvider::documentRange(content));
    view.ivars().laid_out.set(Some((revision, view.frame().size)));
}

/// Lays out the paragraph at `location`. A paragraph TextKit has not laid out yet answers with a fragment of its
/// estimate, without line fragments, which a later edit trips over as one of no text
/// ("NSTextLayoutManagerBreakOnNilContentManager").
pub(super) fn ensure_paragraph(
    layout: &objc2_app_kit::NSTextLayoutManager,
    location: &objc2::runtime::ProtocolObject<dyn objc2_app_kit::NSTextLocation>,
) {
    if let Some(range) = objc2_app_kit::NSTextRange::initWithLocation_endLocation(
        <objc2_app_kit::NSTextRange as objc2::AllocAnyThread>::alloc(),
        location,
        Some(location),
    ) {
        layout.ensureLayoutForRange(&range);
    }
}

/// `line_rect` of a line that may lie outside what TextKit laid out, such as the paused line of a debugger, laying
/// its paragraph out first.
pub fn laid_out_line_rect(editor: &EditorTextView, line: usize) -> Option<NSRect> {
    let at = editor.line_start(line)?;
    let (layout, content) = (editor.textLayoutManager()?, editor.textContentStorage()?);
    let start = objc2_app_kit::NSTextElementProvider::documentRange(&*content).location();
    let location = content.locationFromLocation_withOffset(&start, isize::try_from(at).ok()?)?;
    let fragment = layout.textLayoutFragmentForLocation(&location)?;
    if crate::gaps::line_fragments(&fragment).is_none() {
        ensure_paragraph(&layout, &location);
    }
    line_rect(editor, line)
}

/// `byte_y_near` once the change before it is laid out: until the viewport is laid out again, the paragraphs on screen
/// keep the place they had before text above them changed.
pub(crate) fn byte_y_below_changes(view: &EditorTextView, byte: usize) -> Option<f64> {
    view.textLayoutManager()?
        .textViewportLayoutController()
        .layoutViewport();
    byte_y_near(view, byte)
}

/// The location of UTF-16 offset `at` in `view`, with the fragment of its paragraph laid out.
fn laid_out_at(
    view: &EditorTextView,
    layout: &NSTextLayoutManager,
    at: usize,
) -> Option<Retained<NSTextLayoutFragment>> {
    let content = view.textContentStorage()?;
    let start = objc2_app_kit::NSTextElementProvider::documentRange(&*content).location();
    let location = content.locationFromLocation_withOffset(&start, isize::try_from(at).ok()?)?;
    ensure_paragraph(layout, &location);
    layout.textLayoutFragmentForLocation(&location)
}

/// Scrolls `view` so UTF-16 offset `at` shows in a large file (E235). AppKit's `scrollRangeToVisible` and
/// `relocateViewportToTextLocation` lay out and keep every paragraph up to it, while TextKit 2 places a paragraph it
/// lays out alone where its estimate of the text above puts it.
pub(crate) fn reveal_far(view: &EditorTextView, at: usize) {
    let Some(layout) = view.textLayoutManager() else {
        return;
    };
    let Some(last) = view.document().text().len_utf16().checked_sub(1) else {
        return;
    };
    let Some(fragment) = laid_out_at(view, &layout, at.min(last)) else {
        return;
    };
    let inset = view.textContainerOrigin().y;
    let visible = view.visibleRect();
    let line = fragment.layoutFragmentFrame();
    let top = line.origin.y + inset;
    let bottom = top + line.size.height;
    let y = if top < visible.origin.y {
        top
    } else if bottom > visible.origin.y + visible.size.height {
        bottom - visible.size.height + inset
    } else {
        return;
    };
    view.scrollPoint(NSPoint::new(visible.origin.x, y.max(0.0)));
    layout.textViewportLayoutController().layoutViewport();
}

/// The UTF-16 range of the lines on screen, with a margin.
pub(crate) fn visible_utf16(view: &EditorTextView) -> std::ops::Range<usize> {
    utf16_in(view, view.visibleRect())
}

/// The UTF-16 range of the lines laid out in `rect` of the view, with a margin of lines on both sides.
pub fn utf16_in(view: &EditorTextView, rect: NSRect) -> std::ops::Range<usize> {
    let lines = highlight::lines_in(view, rect);
    let length = view.document().text().len_utf16();
    let start = view.line_start(lines.start).unwrap_or(0);
    let end = view.line_start(lines.end).unwrap_or(length);
    start..end.max(start)
}

/// The rectangle of line `line` across the whole width of `editor`.
pub fn line_rect(editor: &EditorTextView, line: usize) -> Option<NSRect> {
    let at = editor.line_start(line)?;
    let layout = editor.textLayoutManager()?;
    let content = editor.textContentStorage()?;
    let start = objc2_app_kit::NSTextElementProvider::documentRange(&*content).location();
    let location = content.locationFromLocation_withOffset(&start, isize::try_from(at).ok()?)?;
    let fragment = layout.textLayoutFragmentForLocation(&location)?;
    let frame = fragment.layoutFragmentFrame();
    let origin = editor.textContainerOrigin();
    Some(NSRect::new(
        NSPoint::new(0.0, frame.origin.y + origin.y),
        NSSize::new(editor.bounds().size.width, frame.size.height),
    ))
}
