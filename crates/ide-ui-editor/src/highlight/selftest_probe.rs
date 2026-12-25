//! The self-test's hooks of `highlight.rs`.

use super::*;
use objc2_app_kit::NSColor;

/// Whether the lines on screen show the colours the document has for them, for the self-test.
pub fn colours_painted(view: &EditorTextView) -> bool {
    let visible = visible_lines(view);
    !view.ivars().paint.unpainted.borrow().meets(&visible)
        && !view.ivars().paint.unstyled.borrow().meets(&on_screen(view, &visible))
}

/// The colour shown at UTF-16 offset `at`: the lexing's or the server's where one paints it, else the storage's.
pub(crate) fn shown_color(view: &EditorTextView, at: usize) -> Option<Retained<AnyObject>> {
    let key = constant!(NSForegroundColorAttributeName);
    let (layout, content) = layout_of(view)?;
    let start = content.documentRange().location();
    let location = content.locationFromLocation_withOffset(&start, isize::try_from(at).ok()?)?;
    let found = std::cell::RefCell::new(None);
    let block = block2::RcBlock::new(
        |_: std::ptr::NonNull<NSTextLayoutManager>,
         attributes: std::ptr::NonNull<objc2_foundation::NSDictionary<objc2_foundation::NSString, AnyObject>>,
         range: std::ptr::NonNull<objc2_app_kit::NSTextRange>| {
            crate::util::guarded(objc2::runtime::Bool::NO, || {
                // SAFETY: TextKit hands a valid dictionary and range for the duration of the call.
                let (attributes, range) = unsafe { (attributes.as_ref(), range.as_ref()) };
                let from = content.offsetFromLocation_toLocation(&start, &range.location());
                if usize::try_from(from).is_ok_and(|from| from <= at) {
                    *found.borrow_mut() = attributes.objectForKey(key);
                }
                objc2::runtime::Bool::NO
            })
        },
    );
    layout.enumerateRenderingAttributesFromLocation_reverse_usingBlock(&location, false, &block);
    found.take().or_else(|| {
        let storage = view.storage()?;
        // SAFETY: The caller's index lies inside the text; no effective range is asked for.
        unsafe { storage.attribute_atIndex_effectiveRange(key, at, std::ptr::null_mut()) }
    })
}

/// One bracket of a line as the editor shows it, for the self-test (E351).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BracketSeen {
    /// The UTF-16 column in its line.
    pub column: u32,
    pub depth: u32,
    /// It certainly has no partner.
    pub missing: bool,
    /// The colour on screen is the one of its depth, or red for one without a partner.
    pub coloured: bool,
}

/// The brackets of `line` of `view`, from 0, as the screen shows them, for the self-test.
pub fn brackets_shown(view: &EditorTextView, line: usize) -> Vec<BracketSeen> {
    let (depths, whole) = {
        let document = view.document();
        let text = document.text();
        let depths = document.bracket_depths(line..line + 1);
        (depths, line_range(text, line, text.len_utf16()))
    };
    let Some(whole) = whole else {
        return Vec::new();
    };
    depths
        .into_iter()
        .flatten()
        .map(|bracket| {
            let shown = shown_color(
                view,
                whole.location + usize::try_from(bracket.column).unwrap_or(usize::MAX),
            );
            let coloured = match (
                shown.as_deref().and_then(|c| c.downcast_ref::<NSColor>()),
                brackets::color(&bracket),
            ) {
                (Some(shown), Some(wanted)) => same_colour(shown, &wanted),
                _ => false,
            };
            BracketSeen {
                column: bracket.column,
                depth: bracket.depth,
                missing: bracket.partner == ide_document::syntax::Partner::Missing,
                coloured,
            }
        })
        .collect()
}

/// Whether `a` and `b` give the same sRGB colour in the current appearance.
fn same_colour(a: &NSColor, b: &NSColor) -> bool {
    let space = objc2_app_kit::NSColorSpace::sRGBColorSpace();
    let parts = |colour: &NSColor| {
        colour.colorUsingColorSpace(&space).map(|c| {
            [
                c.redComponent(),
                c.greenComponent(),
                c.blueComponent(),
                c.alphaComponent(),
            ]
        })
    };
    match (parts(a), parts(b)) {
        (Some(a), Some(b)) => a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01),
        _ => false,
    }
}
