//! What the block overlay paints (F82, F87): the gutter column with a bar for each command and the bookmarks, drawn
//! into a backing store only as wide as the column and only where a mark changed, and the tints of failed blocks and
//! the rule under the header as plain rectangles that Core Animation fills, without a backing store.

use std::cell::RefCell;

use ide_terminal::session::BlocksView;
use ide_ui_terminal_render::render::{INSET_X, INSET_Y};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSBezierPath, NSColor, NSView};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};

use super::model::{self, Gutter};
use ide_ui_common::util::guarded;

/// The width of the bar in the gutter.
const BAR: f64 = 3.0;

/// Something the gutter shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Mark {
    /// The bar beside a command's lines, wider for the current block or the one under the pointer.
    Bar {
        rect: NSRect,
        gutter: Gutter,
        current: bool,
    },
    /// A bookmark, a triangle pointing at its line.
    Bookmark { middle: f64 },
}

impl Mark {
    /// The rectangle it paints in, in the overlay's points.
    pub(super) fn rect(&self) -> NSRect {
        match *self {
            Mark::Bar { rect, .. } => rect,
            Mark::Bookmark { middle } => NSRect::new(NSPoint::new(0.0, middle - 4.0), NSSize::new(INSET_X, 8.0)),
        }
    }

    fn draw(&self) {
        match *self {
            Mark::Bar { rect, gutter, current } => {
                let colour = match gutter {
                    Gutter::Failed => NSColor::systemRedColor(),
                    Gutter::Running => NSColor::controlAccentColor(),
                    Gutter::Done if current => NSColor::secondaryLabelColor(),
                    Gutter::Done => NSColor::tertiaryLabelColor(),
                };
                colour.setFill();
                NSBezierPath::fillRect(rect);
            }
            Mark::Bookmark { middle } => {
                NSColor::systemOrangeColor().setFill();
                let path = NSBezierPath::bezierPath();
                path.moveToPoint(NSPoint::new(0.0, middle - 4.0));
                path.lineToPoint(NSPoint::new(INSET_X - 1.0, middle));
                path.lineToPoint(NSPoint::new(0.0, middle + 4.0));
                path.closePath();
                path.fill();
            }
        }
    }
}

/// The top of view line `line` with lines `cell_height` high.
pub(super) fn line_top(line: usize, cell_height: f64) -> f64 {
    INSET_Y + line as f64 * cell_height
}

/// The marks of `shown`, with the block under the pointer `hover`.
pub(super) fn marks(shown: &BlocksView, cell_height: f64, hover: Option<u64>) -> Vec<Mark> {
    let mut marks = Vec::new();
    for block in &shown.blocks {
        let Some(gutter) = model::gutter(&block.block) else {
            continue;
        };
        let top = line_top(block.lines.0, cell_height);
        let bottom = line_top(block.lines.1, cell_height) + cell_height;
        let current = shown.current == Some(block.block.id) || hover == Some(block.block.id);
        let bar = if current { BAR + 1.0 } else { BAR };
        marks.push(Mark::Bar {
            rect: NSRect::new(
                NSPoint::new((INSET_X - bar) / 2.0, top + 1.0),
                NSSize::new(bar, (bottom - top - 2.0).max(1.0)),
            ),
            gutter,
            current,
        });
    }
    for &line in &shown.bookmarks {
        marks.push(Mark::Bookmark {
            middle: line_top(line, cell_height) + cell_height / 2.0,
        });
    }
    marks
}

/// The tints of the failed blocks of `shown`, across `width`.
pub(super) fn tints(shown: &BlocksView, cell_height: f64, width: f64) -> Vec<NSRect> {
    shown
        .blocks
        .iter()
        .filter(|block| model::gutter(&block.block) == Some(Gutter::Failed))
        .map(|block| {
            let top = line_top(block.lines.0, cell_height);
            let bottom = line_top(block.lines.1, cell_height) + cell_height;
            NSRect::new(NSPoint::new(0.0, top), NSSize::new(width, bottom - top))
        })
        .collect()
}

/// The rectangles to paint again for `now` in place of `before`: those of the marks that went or came.
pub(super) fn changed(before: &[Mark], now: &[Mark]) -> Vec<NSRect> {
    let gone = before.iter().filter(|mark| !now.contains(mark));
    let came = now.iter().filter(|mark| !before.contains(mark));
    gone.chain(came).map(Mark::rect).collect()
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `GutterView` does not implement Drop.
    /// The gutter column of the block overlay.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TermBlockGutter"]
    #[ivars = RefCell<Vec<Mark>>]
    pub(super) struct GutterView;

    unsafe impl NSObjectProtocol for GutterView {}

    impl GutterView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            guarded((), || {
                for mark in self.ivars().borrow().iter() {
                    mark.draw();
                }
            });
        }
    }
);

impl GutterView {
    /// A gutter as high as `height`, following its overlay's height.
    pub(super) fn new(mtm: MainThreadMarker, height: f64) -> Retained<GutterView> {
        let this = Self::alloc(mtm).set_ivars(RefCell::new(Vec::new()));
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(INSET_X, height));
        // SAFETY: NSView's designated initializer, called once on the newly allocated object.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        this.setAutoresizingMask(NSAutoresizingMaskOptions::ViewHeightSizable);
        this
    }

    /// Shows `marks`, painting again only where they differ from those shown.
    pub(super) fn show(&self, marks: Vec<Mark>) {
        let before = self.ivars().replace(marks);
        for rect in changed(&before, &self.ivars().borrow()) {
            self.setNeedsDisplayInRect(rect);
        }
    }
}

/// The colour of a plain rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fill {
    /// Behind a failed block.
    Failed,
    /// Under the header.
    Rule,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `FillView` does not implement Drop.
    /// A rectangle in a system colour that its layer fills, so it has no backing store.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TermBlockFill"]
    #[ivars = Fill]
    pub(super) struct FillView;

    unsafe impl NSObjectProtocol for FillView {}

    impl FillView {
        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool {
            true
        }

        // AppKit calls this with the view's appearance current, so the system colour resolves for it.
        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            guarded((), || {
                let colour = match self.ivars() {
                    Fill::Failed => NSColor::systemRedColor().colorWithAlphaComponent(0.07),
                    Fill::Rule => NSColor::separatorColor(),
                };
                if let Some(layer) = self.layer() {
                    layer.setBackgroundColor(Some(&colour.CGColor()));
                }
            });
        }
    }
);

impl FillView {
    /// A hidden rectangle filled with `fill`.
    pub(super) fn new(mtm: MainThreadMarker, fill: Fill) -> Retained<FillView> {
        let this = Self::alloc(mtm).set_ivars(fill);
        // SAFETY: NSView's designated initializer, called once on the newly allocated object.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        this.setWantsLayer(true);
        this.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        this.setHidden(true);
        this
    }

    /// Shows the rectangle at `frame`, or hides it.
    pub(super) fn place(&self, frame: Option<NSRect>) {
        match frame {
            Some(frame) => {
                if self.frame() != frame {
                    self.setFrame(frame);
                }
                if self.isHidden() {
                    self.setHidden(false);
                }
            }
            None if !self.isHidden() => self.setHidden(true),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use ide_terminal::session::{Block, BlockState, ShownBlock};

    use super::*;

    fn shown(id: u64, lines: (usize, usize), exit_code: i32) -> ShownBlock {
        ShownBlock {
            block: Block {
                id,
                prompt: 0,
                input: None,
                output: Some(1),
                finish: None,
                end: None,
                command: Some("make".into()),
                exit_code: Some(exit_code),
                state: BlockState::Finished,
                started: None,
                finished: None,
                directory: None,
            },
            lines,
            prompt_line: Some(lines.0),
            folded: false,
            output_lines: 1,
            heading: String::new(),
        }
    }

    #[test]
    fn a_failed_block_gets_a_tint_and_a_bar_and_a_bookmark_a_mark_of_its_own() {
        let view = BlocksView {
            blocks: vec![shown(1, (0, 1), 0), shown(2, (2, 4), 1)],
            sticky: None,
            bookmarks: vec![3],
            current: None,
        };
        let marks = marks(&view, 10.0, None);
        assert_eq!(marks.len(), 3);
        assert!(matches!(
            marks[1],
            Mark::Bar {
                gutter: Gutter::Failed,
                ..
            }
        ));
        assert_eq!(marks[2], Mark::Bookmark { middle: INSET_Y + 35.0 });
        let tints = tints(&view, 10.0, 300.0);
        assert_eq!(
            tints,
            [NSRect::new(NSPoint::new(0.0, INSET_Y + 20.0), NSSize::new(300.0, 30.0))]
        );
        for mark in &marks {
            assert!(mark.rect().size.width <= INSET_X, "inside the gutter: {mark:?}");
        }
    }

    #[test]
    fn only_the_marks_that_changed_are_painted_again() {
        let view = BlocksView {
            blocks: vec![shown(1, (0, 1), 0), shown(2, (2, 4), 0)],
            ..BlocksView::default()
        };
        let before = marks(&view, 10.0, None);
        assert!(
            changed(&before, &marks(&view, 10.0, None)).is_empty(),
            "nothing changed"
        );
        let hovered = marks(&view, 10.0, Some(2));
        let again = changed(&before, &hovered);
        assert_eq!(again.len(), 2, "the second bar as it was and as it is: {again:?}");
        assert!(again.iter().all(|rect| rect.origin.y > INSET_Y + 20.0));
    }
}
