//! What the server says about the symbol under the resting mouse, or at the cursor on request, in a popover; the
//! same popover shows a diagnostic's message when the cursor jumps to it.

use std::collections::VecDeque;
use std::ops::Range;

use ide_lsp::lsp_types::{Position, Uri};
use ide_lsp::{Hover, Server, offsets as text};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSEvent, NSLineBreakMode, NSPopover, NSPopoverBehavior, NSScrollView, NSTextField, NSTextInputClient, NSView,
    NSViewController,
};
use objc2_foundation::{NSPoint, NSRect, NSRectEdge, NSSize};

use crate::editor::{Editor, state_of};
use crate::host as editor;
use crate::servers::{server_of, servers_in_turn};
use ide_ui_common::ui_size::scaled;
use ide_ui_common::util::main_soon;

/// How long the mouse rests before the server is asked.
const REST: f64 = 0.6;
/// The widest and tallest a popover grows before its text scrolls.
const MAX_WIDTH: f64 = 520.0;
const MAX_HEIGHT: f64 = 340.0;
const PADDING: f64 = 10.0;

/// The rectangle of `range`'s first line in `view`'s coordinates.
pub fn rect_of(view: &dyn Editor, range: Range<usize>) -> Option<NSRect> {
    ide_ui_common::text_view::rect_of(view, range)
}

/// The character under `point` of the view, if the point is on one.
fn character_at(view: &dyn Editor, point: NSPoint) -> Option<usize> {
    let length = view.document().text().len_utf16();
    let index = view.characterIndexForInsertionAtPoint(point);
    [index, index.wrapping_sub(1)].into_iter().find(|&candidate| {
        candidate < length
            && rect_of(view, candidate..candidate + 1).is_some_and(|r| {
                point.x >= r.origin.x - 1.0
                    && point.x <= r.origin.x + r.size.width + 1.0
                    && point.y >= r.origin.y
                    && point.y <= r.origin.y + r.size.height
            })
    })
}

/// The mouse moved over `view`: a popover it left closes, and a pause will ask the server.
pub fn mouse_moved(view: &dyn Editor, event: &NSEvent) {
    let point = view.convertPoint_fromView(event.locationInWindow(), None);
    let leave = {
        let mut state = view.lsp().borrow_mut();
        let moved = state
            .hover
            .rest
            .is_none_or(|rest| (rest.x - point.x).abs() > 2.0 || (rest.y - point.y).abs() > 2.0);
        if moved {
            state.hover.asked += 1;
            state.hover.rest = Some(point);
        }
        state.hover.about.is_some_and(|about| {
            let near = NSRect::new(
                NSPoint::new(about.origin.x - 6.0, about.origin.y - 6.0),
                NSSize::new(about.size.width + 12.0, about.size.height + 12.0),
            );
            !(point.x >= near.origin.x
                && point.x <= near.origin.x + near.size.width
                && point.y >= near.origin.y
                && point.y <= near.origin.y + near.size.height)
        })
    };
    if leave {
        dismiss(view);
    }
    if server_of(&state_of(view), view).is_some() || view.debugger().is_paused() {
        view.later(sel!(ideHoverRest), REST);
    }
}

/// The mouse rested: asks about the character under it.
pub fn hover_rest(view: &dyn Editor) {
    let Some(point) = view.lsp().borrow().hover.rest else {
        return;
    };
    let shown = view.lsp().borrow().hover.popover.as_ref().is_some_and(|p| p.isShown());
    if shown {
        return;
    }
    if let Some(index) = character_at(view, point)
        && !view.debugger().hover(index)
    {
        ask(view, index);
    }
}

/// Asks about the symbol at the cursor, as the menu command does.
pub fn hover_at_cursor(view: &dyn Editor) {
    let index = view.selectedRange().location;
    view.lsp().borrow_mut().hover.rest = None;
    ask(view, index);
}

/// Asks the server of `view` about the symbol at UTF-16 offset `index`; its answer shows in a popover.
fn ask(view: &dyn Editor, index: usize) {
    let servers = servers_in_turn(&state_of(view), view, "hoverProvider", "textDocument/hover");
    if servers.is_empty() {
        return;
    }
    let Some(position) = text::position(view.document().text(), index) else {
        return;
    };
    let (serial, asked) = {
        let mut state = view.lsp().borrow_mut();
        state.hover.asked += 1;
        (state.serial, state.hover.asked)
    };
    let problems: Vec<String> = view
        .lsp()
        .borrow()
        .marks
        .iter()
        .filter(|m| m.range().contains(&index) || m.range().start == index)
        .map(|m| m.item.message.clone())
        .collect();
    ask_in_turn(servers, position, move |hover| {
        main_soon(move || {
            let Some(view) = editor::find_editor(serial) else {
                return;
            };
            let said = hover.as_ref().map_or("", |h| h.markdown.as_str());
            let Some(markdown) = joined(&problems, said) else {
                return;
            };
            if view.lsp().borrow().hover.asked != asked {
                return;
            }
            let range = hover
                .and_then(|h| h.range)
                .map_or(index..index + 1, |r| text::range(view.document().text(), r));
            show(&*view, range, &markdown);
        });
    });
}

/// Asks `servers` one after the other what is at `position` until one says something; `then` hears it.
fn ask_in_turn(
    mut servers: VecDeque<(Server, Uri)>,
    position: Position,
    then: impl FnOnce(Option<Hover>) + Send + 'static,
) {
    let Some((server, uri)) = servers.pop_front() else {
        return then(None);
    };
    let _ = server.hover(&uri, position, move |answer| {
        let hover = answer.ok().flatten();
        let is_silent = hover.as_ref().is_none_or(|hover| hover.markdown.trim().is_empty());
        if is_silent && !servers.is_empty() {
            ask_in_turn(servers, position, then);
        } else {
            then(hover);
        }
    });
}

/// The messages of the problems at a place above what the server says about it; `None` when both are empty.
fn joined(problems: &[String], said: &str) -> Option<String> {
    let said = said.trim();
    let mut parts: Vec<&str> = problems.iter().map(String::as_str).collect();
    if !said.is_empty() {
        parts.push(said);
    }
    (!parts.is_empty()).then(|| parts.join("\n\n---\n\n"))
}

pub fn show(view: &dyn Editor, range: Range<usize>, markdown: &str) {
    dismiss(view);
    let Some(rect) = rect_of(view, range.start..range.end.max(range.start + 1)) else {
        return;
    };
    let mtm = view.mtm();
    let content = content(mtm, markdown);
    let controller = NSViewController::new(mtm);
    let size = content.frame().size;
    controller.setView(&content);
    let popover = NSPopover::new(mtm);
    popover.setBehavior(NSPopoverBehavior::Transient);
    popover.setAnimates(false);
    popover.setContentViewController(Some(&controller));
    popover.setContentSize(size);
    // A transient popover swallows a click inside the rectangle it is shown for, so it hangs from the text's lower
    // edge only and a click on the text still moves the cursor there.
    let edge = NSRect::new(
        NSPoint::new(rect.origin.x, rect.origin.y + rect.size.height - 1.0),
        NSSize::new(rect.size.width, 1.0),
    );
    popover.showRelativeToRect_ofView_preferredEdge(edge, view, NSRectEdge::MaxY);
    let mut state = view.lsp().borrow_mut();
    state.hover.popover = Some(popover);
    state.hover.about = Some(rect);
    markdown.clone_into(&mut state.hover.shown);
}

/// The popover's content: the styled text, scrolling when it is long.
fn content(mtm: MainThreadMarker, markdown: &str) -> Retained<NSView> {
    let (widest, tallest, padding) = (scaled(MAX_WIDTH), scaled(MAX_HEIGHT), scaled(PADDING));
    let field = NSTextField::labelWithAttributedString(&crate::markdown::attributed(markdown, 12.0), mtm);
    field.setSelectable(true);
    field.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
    field.setPreferredMaxLayoutWidth(widest);
    let fitted = field.cell().map_or(NSSize::new(widest, scaled(40.0)), |cell| {
        cell.cellSizeForBounds(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(widest, 1.0e6)))
    });
    let width = fitted.width.min(widest).ceil();
    let height = fitted.height.ceil();
    let shown = height.min(tallest);
    let container = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(width + 2.0 * padding, shown + 2.0 * padding),
        ),
    );
    let inner = NSRect::new(NSPoint::new(padding, padding), NSSize::new(width, shown));
    if height > tallest {
        field.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)));
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), inner);
        scroll.setHasVerticalScroller(true);
        scroll.setDrawsBackground(false);
        scroll.setDocumentView(Some(&field));
        container.addSubview(&scroll);
        if let Some(document) = scroll.documentView() {
            document.scrollPoint(NSPoint::new(0.0, height));
        }
    } else {
        field.setFrame(inner);
        container.addSubview(&field);
    }
    container
}

pub fn dismiss(view: &dyn Editor) {
    let popover = {
        let mut state = view.lsp().borrow_mut();
        state.hover.about = None;
        state.hover.popover.take()
    };
    if let Some(popover) = popover {
        popover.close();
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;

#[cfg(test)]
mod tests {
    use super::joined;

    #[test]
    fn a_problem_shows_above_what_the_server_says() {
        let problem = vec!["Type 'string' is not assignable to type 'number'.".to_string()];
        assert_eq!(
            joined(&problem, "```ts\nconst bad: number\n```\n").as_deref(),
            Some("Type 'string' is not assignable to type 'number'.\n\n---\n\n```ts\nconst bad: number\n```")
        );
        assert_eq!(joined(&problem, " ").as_deref(), Some(problem[0].as_str()));
        assert_eq!(joined(&[], "x").as_deref(), Some("x"));
        assert_eq!(joined(&[], "\n"), None);
    }
}
