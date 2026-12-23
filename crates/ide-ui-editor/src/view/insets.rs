//! The texts an editor shows that are not in the file (E81), as it holds them.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2_foundation::NSRect;

use super::EditorTextView;

/// The part of the app an inset belongs to; each sets and clears its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layer {
    /// What edit prediction proposes to write at the caret, and where a proposal elsewhere waits (E92); first in a gap
    /// and at a line's end, right where the caret is.
    Prediction,
    /// The language server's inlay hints (E83).
    Inlay,
    /// The values of the paused frame's variables at the ends of the lines that use them (E94).
    Debug,
    /// The most serious diagnostic of a line (E130).
    Diagnostics,
    /// Who changed the cursor's line last (E86); at a line's end the first to give way when room runs out.
    Blame,
}

/// Where an inset wants to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Before the character at its offset, in a gap of the line; at the line's end where no character precedes it.
    Inline,
    /// After the end of its offset's line.
    LineEnd,
}

/// What a click on an inset does.
pub type Action = Rc<dyn Fn(&EditorTextView)>;

/// One text that is not in the file.
#[derive(Clone)]
pub struct Inset {
    /// The UTF-16 offset it belongs to.
    pub at: usize,
    pub text: String,
    pub place: Place,
    /// What the mouse resting on it shows.
    pub tooltip: Option<String>,
    /// What a click on it does; without one a click goes on to the text.
    pub action: Option<Action>,
    /// Room for a space before it, as the language server asks.
    pub pad_left: bool,
    /// Room for a space after it.
    pub pad_right: bool,
    /// Ghost text: drawn as code would be, italic in the secondary colour and without a box, with the caret before it;
    /// at a line's end it follows the text without a space.
    pub ghost: bool,
    /// How serious it is, shown with a symbol before the text in the severity's colour.
    pub severity: Option<ide_ui_lsp::Severity>,
    /// Its width on screen, with its margins, measured when it is set.
    pub(crate) width: f64,
}

impl Inset {
    /// `text` at the UTF-16 offset `at`, without a tooltip or an action.
    pub fn new(at: usize, text: impl Into<String>, place: Place) -> Inset {
        Inset {
            at,
            text: text.into(),
            place,
            tooltip: None,
            action: None,
            pad_left: false,
            pad_right: false,
            ghost: false,
            severity: None,
            width: 0.0,
        }
    }
}

impl std::fmt::Debug for Inset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inset")
            .field("at", &self.at)
            .field("text", &self.text)
            .field("place", &self.place)
            .field("clickable", &self.action.is_some())
            .finish_non_exhaustive()
    }
}

/// A kern attribute this module put on a code point, with its value.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Kerned {
    pub(crate) range: Range<usize>,
    pub(crate) width: f64,
    /// Whether the caret after the kerned code point stands at the gap's left edge, before ghost text.
    pub(crate) left: bool,
}

/// Where an inset was drawn last, in the editor's coordinates.
#[derive(Debug, Clone)]
pub struct Shown {
    pub rect: NSRect,
    pub layer: Layer,
    /// Its place among the insets of its layer.
    pub index: usize,
    /// Whether it sits in a gap of its line rather than after the line's end.
    pub in_gap: bool,
    /// For a gap, the offset after the character it follows, where the caret stands right of the gap.
    pub gap_end: Option<usize>,
}

/// What an editor shows that is not in its text.
#[derive(Default)]
pub(crate) struct Insets {
    pub(crate) layers: Vec<(Layer, Vec<Inset>)>,
    pub(crate) kerned: Vec<Kerned>,
    /// Text an edit put in since the last settling, which may have taken a kern attribute from its neighbour.
    pub(crate) sweep: Option<Range<usize>>,
    /// A layer changed since the last settling, so every gap is looked at again, not only those near an edit.
    pub(crate) full: bool,
    pub(crate) shown: Vec<Shown>,
    pub(crate) rotor: Option<Retained<NSObject>>,
    /// The text layout's delegate that makes the fragments that draw the insets; the layout holds it weakly.
    pub(crate) layout: Option<Retained<NSObject>>,
    pub(crate) widths: Widths,
}

/// The widths of the texts insets showed, for the font size they were measured at.
#[derive(Default)]
pub(crate) struct Widths {
    pub(crate) font_size: f64,
    /// By whether the text is ghost text and the text shown.
    pub(crate) texts: HashMap<(bool, String), f64>,
}
