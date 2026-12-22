//! The view that draws the terminal's screen and takes the keyboard.

use std::cell::{Cell, OnceCell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSObjectProtocol, NSString};
use objc2_ui_kit::{
    NSStringDrawing, UIColor, UIFont, UIFontWeightBold, UIFontWeightRegular, UIKeyCommand, UIKeyInput,
    UIKeyModifierFlags, UIKeyboardAppearance, UIRectFill, UIResponder, UITextAutocapitalizationType,
    UITextAutocorrectionType, UITextInputTraits, UITextSmartDashesType, UITextSmartInsertDeleteType,
    UITextSmartQuotesType, UITextSpellCheckingType, UITraitEnvironment as _, UIUserInterfaceStyle, UIView,
    UIViewContentMode,
};

use super::keys::BarKey;
use super::screen::{Rgb, Run, Screen, dimmed, readable, rgb};
use crate::appearance::{guarded, ns};
use crate::view_kit::Text;

/// The least text size Apple allows on an iPhone; a screen wider than the view at this size scrolls sideways.
const LEAST: f64 = 11.0;
/// The largest text size taken from the settings, twice the usual one, beyond which too few columns remain.
const MOST: f64 = 24.0;

/// The text size the iPhone asks the terminal's width for, which follows the one in the settings.
fn own_points() -> f64 {
    // SAFETY: reading the size of a font UIKit just made.
    unsafe { Text::Caption.font().pointSize() }.clamp(LEAST, MOST)
}

/// What the user typed on a keyboard.
pub(super) enum Typed {
    Text(String),
    Delete,
    Key(BarKey),
}

/// The font a screen is drawn with, and the cell it makes.
struct Face {
    regular: Retained<UIFont>,
    bold: Retained<UIFont>,
    points: f64,
    cell: CGSize,
}

pub(super) struct Ivars {
    screen: RefCell<Screen>,
    face: RefCell<Option<Face>>,
    typed: OnceCell<Box<dyn Fn(Typed)>>,
    /// The first row in view where the screen is taller than the view.
    top: Cell<usize>,
    /// How far the view is scrolled sideways where the screen is wider than it.
    left: Cell<f64>,
    /// The user scrolled to `top`, so the cursor does not move it.
    held: Cell<bool>,
}

define_class!(
    // SAFETY: UIView has no subclassing requirements and `Canvas` does not implement Drop.
    #[unsafe(super(UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionCanvas"]
    #[ivars = Ivars]
    pub(super) struct Canvas;

    unsafe impl NSObjectProtocol for Canvas {}

    impl Canvas {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _rect: CGRect) {
            guarded((), || self.draw());
        }

        #[unsafe(method(canBecomeFirstResponder))]
        fn can_become_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method_id(accessibilityValue))]
        fn read_out(&self) -> Option<Retained<NSString>> {
            guarded(None, || Some(ns(&self.screen(Screen::text))))
        }

        #[unsafe(method_id(keyCommands))]
        fn key_commands(&self) -> Option<Retained<NSArray<UIKeyCommand>>> {
            guarded(None, || Some(self.commands()))
        }

        #[unsafe(method(pressedKey:))]
        fn pressed_key(&self, command: &UIKeyCommand) {
            guarded((), || {
                if let Some(typed) = command.input().and_then(|input| pressed(&input.to_string(), command)) {
                    self.tell(typed);
                }
            });
        }
    }

    unsafe impl UITextInputTraits for Canvas {
        #[unsafe(method(autocapitalizationType))]
        fn capitals(&self) -> UITextAutocapitalizationType {
            UITextAutocapitalizationType::None
        }

        #[unsafe(method(autocorrectionType))]
        fn corrections(&self) -> UITextAutocorrectionType {
            UITextAutocorrectionType::No
        }

        #[unsafe(method(spellCheckingType))]
        fn spelling(&self) -> UITextSpellCheckingType {
            UITextSpellCheckingType::No
        }

        #[unsafe(method(smartQuotesType))]
        fn quotes(&self) -> UITextSmartQuotesType {
            UITextSmartQuotesType::No
        }

        #[unsafe(method(smartDashesType))]
        fn dashes(&self) -> UITextSmartDashesType {
            UITextSmartDashesType::No
        }

        #[unsafe(method(smartInsertDeleteType))]
        fn blanks(&self) -> UITextSmartInsertDeleteType {
            UITextSmartInsertDeleteType::No
        }

        #[unsafe(method(keyboardAppearance))]
        fn keyboard_look(&self) -> UIKeyboardAppearance {
            UIKeyboardAppearance::Default
        }
    }

    unsafe impl UIKeyInput for Canvas {
        #[unsafe(method(hasText))]
        fn has_text(&self) -> bool {
            true
        }

        #[unsafe(method(insertText:))]
        fn insert_text(&self, text: &NSString) {
            guarded((), || self.tell(Typed::Text(text.to_string())));
        }

        #[unsafe(method(deleteBackward))]
        fn delete_backward(&self) {
            guarded((), || self.tell(Typed::Delete));
        }
    }
);

impl Canvas {
    pub(super) fn new(mtm: MainThreadMarker) -> Retained<Canvas> {
        let this = Canvas::alloc(mtm).set_ivars(Ivars {
            screen: RefCell::new(Screen::new(80, 24)),
            face: RefCell::new(None),
            typed: OnceCell::new(),
            top: Cell::new(0),
            left: Cell::new(0.0),
            held: Cell::new(false),
        });
        // SAFETY: `init` calls UIView's initializer and the ivars are set.
        let this: Retained<Canvas> = unsafe { msg_send![super(this), init] };
        this.setBackgroundColor(Some(&UIColor::systemBackgroundColor()));
        this.setContentMode(UIViewContentMode::Redraw);
        this.setClipsToBounds(true);
        this
    }

    /// Hands what the keyboard types to `typed`.
    pub(super) fn on_typed(&self, typed: impl Fn(Typed) + 'static) {
        let _ = self.ivars().typed.set(Box::new(typed));
    }

    fn tell(&self, typed: Typed) {
        if let Some(tell) = self.ivars().typed.get() {
            tell(typed);
        }
    }

    pub(super) fn screen<T>(&self, read: impl FnOnce(&Screen) -> T) -> T {
        read(&self.ivars().screen.borrow())
    }

    /// Changes the screen and draws it anew.
    pub(super) fn change<T>(&self, change: impl FnOnce(&mut Screen) -> T) -> T {
        let changed = change(&mut self.ivars().screen.borrow_mut());
        self.fit();
        self.setNeedsDisplay();
        changed
    }

    /// The columns and rows this view has room for at its own text size.
    pub(super) fn room(&self) -> Option<(u16, u16)> {
        let size = self.bounds().size;
        let cell = Face::new(own_points()).cell;
        if size.width < cell.width * 2.0 || size.height < cell.height {
            return None;
        }
        Some((whole(size.width / cell.width), whole(size.height / cell.height)))
    }

    /// The size of a cell as drawn now.
    pub(super) fn cell(&self) -> CGSize {
        self.ivars()
            .face
            .borrow()
            .as_ref()
            .map_or(CGSize::new(1.0, 1.0), |face| face.cell)
    }

    /// The line and column under `point`.
    pub(super) fn at(&self, point: CGPoint) -> (usize, usize) {
        let cell = self.cell();
        let line = usize::from(whole(point.y / cell.height)) + self.ivars().top.get();
        self.screen(|screen| {
            (
                line.min(screen.rows() - 1),
                usize::from(whole((point.x + self.ivars().left.get()) / cell.width)).min(screen.columns() - 1),
            )
        })
    }

    /// Picks the text size at which the terminal's columns fit, and the rows in view so that the cursor's is.
    pub(super) fn fit(&self) {
        let ivars = self.ivars();
        let size = self.bounds().size;
        let screen = ivars.screen.borrow();
        let own = own_points();
        let full = Face::new(own).cell.width * screen.columns() as f64;
        let points = if full > size.width && size.width > 0.0 {
            // Tenths keep the font from being made anew for every point a rotation moves the edge.
            ((own * size.width / full * 10.0).floor() / 10.0).max(LEAST)
        } else {
            own
        };
        let known = ivars.face.borrow().as_ref().is_some_and(|face| face.points == points);
        if !known {
            ivars.face.replace(Some(Face::new(points)));
        }
        let beyond = (self.cell().width * screen.columns() as f64 - size.width).max(0.0);
        ivars.left.set(ivars.left.get().min(beyond));
        let shown = self.shown();
        let below = screen.rows().saturating_sub(shown);
        let top = match screen.cursor() {
            _ if ivars.held.get() => ivars.top.get().min(below),
            Some((line, _)) => below.min((line + 3).saturating_sub(shown).max(ivars.top.get().min(line))),
            None => below,
        };
        ivars.top.set(top);
    }

    /// The width of the whole screen as drawn now.
    pub(super) fn width(&self) -> f64 {
        self.cell().width * self.screen(Screen::columns) as f64
    }

    /// How far the view is scrolled sideways.
    pub(super) fn left(&self) -> f64 {
        self.ivars().left.get()
    }

    /// Scrolls sideways to `left`.
    pub(super) fn slide(&self, left: f64) {
        let left = left.clamp(0.0, (self.width() - self.bounds().size.width).max(0.0));
        if self.ivars().left.replace(left) != left {
            self.setNeedsDisplay();
        }
    }

    /// The first row in view, counted from the oldest of the history.
    pub(super) fn first(&self) -> usize {
        self.screen(|screen| screen.history() - screen.offset()) + self.ivars().top.get()
    }

    /// Shows the rows from `first` on, counted as [`Canvas::first`] does, or follows the end.
    pub(super) fn look(&self, first: Option<usize>) {
        self.ivars().held.set(first.is_some());
        self.change(|screen| {
            let history = screen.history();
            let first = first.unwrap_or(history);
            screen.scroll_to(history.saturating_sub(first));
            if self.ivars().held.get() {
                self.ivars().top.set(first.saturating_sub(history));
            }
        });
    }

    /// How many rows the view has room for as drawn now.
    pub(super) fn shown(&self) -> usize {
        usize::from(whole(self.bounds().size.height / self.cell().height)).max(1)
    }

    fn draw(&self) {
        let ivars = self.ivars();
        let face = ivars.face.borrow();
        let Some(face) = face.as_ref() else { return };
        let screen = ivars.screen.borrow();
        // SAFETY: reading a property of the view's traits on the main thread.
        let dark = unsafe { self.traitCollection().userInterfaceStyle() } == UIUserInterfaceStyle::Dark;
        let height = self.bounds().size.height;
        let top = ivars.top.get();
        for line in top..screen.rows() {
            let y = (line - top) as f64 * face.cell.height;
            if y > height {
                break;
            }
            for run in screen.runs(line) {
                draw_run(&run, CGPoint::new(-ivars.left.get(), y), face, dark);
            }
        }
        if let Some((line, column)) = screen.cursor().filter(|(line, _)| *line >= top) {
            let rect = CGRect::new(
                CGPoint::new(
                    column as f64 * face.cell.width - ivars.left.get(),
                    (line - top) as f64 * face.cell.height,
                ),
                face.cell,
            );
            let colour = if self.isFirstResponder() {
                UIColor::tintColor()
            } else {
                UIColor::secondaryLabelColor()
            };
            colour.colorWithAlphaComponent(0.45).setFill();
            UIRectFill(rect);
        }
    }

    /// The keys of a keyboard connected to the iPhone that type no text.
    fn commands(&self) -> Retained<NSArray<UIKeyCommand>> {
        let mtm = self.mtm();
        let none = UIKeyModifierFlags::empty();
        // SAFETY: the inputs are immutable strings UIKit exports.
        let named = unsafe {
            [
                objc2_ui_kit::UIKeyInputUpArrow,
                objc2_ui_kit::UIKeyInputDownArrow,
                objc2_ui_kit::UIKeyInputLeftArrow,
                objc2_ui_kit::UIKeyInputRightArrow,
                objc2_ui_kit::UIKeyInputEscape,
                objc2_ui_kit::UIKeyInputPageUp,
                objc2_ui_kit::UIKeyInputPageDown,
            ]
        };
        let mut keys: Vec<(Retained<NSString>, UIKeyModifierFlags)> =
            named.into_iter().map(|input| (input.retain_owned(), none)).collect();
        keys.push((ns("\t"), none));
        keys.push((ns("\t"), UIKeyModifierFlags::Shift));
        keys.push((ns("\r"), UIKeyModifierFlags::Shift));
        keys.extend(('a'..='z').map(|letter| (ns(&letter.to_string()), UIKeyModifierFlags::Control)));
        let commands: Vec<Retained<UIKeyCommand>> = (keys.into_iter())
            .map(|(input, held)| {
                // SAFETY: this view answers `pressedKey:` with the command as its argument.
                let command = unsafe {
                    UIKeyCommand::keyCommandWithInput_modifierFlags_action(&input, held, sel!(pressedKey:), mtm)
                };
                command.setWantsPriorityOverSystemBehavior(true);
                command
            })
            .collect();
        NSArray::from_retained_slice(&commands)
    }
}

/// An owned copy of one of UIKit's string constants.
trait Owned {
    fn retain_owned(&self) -> Retained<NSString>;
}

impl Owned for &'static NSString {
    fn retain_owned(&self) -> Retained<NSString> {
        objc2::Message::retain(*self)
    }
}

/// What the key `input` of a connected keyboard types with the modifiers of `command`.
fn pressed(input: &str, command: &UIKeyCommand) -> Option<Typed> {
    let held = command.modifierFlags();
    if held.contains(UIKeyModifierFlags::Control) {
        return input
            .chars()
            .next()
            .map(|letter| Typed::Key(BarKey::Controlled(letter)));
    }
    let shift = held.contains(UIKeyModifierFlags::Shift);
    // SAFETY: the inputs are immutable strings UIKit exports.
    let named = unsafe {
        [
            (objc2_ui_kit::UIKeyInputUpArrow, BarKey::Up),
            (objc2_ui_kit::UIKeyInputDownArrow, BarKey::Down),
            (objc2_ui_kit::UIKeyInputLeftArrow, BarKey::Left),
            (objc2_ui_kit::UIKeyInputRightArrow, BarKey::Right),
            (objc2_ui_kit::UIKeyInputEscape, BarKey::Escape),
            (objc2_ui_kit::UIKeyInputPageUp, BarKey::PageUp),
            (objc2_ui_kit::UIKeyInputPageDown, BarKey::PageDown),
        ]
    };
    let key = match input {
        "\t" if shift => BarKey::BackTab,
        "\t" => BarKey::Tab,
        "\r" => BarKey::NewLine,
        _ => (named.into_iter()).find_map(|(name, key)| (name.to_string() == input).then_some(key))?,
    };
    Some(Typed::Key(key))
}

impl Face {
    fn new(points: f64) -> Face {
        // SAFETY: the weights are immutable numbers UIKit exports.
        let (regular, bold) = unsafe {
            (
                UIFont::monospacedSystemFontOfSize_weight(points, UIFontWeightRegular),
                UIFont::monospacedSystemFontOfSize_weight(points, UIFontWeightBold),
            )
        };
        let attributes = attributes(&regular, &UIColor::labelColor(), 0);
        // SAFETY: the dictionary holds a font, a colour and numbers under the keys that take them.
        let ten = unsafe { ns("MMMMMMMMMM").sizeWithAttributes(Some(&attributes)) };
        // SAFETY: reading the line height of a font UIKit just made.
        let line = unsafe { regular.lineHeight() }.ceil();
        Face {
            regular,
            bold,
            points,
            cell: CGSize::new(ten.width / 10.0, line),
        }
    }
}

fn attributes(font: &UIFont, colour: &UIColor, marks: u16) -> Retained<NSDictionary<NSString, AnyObject>> {
    use ide_vt::style::Attrs;
    let one = NSNumber::new_isize(1);
    // SAFETY: the attribute names are immutable strings UIKit exports.
    let (font_key, colour_key, under_key, strike_key) = unsafe {
        (
            objc2_ui_kit::NSFontAttributeName,
            objc2_ui_kit::NSForegroundColorAttributeName,
            objc2_ui_kit::NSUnderlineStyleAttributeName,
            objc2_ui_kit::NSStrikethroughStyleAttributeName,
        )
    };
    let mut keys: Vec<&NSString> = vec![font_key, colour_key];
    let mut values: Vec<&AnyObject> = vec![font, colour];
    if marks & Attrs::UNDERLINES.0 != 0 {
        keys.push(under_key);
        values.push(&one);
    }
    if marks & Attrs::STRIKE.0 != 0 {
        keys.push(strike_key);
        values.push(&one);
    }
    NSDictionary::from_slices(&keys, &values)
}

fn draw_run(run: &Run, origin: CGPoint, face: &Face, dark: bool) {
    use ide_vt::style::Attrs;
    let attrs = run.style.attrs;
    let ground = if dark { (0, 0, 0) } else { (255, 255, 255) };
    let (mut fore, mut back) = (rgb(run.style.fg, dark), rgb(run.style.bg, dark));
    if attrs.contains(Attrs::INVERSE) {
        let plain = if dark { (255, 255, 255) } else { (0, 0, 0) };
        (fore, back) = (Some(back.unwrap_or(ground)), Some(fore.unwrap_or(plain)));
    }
    let below = back.unwrap_or(ground);
    let text = match fore {
        _ if attrs.contains(Attrs::DIM) => {
            let plain = if dark { (255, 255, 255) } else { (0, 0, 0) };
            uicolor(readable(dimmed(fore.unwrap_or(plain), below), below))
        }
        Some(fore) => uicolor(readable(fore, below)),
        None => UIColor::labelColor(),
    };
    let back = back.map(uicolor);
    let (x, y) = (origin.x + run.column as f64 * face.cell.width, origin.y);
    if let Some(back) = back {
        back.setFill();
        UIRectFill(CGRect::new(
            CGPoint::new(x, y),
            CGSize::new(run.width as f64 * face.cell.width, face.cell.height),
        ));
    }
    if attrs.contains(Attrs::HIDDEN) {
        return;
    }
    let font = if attrs.contains(Attrs::BOLD) {
        &face.bold
    } else {
        &face.regular
    };
    let attributes = attributes(font, &text, attrs.0);
    // SAFETY: the dictionary holds a font, a colour and numbers under the keys that take them.
    unsafe { ns(&run.glyphs()).drawAtPoint_withAttributes(CGPoint::new(x, y), Some(&attributes)) };
}

fn uicolor((r, g, b): Rgb) -> Retained<UIColor> {
    UIColor::colorWithRed_green_blue_alpha(f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0, 1.0)
}

/// `number` without its fraction, within what a terminal's size can be.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to the type's range"
)]
pub(super) fn whole(number: f64) -> u16 {
    number.clamp(0.0, f64::from(u16::MAX)) as u16
}

/// Keeps the protocol conformance the keyboard asks for checked at compile time.
const _: fn(&Canvas) -> &ProtocolObject<dyn UIKeyInput> = |canvas| ProtocolObject::from_ref(canvas);
