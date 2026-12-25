//! A small window in the colours of a theme: a file list, code and a terminal.

use std::cell::RefCell;

use ide_theme::{Code, Role};
use ide_ui_common::theme::Look;
use ide_ui_common::util::{guarded, ns};
use ide_ui_common::{constant, paint, ui_size};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::NSAffineTransformNSAppKitAdditions;
use objc2_app_kit::{
    NSBezierPath, NSColor, NSFont, NSFontAttributeName, NSFontWeightRegular, NSForegroundColorAttributeName,
    NSStringDrawing, NSView,
};
use objc2_foundation::{NSAffineTransform, NSDictionary, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

const SIDEBAR: f64 = 0.27;
const TERMINAL: f64 = 44.0;
const TEXT: f64 = 11.0;
const LINE: f64 = 17.0;
const PADDING: f64 = 10.0;

type Piece = (&'static str, Option<Code>);

const CODE: [&[Piece]; 4] = [
    &[("// Greets whoever asks", Some(Code::Comment))],
    &[
        ("fn ", Some(Code::Keyword)),
        ("greet", Some(Code::Function)),
        ("(name: &", None),
        ("str", Some(Code::Type)),
        (") {", None),
    ],
    &[
        ("    print(", None),
        ("\"Hello, \"", Some(Code::String)),
        (", name, ", None),
        ("42", Some(Code::Number)),
        (");", None),
    ],
    &[("}", None)],
];

define_class!(
    // SAFETY: NSView has no subclassing requirements and `Preview` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEThemePreview"]
    #[ivars = RefCell<Option<Look>>]
    pub(crate) struct Preview;

    unsafe impl NSObjectProtocol for Preview {}

    impl Preview {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _rect: NSRect) {
            guarded((), || self.draw());
        }
    }
);

impl Preview {
    pub(crate) fn new(mtm: MainThreadMarker) -> Retained<Preview> {
        let this = Preview::alloc(mtm).set_ivars(RefCell::new(None));
        // SAFETY: NSView's initializer, called once on the newly allocated object.
        let this: Retained<Preview> = unsafe { msg_send![super(this), init] };
        this
    }

    /// Shows `look`, or the colours the app has now.
    pub(crate) fn show(&self, look: Option<Look>) {
        *self.ivars().borrow_mut() = look;
        self.setNeedsDisplay(true);
    }

    fn colour(&self, role: Role) -> Retained<NSColor> {
        match &*self.ivars().borrow() {
            Some(look) => paint::ns_color(look.color(role, false)),
            None => paint::color(role),
        }
    }

    fn code(&self, kind: Option<Code>) -> Retained<NSColor> {
        let own = kind.and_then(|kind| match &*self.ivars().borrow() {
            Some(look) => look
                .code(kind.name(), false)
                .and_then(|style| style.color)
                .map(paint::ns_color),
            None => paint::code(kind),
        });
        own.unwrap_or_else(|| self.colour(Role::EditorText))
    }

    fn draw(&self) {
        let factor = ui_size::scaled(1.0);
        let grown = NSAffineTransform::transform();
        grown.scaleBy(factor);
        grown.concat();
        let shown = self.bounds().size;
        let size = NSSize::new(shown.width / factor, shown.height / factor);
        let whole = NSRect::new(NSPoint::new(0.0, 0.0), size);
        let clip = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(whole, 8.0, 8.0);
        clip.addClip();
        let sidebar = (size.width * SIDEBAR).round();
        let part =
            |x: f64, y: f64, width: f64, height: f64| NSRect::new(NSPoint::new(x, y), NSSize::new(width, height));
        let fill = |role: Role, rect: NSRect| {
            self.colour(role).setFill();
            NSBezierPath::fillRect(rect);
        };
        fill(Role::Window, whole);
        fill(Role::Sidebar, part(0.0, 0.0, sidebar, size.height));
        fill(Role::Editor, part(sidebar, 0.0, size.width - sidebar, size.height));
        let terminal = size.height - TERMINAL;
        fill(
            Role::TerminalGround,
            part(sidebar, terminal, size.width - sidebar, TERMINAL),
        );
        fill(Role::Border, part(sidebar, 0.0, 1.0, size.height));
        fill(Role::Border, part(sidebar, terminal, size.width - sidebar, 1.0));
        fill(Role::SelectedInactive, part(0.0, PADDING + LINE - 2.0, sidebar, LINE));
        let names = [
            ("src", Role::Text),
            ("main.rs", Role::Text),
            ("notes.md", Role::Modified),
            ("target", Role::Ignored),
        ];
        let mut y = PADDING;
        for (name, role) in names {
            text(
                name,
                NSPoint::new(PADDING, y),
                &self.colour(role),
                &NSFont::systemFontOfSize(TEXT),
            );
            y += LINE;
        }
        // SAFETY: AppKit sets its exported font weights when it loads and never changes them.
        let mono = NSFont::monospacedSystemFontOfSize_weight(TEXT, unsafe { NSFontWeightRegular });
        fill(
            Role::ActiveLine,
            part(sidebar + 1.0, PADDING + LINE - 2.0, size.width - sidebar - 1.0, LINE),
        );
        let mut y = PADDING;
        for (number, line) in (1..).zip(CODE) {
            let left = sidebar + PADDING;
            text(
                &format!("{number}"),
                NSPoint::new(left, y),
                &self.colour(Role::LineNumber),
                &mono,
            );
            let mut x = left + 22.0;
            for (piece, kind) in line {
                x += text(piece, NSPoint::new(x, y), &self.code(*kind), &mono);
            }
            y += LINE;
        }
        let at = NSPoint::new(sidebar + PADDING, terminal + PADDING);
        let width = text("$ ", at, &self.colour(Role::Green), &mono);
        text(
            "cargo run",
            NSPoint::new(at.x + width, at.y),
            &self.colour(Role::TerminalText),
            &mono,
        );
    }
}

/// Draws `words` at `at` and gives their width.
fn text(words: &str, at: NSPoint, colour: &NSColor, font: &NSFont) -> f64 {
    let attributes = NSDictionary::<NSString, AnyObject>::from_slices(
        &[
            constant!(NSFontAttributeName),
            constant!(NSForegroundColorAttributeName),
        ],
        &[font.as_ref(), colour.as_ref()],
    );
    let words = ns(words);
    // SAFETY: The attributes hold a font and a colour under AppKit's own keys.
    unsafe {
        words.drawAtPoint_withAttributes(at, Some(&attributes));
        words.sizeWithAttributes(Some(&attributes)).width
    }
}
