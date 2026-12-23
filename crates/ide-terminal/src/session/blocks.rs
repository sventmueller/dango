//! Command blocks (F78, F79, F81, F84), bookmarks (F87) and the click into the line typed at a prompt (F83), as the
//! view asks for them.

use super::Session;
use crate::shown::{BlockPart, BlocksView, FinishedBlock, TypedLine};
use crate::snapshot::Point;

impl Session {
    fn with_own<R>(&self, f: impl FnOnce(&mut crate::screen::Own) -> R) -> R {
        f(&mut self.shared.own.lock())
    }

    /// The blocks the view shows; none without shell integration.
    pub fn blocks_view(&self) -> BlocksView {
        self.with_own(|own| own.blocks_view())
    }

    pub fn block_text(&self, id: u64, part: BlockPart) -> Option<String> {
        self.with_own(|own| own.block_text(id, part))
    }

    /// The newest `count` commands that finished in blocks after block `after`, oldest first, each with the last
    /// `lines` lines of its output; what a finished command printed is read by its block, whatever the view shows.
    pub fn finished_after(&self, after: Option<u64>, count: usize, lines: u64) -> Vec<FinishedBlock> {
        self.with_own(|own| own.finished_after(after, count, lines))
    }

    /// The block the block actions act on: the one the user chose, else the one at the top of a view scrolled back,
    /// else the newest command's.
    pub fn current_block(&self) -> Option<u64> {
        self.with_own(|own| own.current_block())
    }

    /// Makes block `id` the one the block actions act on.
    pub fn choose_block(&self, id: u64) {
        self.with_own(|own| own.choose_block(id));
    }

    /// Selects block `id`, prompt to output, scrolling its prompt into view; whether there is such a block.
    pub fn select_block(&self, id: u64) -> bool {
        self.with_own(|own| own.select_block(id))
    }

    /// Collapses the output of block `id` or shows it again; whether it is collapsed now. Only a finished command
    /// with output collapses.
    pub fn toggle_block(&self, id: u64) -> bool {
        self.with_own(|own| own.toggle_fold(id)).unwrap_or(false)
    }

    /// Sets a bookmark on the first selected line, the top line of a view scrolled back or the cursor's line, or
    /// removes the one there; whether there is one now.
    pub fn toggle_bookmark(&self) -> bool {
        self.with_own(|own| own.toggle_bookmark_here())
    }

    /// Scrolls to the bookmark `step` bookmarks from the view's top, as `jump_to_prompt` does; whether the view moved.
    pub fn jump_to_bookmark(&self, step: isize) -> bool {
        self.with_own(|own| own.jump_to_bookmark(step))
    }

    /// Moves the shell's cursor to the cell at view point `point` with arrow keys, when the shell waits at a prompt
    /// and the point is on the line being typed (F83); whether it sent any.
    pub fn click_in_prompt(&self, point: Point) -> bool {
        let Some((steps, app_cursor)) = self.with_own(|own| {
            let steps = own.prompt_steps(point)?;
            Some((steps, own.input_modes().app_cursor))
        }) else {
            return false;
        };
        if steps == 0 {
            return false;
        }
        let key: &[u8] = match (steps < 0, app_cursor) {
            (true, false) => b"\x1b[D",
            (true, true) => b"\x1bOD",
            (false, false) => b"\x1b[C",
            (false, true) => b"\x1bOC",
        };
        self.write(key.repeat(steps.unsigned_abs()));
        true
    }

    /// The line the user types at the shell's prompt and the room after it, with the cursor where the next frame
    /// shows it, for a suggestion drawn there (E7).
    pub fn typed_line(&self) -> Option<(TypedLine, Point)> {
        self.with_own(|own| {
            let typed = own.terminal.shell().typed_line()?;
            let cursor = own.terminal.cursor();
            let shown = own.shown_lines();
            let offset = own.terminal.grid().display_offset();
            let line = own.cursor_view_line(shown.as_deref(), cursor.line + offset);
            Some((
                typed,
                Point {
                    line,
                    column: cursor.column,
                },
            ))
        })
    }

    /// Leaves the live prompt out of the view while `hide`, as the input field stands in for it (E7); whether that
    /// changed.
    pub fn hide_live_prompt(&self, hide: bool) -> bool {
        self.with_own(|own| std::mem::replace(&mut own.hide_prompt, hide) != hide)
    }
}
