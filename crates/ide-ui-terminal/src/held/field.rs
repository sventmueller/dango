//! The input field of a terminal view (E7) and what the view keeps for it: the field with its chips, colours and faint
//! suggestion, the state the shell's marks move, and what the history suggests.

pub(crate) mod chips;
pub(crate) mod colour;
pub(crate) mod look;
pub(crate) mod model;
pub(crate) mod toggle;
pub(crate) mod vim;

use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;

use ide_ui_common::paint;
use ide_ui_common::ui_size::{self, Aspect};
use ide_ui_common::util::ns;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSAccessibility, NSFont, NSLayoutConstraint, NSScrollView, NSTextInputClient, NSTextView, NSView};
use objc2_foundation::{NSPoint, NSRange, NSRect, NSSize};

use self::model::Field;
use self::toggle::{FieldToggle, Look};

/// The most lines the field grows to before it scrolls.
pub(crate) const MOST_LINES: f64 = 8.0;

/// The room around the text inside its view.
const TEXT_INSET: NSSize = NSSize::new(0.0, 3.0);

/// The room a text container keeps at each end of a line, AppKit's default.
const LINE_PADDING: f64 = 5.0;

/// Whether a field that shows takes the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Focus {
    Take,
    Leave,
}

/// The field of one session view.
pub(crate) struct InputField {
    pub(crate) root: Retained<look::Backdrop>,
    pub(crate) text: Retained<NSTextView>,
    pub(crate) height: Retained<NSLayoutConstraint>,
    /// Vim's mode, in grey at the right.
    pub(crate) hint: Retained<objc2_app_kit::NSTextField>,
    /// The rest of the suggested line, faint right after the text; → takes it.
    pub(crate) ghost: Retained<objc2_app_kit::NSTextField>,
    /// The colours of the text, the suggestion and the command's parts.
    pub(crate) colours: RefCell<colour::Colours>,
    /// What the empty field asks for.
    pub(crate) placeholder: Retained<objc2_app_kit::NSTextField>,
    /// The folder and the branch above the text.
    pub(crate) chips: chips::Chips,
}

impl InputField {
    /// A hidden field around `text`, a text view on TextKit 2.
    pub(crate) fn new(mtm: MainThreadMarker, text: Retained<NSTextView>) -> InputField {
        text.setRichText(false);
        text.setAllowsUndo(true);
        text.setAutomaticQuoteSubstitutionEnabled(false);
        text.setAutomaticDashSubstitutionEnabled(false);
        text.setAutomaticTextReplacementEnabled(false);
        text.setAutomaticSpellingCorrectionEnabled(false);
        text.setContinuousSpellCheckingEnabled(false);
        text.setSmartInsertDeleteEnabled(false);
        text.setTextContainerInset(TEXT_INSET);
        text.setDrawsBackground(false);
        text.setVerticallyResizable(true);
        text.setHorizontallyResizable(false);
        text.setAutoresizingMask(objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable);
        text.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(400.0, 28.0)));
        text.setAccessibilityLabel(Some(&ns(splat_i18n::t("Befehlszeile"))));
        let scroll = NSScrollView::new(mtm);
        scroll.setDocumentView(Some(&text));
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setBorderType(objc2_app_kit::NSBorderType::NoBorder);
        scroll.setDrawsBackground(false);
        let hint = ide_ui_common::util::label(mtm, "");
        hint.setTextColor(Some(&paint::text_faint()));
        hint.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingHead);
        hint.setAlignment(objc2_app_kit::NSTextAlignment::Right);
        ide_ui_common::util::hide_from_voiceover(&hint);
        let ghost = ide_ui_common::util::label(mtm, "");
        ghost.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByClipping);
        ghost.setHidden(true);
        ide_ui_common::util::hide_from_voiceover(&ghost);
        text.addSubview(&ghost);
        let placeholder = ide_ui_common::util::label(mtm, splat_i18n::t("Befehl eingeben"));
        placeholder.setTextColor(Some(&paint::placeholder()));
        ide_ui_common::util::hide_from_voiceover(&placeholder);
        text.setAccessibilityPlaceholderValue(Some(&ns(splat_i18n::t("Befehl eingeben"))));
        let root = look::Backdrop::new(mtm);
        let chips = chips::Chips::new(mtm);
        lay_out(&root, chips.view(), &scroll, &placeholder, &hint);
        let height = root.heightAnchor().constraintEqualToConstant(30.0);
        height.setActive(true);
        root.setHidden(true);
        InputField {
            root,
            text,
            height,
            hint,
            ghost,
            colours: RefCell::new(colour::Colours::of(&ide_ui_terminal_render::palette::theme(
                false, false,
            ))),
            placeholder,
            chips,
        }
    }

    pub(crate) fn view(&self) -> &NSView {
        &self.root
    }

    /// What the grey hint says now.
    pub(crate) fn hint(&self) -> String {
        self.hint.stringValue().to_string()
    }

    /// Shows `hint` in grey at the right, or nothing.
    pub(crate) fn set_hint(&self, hint: Option<&str>) {
        self.hint.setStringValue(&ns(hint.unwrap_or_default()));
    }

    /// The rest of the suggested line that shows after the text.
    pub(crate) fn ghost(&self) -> String {
        if self.ghost.isHidden() {
            return String::new();
        }
        self.ghost.stringValue().to_string()
    }

    /// Shows `ghost` faint right after the text, or nothing.
    pub(crate) fn set_ghost(&self, ghost: Option<&str>) {
        self.ghost.setStringValue(&ns(ghost.unwrap_or_default()));
        self.place_ghost();
        self.placeholder
            .setHidden(!self.text().is_empty() || !self.ghost.isHidden());
    }

    /// Puts the suggestion where the text ends, as far as the field has room; it stays away when the text does not end
    /// on its last visible line.
    fn place_ghost(&self) {
        let wanted = !self.ghost.stringValue().is_empty();
        let end = self.text.string().length();
        let Some(caret) = wanted.then(|| self.rect_of_utf16(end, &self.text)).flatten() else {
            self.ghost.setHidden(true);
            return;
        };
        let room = self.text.bounds().size.width - caret.origin.x - LINE_PADDING;
        let size = self.ghost.intrinsicContentSize();
        if room < 1.0 {
            self.ghost.setHidden(true);
            return;
        }
        // A label draws its text a little in from its frame, as its cell pads it.
        let padding = 2.0;
        self.ghost.setFrame(NSRect::new(
            NSPoint::new(
                caret.origin.x - padding,
                caret.origin.y + ((caret.size.height - size.height) / 2.0).round(),
            ),
            NSSize::new(room + padding, size.height),
        ));
        self.ghost.setHidden(false);
    }

    /// The rectangle of the text from UTF-16 offset `at` on, as input methods ask for it, in `view`'s coordinates.
    fn rect_of_utf16(&self, at: usize, view: &NSView) -> Option<NSRect> {
        let window = self.text.window()?;
        // SAFETY: An empty range within the text; no actual range is asked for.
        let screen = unsafe {
            self.text
                .firstRectForCharacterRange_actualRange(NSRange::new(at, 0), std::ptr::null_mut())
        };
        if screen.size.height <= 0.0 {
            return None;
        }
        let in_window = window.convertRectFromScreen(screen);
        Some(view.convertRect_fromView(in_window, None))
    }

    /// Where the text from byte `byte` on shows, in `view`'s coordinates.
    pub(crate) fn rect_of(&self, byte: usize, view: &NSView) -> Option<NSRect> {
        let text = self.text();
        let at = text.get(..byte).map_or(0, |head| head.encode_utf16().count());
        self.rect_of_utf16(at, view)
    }

    /// Takes up the terminal's face and colours.
    pub(crate) fn style(&self, font: &NSFont, theme: &ide_ui_terminal_render::palette::Theme) {
        let colours = colour::Colours::of(theme);
        let background = colour::ns_colour(theme.palette.background);
        self.text.setFont(Some(font));
        self.text.setTextColor(Some(&colours.text));
        self.text.setInsertionPointColor(Some(&colours.text));
        self.root.set_ground(&background);
        self.hint.setFont(Some(font));
        self.ghost.setFont(Some(font));
        self.ghost.setTextColor(Some(&colours.ghost));
        self.placeholder.setFont(Some(font));
        *self.colours.borrow_mut() = colours;
        self.fit();
        self.place_ghost();
    }

    /// Shows or hides the field; a shown field takes the keyboard as `focus` says.
    pub(crate) fn set_visible(&self, visible: bool, focus: Focus) {
        self.root.setHidden(!visible);
        if visible
            && focus == Focus::Take
            && let Some(window) = self.root.window()
        {
            window.makeFirstResponder(Some(&self.text));
        }
    }

    pub(crate) fn is_visible(&self) -> bool {
        !self.root.isHidden()
    }

    /// Whether the field has the keyboard.
    pub(crate) fn has_focus(&self) -> bool {
        self.root
            .window()
            .and_then(|window| window.firstResponder())
            .is_some_and(|responder| {
                let responder: &AnyObject = &responder;
                let own: &AnyObject = &self.text;
                std::ptr::eq(responder, own)
            })
    }

    pub(crate) fn text(&self) -> String {
        text_of(&self.text)
    }

    pub(crate) fn set_text(&self, text: &str) {
        set_text(&self.text, text);
    }

    /// Grows the field with its lines, up to `MOST_LINES`.
    pub(crate) fn fit(&self) {
        let font = self.text.font();
        let line = font.map_or(16.0, |font| font.ascender() - font.descender() + font.leading());
        let text = self.text();
        self.placeholder.setHidden(!text.is_empty() || !self.ghost.isHidden());
        let lines = (text.matches('\n').count() + 1) as f64;
        let around = look::TOP + ui_size::scaled(chips::HEIGHT) + look::GAP + 2.0 * TEXT_INSET.height + look::BOTTOM;
        self.height.setConstant(lines.min(MOST_LINES) * line.ceil() + around);
    }

    /// Shows the folder and the branch above the text.
    pub(crate) fn show_context(&self, folder: &str, branch: Option<&str>) {
        self.chips.show(folder, branch);
    }

    /// What the chips above the text say, folder first.
    pub(crate) fn context(&self) -> Vec<String> {
        self.chips.texts()
    }
}

/// Puts the chips along the top of `root`, below its separator, and the text with its placeholder and hint below
/// them; the text's glyphs start where the chips do.
pub(crate) fn lay_out(root: &NSView, chips: &NSView, scroll: &NSView, placeholder: &NSView, hint: &NSView) {
    for view in [chips, scroll, placeholder, hint] {
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        root.addSubview(view);
    }
    let below_chips = |constraint: Retained<NSLayoutConstraint>, room: f64| {
        ui_size::keep(&*constraint, Aspect::Length, move |constraint| {
            constraint.setConstant(look::TOP + ui_size::scaled(chips::HEIGHT) + look::GAP + room);
        });
        constraint
    };
    let glyphs = look::MARGIN_X;
    ide_ui_common::util::activate([
        chips
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&root.leadingAnchor(), look::MARGIN_X),
        chips
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&root.trailingAnchor(), -look::MARGIN_X),
        chips
            .topAnchor()
            .constraintEqualToAnchor_constant(&root.topAnchor(), look::TOP),
        scroll
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&root.leadingAnchor(), glyphs - LINE_PADDING),
        scroll
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&root.trailingAnchor(), -(glyphs - LINE_PADDING)),
        below_chips(scroll.topAnchor().constraintEqualToAnchor(&root.topAnchor()), 0.0),
        scroll
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&root.bottomAnchor(), -look::BOTTOM),
        hint.trailingAnchor()
            .constraintEqualToAnchor_constant(&root.trailingAnchor(), -glyphs),
        below_chips(
            hint.topAnchor().constraintEqualToAnchor(&root.topAnchor()),
            TEXT_INSET.height,
        ),
        hint.widthAnchor()
            .constraintLessThanOrEqualToAnchor_multiplier(&root.widthAnchor(), 0.6),
        placeholder
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&root.leadingAnchor(), glyphs),
        below_chips(
            placeholder.topAnchor().constraintEqualToAnchor(&root.topAnchor()),
            TEXT_INSET.height,
        ),
    ]);
}

pub(crate) fn text_of(field: &NSTextView) -> String {
    field.string().to_string()
}

/// Puts `text` into `field` as typing it would, with the insertion point after it.
pub(crate) fn set_text(field: &NSTextView, text: &str) {
    field.setString(&ns(text));
    field.setSelectedRange(NSRange::new(field.string().length(), 0));
    field.didChangeText();
}

/// The input field of a session view, its state and what the history suggests for its text.
///
/// The field is built once and kept, so it is reached without a borrow; the state is never borrowed across a call into
/// AppKit, which may call back into the view.
pub(crate) struct FieldPart {
    pub(crate) input: OnceCell<InputField>,
    pub(crate) state: RefCell<Field>,
    pub(crate) toggle: FieldToggle,
    /// What the history suggests for the field's text now.
    pub(crate) suggestion: RefCell<Option<String>>,
    /// The suggestion is the one line meant, from the history, the next command or the only candidate, so Tab takes
    /// it; one candidate of several is left to the menu.
    pub(crate) sure: Cell<bool>,
    /// An `update` waits for the main thread's next turn.
    pub(crate) queued: Cell<bool>,
    /// The branch last read for the shell's folder, and whether a read runs.
    pub(crate) branch: RefCell<Option<(PathBuf, Option<String>)>>,
    pub(crate) asking: Cell<bool>,
}

impl FieldPart {
    pub(crate) fn new(enabled: bool) -> FieldPart {
        FieldPart {
            input: OnceCell::new(),
            state: RefCell::new(Field::new(enabled)),
            toggle: FieldToggle::default(),
            suggestion: RefCell::new(None),
            sure: Cell::new(false),
            queued: Cell::new(false),
            branch: RefCell::new(None),
            asking: Cell::new(false),
        }
    }

    pub(crate) fn input(&self) -> Option<&InputField> {
        self.input.get()
    }

    /// Runs `f` with the field's state, which must not call into AppKit.
    pub(crate) fn with_state<R>(&self, f: impl FnOnce(&mut Field) -> R) -> R {
        f(&mut self.state.borrow_mut())
    }

    pub(crate) fn try_state<R>(&self, f: impl FnOnce(&Field) -> R) -> Option<R> {
        self.state.try_borrow().ok().map(|state| f(&state))
    }

    pub(crate) fn set_suggestion(&self, line: Option<String>, sure: bool) {
        *self.suggestion.borrow_mut() = line;
        self.sure.set(sure);
    }

    /// What the input field's switch shows for this session.
    pub(crate) fn look(&self) -> Look {
        self.toggle.shown().unwrap_or(Look::NoIntegration)
    }

    /// The shell's marks move the field's phase, which `update_soon` then shows: `mark` is `'A'`, `'B'` or `'C'`.
    pub(crate) fn phase(&self, mark: char) {
        self.with_state(|state| match mark {
            'A' => state.prompt(),
            'B' => state.input(),
            _ => state.command_started(),
        });
    }

    /// Whether the field shows now.
    pub(crate) fn shown(&self) -> bool {
        self.input().is_some_and(InputField::is_visible)
    }
}
