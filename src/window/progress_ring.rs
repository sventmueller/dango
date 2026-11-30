//! The ring a window tab shows where its status dot sits while the program of its terminal reports progress (Tapa's
//! F56): filled as far as the work is in the colour of how it goes, or AppKit's spinning indicator while the program
//! does not know how far it is.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSBezierPath, NSColor, NSControlSize, NSLineCapStyle, NSProgressIndicator,
    NSProgressIndicatorStyle, NSView,
};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect};

use crate::terminal::{Ring, Tone};
use crate::util::{constant, guarded, ns, pin_edges};
use ide_ui_common::ui_size;

/// The ring's side at the default interface size, a little larger than the status dot it stands in for.
const SIDE: f64 = 12.0;
/// The width of its line against its side.
const LINE: f64 = 0.18;

pub(crate) struct Ivars {
    pub(super) shown: Cell<Option<Ring>>,
    spinner: Retained<NSProgressIndicator>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `ProgressRing` does not implement Drop.
    /// A window tab's progress ring.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDETabProgressRing"]
    #[ivars = Ivars]
    pub(crate) struct ProgressRing;

    unsafe impl NSObjectProtocol for ProgressRing {}

    impl ProgressRing {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            guarded((), || self.draw());
        }
    }
);

impl ProgressRing {
    pub(crate) fn new(mtm: MainThreadMarker) -> Retained<ProgressRing> {
        let spinner = NSProgressIndicator::new(mtm);
        spinner.setStyle(NSProgressIndicatorStyle::Spinning);
        spinner.setControlSize(NSControlSize::Small);
        spinner.setIndeterminate(true);
        spinner.setDisplayedWhenStopped(false);
        spinner.setHidden(true);
        spinner.setAccessibilityElement(false);
        let this = Self::alloc(mtm).set_ivars(Ivars {
            shown: Cell::new(None),
            spinner: spinner.clone(),
        });
        // SAFETY: NSView's initializer, called once on the newly allocated object.
        let ring: Retained<Self> = unsafe { msg_send![super(this), init] };
        ring.addSubview(&spinner);
        pin_edges(&spinner, &ring);
        ring.setTranslatesAutoresizingMaskIntoConstraints(false);
        for side in [ring.widthAnchor(), ring.heightAnchor()] {
            let constraint = side.constraintEqualToConstant(ui_size::scaled(SIDE));
            ui_size::follow_length(&constraint, SIDE);
            constraint.setActive(true);
        }
        ring.setAccessibilityElement(true);
        ring.setAccessibilityRole(Some(constant!(objc2_app_kit::NSAccessibilityProgressIndicatorRole)));
        ring
    }

    pub(crate) fn show(&self, ring: Ring) {
        if self.ivars().shown.replace(Some(ring)) == Some(ring) {
            return;
        }
        let spinner = &self.ivars().spinner;
        let turning = ring.filled.is_none();
        spinner.setHidden(!turning);
        // SAFETY: A nil sender is what AppKit's own callers pass.
        unsafe {
            if turning {
                spinner.startAnimation(None);
            } else {
                spinner.stopAnimation(None);
            }
        }
        let words = ns(&ring.spoken());
        self.setAccessibilityLabel(Some(&words));
        self.setToolTip(Some(&words));
        self.setNeedsDisplay(true);
    }

    /// Shows nothing until the next ring, for a tab that no longer shows it.
    pub(crate) fn clear(&self) {
        self.ivars().shown.set(None);
        // SAFETY: A nil sender is what AppKit's own callers pass.
        unsafe { self.ivars().spinner.stopAnimation(None) };
    }

    fn draw(&self) {
        let Some(ring) = self.ivars().shown.get() else { return };
        let Some(filled) = ring.filled else { return };
        let Arc {
            center,
            radius,
            line,
            end,
        } = arc(self.bounds(), filled);
        let track = NSBezierPath::bezierPath();
        track.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(center, radius, 0.0, 360.0, false);
        track.setLineWidth(line);
        NSColor::tertiaryLabelColor().setStroke();
        track.stroke();
        let Some(end) = end else { return };
        let arc = NSBezierPath::bezierPath();
        arc.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(center, radius, START, end, true);
        arc.setLineWidth(line);
        arc.setLineCapStyle(NSLineCapStyle::Round);
        tone_color(ring.tone).setStroke();
        arc.stroke();
    }
}

/// Where the filled part of a ring begins, at the top.
const START: f64 = 90.0;

/// Where a ring lies, and the angle its filled part ends at, none while nothing is done.
#[derive(Debug, PartialEq)]
struct Arc {
    center: NSPoint,
    radius: f64,
    line: f64,
    end: Option<f64>,
}

/// The ring in `bounds` for `filled` of the work done.
fn arc(bounds: NSRect, filled: f64) -> Arc {
    let side = bounds.size.width.min(bounds.size.height);
    let line = side * LINE;
    Arc {
        center: NSPoint::new(
            bounds.origin.x + bounds.size.width / 2.0,
            bounds.origin.y + bounds.size.height / 2.0,
        ),
        radius: (side - line) / 2.0,
        line,
        // AppKit counts angles counterclockwise from the right; the work fills from the top clockwise.
        end: (filled > 0.0).then(|| START - 360.0 * filled.min(1.0)),
    }
}

/// The colour of work that goes as `tone` says.
pub(crate) fn tone_color(tone: Tone) -> Retained<NSColor> {
    match tone {
        Tone::Normal => NSColor::controlAccentColor(),
        Tone::Error => NSColor::systemRedColor(),
        Tone::Paused => NSColor::systemYellowColor(),
    }
}

#[cfg(test)]
mod tests {
    use objc2_foundation::NSSize;

    use super::*;

    #[test]
    fn the_ring_sits_in_the_middle_of_the_shorter_side_and_fills_clockwise_from_the_top() {
        let ring = arc(NSRect::new(NSPoint::new(2.0, 4.0), NSSize::new(20.0, 10.0)), 0.25);
        assert_eq!(ring.center, NSPoint::new(12.0, 9.0));
        assert!((ring.line - 1.8).abs() < 1e-9);
        assert!((ring.radius - 4.1).abs() < 1e-9);
        assert_eq!(ring.end, Some(0.0), "a quarter ends at the right");
        let square = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(12.0, 12.0));
        assert_eq!(arc(square, 0.0).end, None, "nothing done draws only the track");
        assert_eq!(arc(square, 3.0).end, Some(-270.0), "more than all fills the ring once");
    }

    #[test]
    fn each_tone_has_its_colour() {
        assert_eq!(tone_color(Tone::Normal), NSColor::controlAccentColor());
        assert_eq!(tone_color(Tone::Error), NSColor::systemRedColor());
        assert_eq!(tone_color(Tone::Paused), NSColor::systemYellowColor());
    }
}
